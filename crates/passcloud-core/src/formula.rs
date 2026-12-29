//! The expression language of computed fields. It only reads: there are no variables, loops, recursion or I/O,
//! and the same record on the same day always gives the same result.
//!
//! ```text
//! literals      12   0.5   "text"   'text'   true   false   null      escapes: \\ \" \' \n \t
//! fields        {field-id}                                            letters, digits, `-` and `_`
//! operators     or | and | not | == != < <= > >= | + - | * / | -x      loosest first; comparisons do not chain
//! choice        if(condition, then, else)                             only the taken branch is evaluated
//! text          concat(a, b, ...)  len(x)  lower(x)  upper(x)
//! numbers       round(x)  round(x, digits)  min(a, b, ...)  max(a, b, ...)
//! related       count(ref)  count(ref.field)  sum(ref.field)  avg(ref.field)  min(ref.field)  max(ref.field)
//!               lookup(ref.field)
//! dates         days_until(date)  days_since(date)  age(date)         `age` is in whole years
//! completeness  filled(x)  percent_filled(a, b, ...)                  whole percent
//! ```
//!
//! A missing value is `null`. It passes through operators and functions, so `{a} + 1` is `null` without `a`,
//! and `{a} == null` is `null` too: test with `filled`. The exceptions: `and` is `false` and `or` is `true`
//! when one side settles it, and `filled`, `percent_filled` and the related functions count or skip missing
//! values. `count` and `sum` of nothing are `0`; `avg`, `min`, `max` and `lookup` of nothing are `null`.
//! Dividing by zero is `null`.
//!
//! Arithmetic reads text that holds a number as that number, and empty text as `null`. `==` compares two texts
//! as written, so `"007" != "7"`; ordering, `min` and `max` compare numbers when every side reads as one, else
//! text, which orders ISO dates. A date is `YYYY-MM-DD`, optionally with a time, or a month `YYYY-MM`, which
//! `days_until` takes as its last day and `days_since` and `age` as its first.
//!
//! `lookup` gives the value itself for one related record and a list for several.

use std::cmp::Ordering;
use std::fmt;

use serde_json::Value;

use crate::date::{civil, days, parse_date};

/// Bytes of source.
const MAX_SOURCE: usize = 4096;
/// Nested parentheses, calls, `not` and `-`.
const MAX_DEPTH: usize = 32;
/// Bytes of text, plus one per value held, in any value read or made.
const MAX_SIZE: usize = 64 * 1024;
/// Related records behind one reference.
const MAX_ITEMS: usize = 10_000;

/// The record a formula is worked out for.
pub trait Context {
    /// The value of a field of this record.
    fn value(&self, field: &str) -> Option<Value>;
    /// `field` of each record that `reference` points at, `null` where a record has none. An empty `field`
    /// asks only for one entry per record.
    fn related(&self, reference: &str, field: &str) -> Vec<Value>;
    /// Days since 1970-01-01.
    fn today(&self) -> i64;
}

/// Why a formula has no result. It never holds a field's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormulaError {
    TooLong,
    TooDeep,
    /// A value or result is over the size limit.
    TooLarge,
    /// A number is too large to hold.
    Overflow,
    /// `at` is a byte offset into the source.
    Syntax {
        at: usize,
        expected: &'static str,
    },
    UnknownFunction(String),
    /// A function was given the wrong number of arguments, or one it cannot take.
    Arguments(&'static str),
    /// A value of the wrong kind.
    Type(&'static str),
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the formula is longer than {MAX_SOURCE} bytes"),
            Self::TooDeep => write!(f, "the formula is nested more than {MAX_DEPTH} deep"),
            Self::TooLarge => f.write_str("a value is too large"),
            Self::Overflow => f.write_str("a number is too large"),
            Self::Syntax { at, expected } => write!(f, "expected {expected} at position {at}"),
            Self::UnknownFunction(name) => write!(f, "there is no function named {name}"),
            Self::Arguments(name) => write!(f, "wrong arguments for {name}"),
            Self::Type(expected) => write!(f, "expected {expected}"),
        }
    }
}

impl std::error::Error for FormulaError {}

type Result<T, E = FormulaError> = std::result::Result<T, E>;

/// Works out `source` for one record.
pub fn evaluate(source: &str, context: &dyn Context) -> Result<Value> {
    parse(source)?.evaluate(context)
}

/// The fields `source` reads, each once: `field-id` for this record, and for related records the reference
/// and `reference.field`. Callers refuse a formula that reads a secret field.
pub fn references(source: &str) -> Result<Vec<String>> {
    let mut found = Vec::new();
    parse(source)?.references(&mut found);
    Ok(found)
}

#[derive(Debug, Clone, Copy)]
enum Function {
    If,
    Concat,
    Len,
    Lower,
    Upper,
    Round,
    Min,
    Max,
    DaysUntil,
    DaysSince,
    Age,
    Filled,
    PercentFilled,
}

/// Name, function, fewest and most arguments.
static FUNCTIONS: [(&str, Function, usize, usize); 13] = [
    ("if", Function::If, 3, 3),
    ("concat", Function::Concat, 1, usize::MAX),
    ("len", Function::Len, 1, 1),
    ("lower", Function::Lower, 1, 1),
    ("upper", Function::Upper, 1, 1),
    ("round", Function::Round, 1, 2),
    ("min", Function::Min, 1, usize::MAX),
    ("max", Function::Max, 1, usize::MAX),
    ("days_until", Function::DaysUntil, 1, 1),
    ("days_since", Function::DaysSince, 1, 1),
    ("age", Function::Age, 1, 1),
    ("filled", Function::Filled, 1, 1),
    ("percent_filled", Function::PercentFilled, 1, usize::MAX),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aggregate {
    Count,
    Sum,
    Average,
    Min,
    Max,
    Lookup,
}

static AGGREGATES: [(&str, Aggregate); 6] = [
    ("count", Aggregate::Count),
    ("sum", Aggregate::Sum),
    ("avg", Aggregate::Average),
    ("min", Aggregate::Min),
    ("max", Aggregate::Max),
    ("lookup", Aggregate::Lookup),
];

#[derive(Debug, Clone, Copy)]
enum Comparison {
    Equal,
    NotEqual,
    AtMost,
    AtLeast,
    Less,
    Greater,
}

/// Longer symbols first.
const COMPARISONS: [(&str, Comparison); 6] = [
    ("==", Comparison::Equal),
    ("!=", Comparison::NotEqual),
    ("<=", Comparison::AtMost),
    (">=", Comparison::AtLeast),
    ("<", Comparison::Less),
    (">", Comparison::Greater),
];

/// Runs of one precedence are lists, so the tree is no deeper than the source nests.
#[derive(Debug)]
enum Node {
    Literal(Value),
    Field(String),
    Not(Box<Node>),
    Negate(Box<Node>),
    Any(Vec<Node>),
    All(Vec<Node>),
    Compare(Comparison, Box<Node>, Box<Node>),
    Arithmetic(Box<Node>, Vec<(char, Node)>),
    Call(Function, Vec<Node>),
    Related(Aggregate, String, String),
}

fn parse(source: &str) -> Result<Node> {
    if source.len() > MAX_SOURCE {
        return Err(FormulaError::TooLong);
    }
    let mut parser = Parser { source, at: 0, depth: 0 };
    let node = parser.expression()?;
    parser.space();
    if parser.at < source.len() {
        return Err(parser.expected("an operator or the end"));
    }
    Ok(node)
}

struct Parser<'a> {
    source: &'a str,
    at: usize,
    depth: usize,
}

fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<u8> {
        self.source.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        self.at = self.source.len() - self.rest().trim_start().len();
    }

    fn take_while(&mut self, keep: impl Fn(u8) -> bool) -> &'a str {
        let rest = self.rest();
        let end = rest.bytes().position(|b| !keep(b)).unwrap_or(rest.len());
        self.at += end;
        &rest[..end]
    }

    fn symbol(&mut self, symbol: &str) -> bool {
        self.space();
        let found = self.rest().starts_with(symbol);
        if found {
            self.at += symbol.len();
        }
        found
    }

    fn keyword(&mut self, word: &str) -> bool {
        self.space();
        let found = self.rest().strip_prefix(word).is_some_and(|after| !after.bytes().next().is_some_and(word_byte));
        if found {
            self.at += word.len();
        }
        found
    }

    fn expected(&self, expected: &'static str) -> FormulaError {
        FormulaError::Syntax { at: self.at, expected }
    }

    fn require(&mut self, symbol: &str, expected: &'static str) -> Result<()> {
        if self.symbol(symbol) { Ok(()) } else { Err(self.expected(expected)) }
    }

    fn nested(&mut self, parse: fn(&mut Self) -> Result<Node>) -> Result<Node> {
        if self.depth == MAX_DEPTH {
            return Err(FormulaError::TooDeep);
        }
        self.depth += 1;
        let node = parse(self);
        self.depth -= 1;
        node
    }

    fn expression(&mut self) -> Result<Node> {
        self.nested(Self::any)
    }

    fn any(&mut self) -> Result<Node> {
        let mut terms = vec![self.all()?];
        while self.keyword("or") {
            terms.push(self.all()?);
        }
        Ok(if terms.len() == 1 { terms.remove(0) } else { Node::Any(terms) })
    }

    fn all(&mut self) -> Result<Node> {
        let mut terms = vec![self.negation()?];
        while self.keyword("and") {
            terms.push(self.negation()?);
        }
        Ok(if terms.len() == 1 { terms.remove(0) } else { Node::All(terms) })
    }

    fn negation(&mut self) -> Result<Node> {
        if self.keyword("not") {
            return Ok(Node::Not(Box::new(self.nested(Self::negation)?)));
        }
        let left = self.sum()?;
        for (symbol, comparison) in COMPARISONS {
            if self.symbol(symbol) {
                return Ok(Node::Compare(comparison, Box::new(left), Box::new(self.sum()?)));
            }
        }
        Ok(left)
    }

    fn sum(&mut self) -> Result<Node> {
        self.run(['+', '-'], Self::product)
    }

    fn product(&mut self) -> Result<Node> {
        self.run(['*', '/'], Self::unary)
    }

    fn run(&mut self, operators: [char; 2], operand: fn(&mut Self) -> Result<Node>) -> Result<Node> {
        let first = operand(self)?;
        let mut rest = Vec::new();
        loop {
            self.space();
            let Some(operator) = operators.into_iter().find(|&o| self.rest().starts_with(o)) else { break };
            self.at += 1;
            rest.push((operator, operand(self)?));
        }
        Ok(if rest.is_empty() { first } else { Node::Arithmetic(Box::new(first), rest) })
    }

    fn unary(&mut self) -> Result<Node> {
        if self.symbol("-") {
            return Ok(Node::Negate(Box::new(self.nested(Self::unary)?)));
        }
        self.primary()
    }

    fn primary(&mut self) -> Result<Node> {
        self.space();
        match self.peek() {
            Some(b'(') => {
                self.at += 1;
                let node = self.expression()?;
                self.require(")", "`)`")?;
                Ok(node)
            }
            Some(quote @ (b'"' | b'\'')) => self.text(char::from(quote)),
            Some(b'{') => {
                self.at += 1;
                let id = self.name().ok_or_else(|| self.expected("a field ID"))?;
                self.require("}", "`}`")?;
                Ok(Node::Field(id.to_owned()))
            }
            Some(b) if b.is_ascii_digit() => self.number(),
            Some(b) if b.is_ascii_alphabetic() => self.word(),
            _ => Err(self.expected("a value")),
        }
    }

    fn text(&mut self, quote: char) -> Result<Node> {
        let start = self.at;
        let mut text = String::new();
        let mut chars = self.rest().char_indices().skip(1);
        while let Some((i, c)) = chars.next() {
            if c == quote {
                self.at += i + 1;
                return Ok(Node::Literal(Value::String(text)));
            }
            text.push(match c {
                '\\' => match chars.next() {
                    Some((_, c @ ('\\' | '"' | '\''))) => c,
                    Some((_, 'n')) => '\n',
                    Some((_, 't')) => '\t',
                    _ => return Err(FormulaError::Syntax { at: start + i, expected: "a known escape" }),
                },
                c => c,
            });
        }
        Err(FormulaError::Syntax { at: start, expected: "a closing quote" })
    }

    fn number(&mut self) -> Result<Node> {
        let start = self.at;
        self.take_while(|b| b.is_ascii_digit());
        if self.peek() == Some(b'.') {
            self.at += 1;
            if self.take_while(|b| b.is_ascii_digit()).is_empty() {
                return Err(self.expected("a digit"));
            }
        }
        let value = self.source[start..self.at].parse().map_err(|_| self.expected("a number"))?;
        Ok(Node::Literal(number_value(value)?))
    }

    fn word(&mut self) -> Result<Node> {
        let start = self.at;
        let name = self.take_while(word_byte);
        match name {
            "true" => return Ok(Node::Literal(Value::Bool(true))),
            "false" => return Ok(Node::Literal(Value::Bool(false))),
            "null" => return Ok(Node::Literal(Value::Null)),
            "and" | "or" | "not" => return Err(FormulaError::Syntax { at: start, expected: "a value" }),
            _ => {}
        }
        self.require("(", "`(` (a field is written {id})")?;
        let function = FUNCTIONS.iter().find(|f| f.0 == name);

        if let Some(&(name, aggregate)) = AGGREGATES.iter().find(|a| a.0 == name) {
            let arguments = self.at;
            match self.path().filter(|_| self.symbol(")")) {
                // `min` and `max` are over related records only when given `ref.field`.
                Some((reference, field)) if aggregate == Aggregate::Count || !field.is_empty() => {
                    return Ok(Node::Related(aggregate, reference.to_owned(), field.to_owned()));
                }
                _ if function.is_none() => return Err(FormulaError::Arguments(name)),
                _ => self.at = arguments,
            }
        }

        let &(name, function, fewest, most) = function.ok_or_else(|| FormulaError::UnknownFunction(name.to_owned()))?;
        let mut arguments = Vec::new();
        if !self.symbol(")") {
            loop {
                arguments.push(self.expression()?);
                if !self.symbol(",") {
                    break;
                }
            }
            self.require(")", "`,` or `)`")?;
        }
        if !(fewest..=most).contains(&arguments.len()) {
            return Err(FormulaError::Arguments(name));
        }
        Ok(Node::Call(function, arguments))
    }

    fn name(&mut self) -> Option<&'a str> {
        Some(self.take_while(|b| word_byte(b) || b == b'-')).filter(|name| !name.is_empty())
    }

    /// `ref` or `ref.field`, bare or in braces. The field is empty when not given.
    fn path(&mut self) -> Option<(&'a str, &'a str)> {
        let braced = self.symbol("{");
        self.space();
        if !braced && !self.peek().is_some_and(|b| b.is_ascii_alphabetic()) {
            return None;
        }
        let reference = self.name()?;
        let field = if self.peek() == Some(b'.') {
            self.at += 1;
            self.name()?
        } else {
            ""
        };
        (!braced || self.symbol("}")).then_some((reference, field))
    }
}

/// Whole numbers come out as integers.
fn number_value(number: f64) -> Result<Value> {
    const EXACT: f64 = 9_007_199_254_740_992.0;
    if !number.is_finite() {
        Err(FormulaError::Overflow)
    } else if number.fract() == 0.0 && number.abs() <= EXACT {
        Ok(Value::from(number as i64))
    } else {
        Ok(Value::from(number))
    }
}

fn read_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok().filter(|n: &f64| n.is_finite()),
        _ => None,
    }
}

/// `None` for a missing value.
fn number(value: &Value) -> Result<Option<f64>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        value => read_number(value).map(Some).ok_or(FormulaError::Type("a number")),
    }
}

fn boolean(value: &Value) -> Result<Option<bool>> {
    match value {
        Value::Null => Ok(None),
        Value::Bool(b) => Ok(Some(*b)),
        _ => Err(FormulaError::Type("true or false")),
    }
}

fn is_filled(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::String(s) => !s.trim().is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        _ => true,
    }
}

fn bounded(value: Value) -> Result<Value> {
    fn spend(value: &Value, budget: &mut usize, depth: usize) -> bool {
        let cost = 1 + value.as_str().map_or(0, str::len);
        let Some(left) = budget.checked_sub(cost) else { return false };
        *budget = left;
        match value {
            Value::Array(a) => depth < MAX_DEPTH && a.iter().all(|v| spend(v, budget, depth + 1)),
            Value::Object(o) => {
                depth < MAX_DEPTH
                    && o.iter().all(|(key, v)| {
                        budget.checked_sub(key.len()).is_some_and(|left| {
                            *budget = left;
                            spend(v, budget, depth + 1)
                        })
                    })
            }
            _ => true,
        }
    }
    let mut budget = MAX_SIZE + 1;
    if spend(&value, &mut budget, 0) { Ok(value) } else { Err(FormulaError::TooLarge) }
}

fn comparison(comparison: Comparison, left: &Value, right: &Value) -> Result<Value> {
    if left.is_null() || right.is_null() {
        return Ok(Value::Null);
    }
    let equality = matches!(comparison, Comparison::Equal | Comparison::NotEqual);
    let order = match (left, right) {
        (Value::String(a), Value::String(b)) if equality => Some(a.cmp(b)),
        (Value::Number(_), Value::String(s)) | (Value::String(s), Value::Number(_)) if s.trim().is_empty() => {
            return Ok(Value::Null);
        }
        _ => match (read_number(left), read_number(right)) {
            (Some(a), Some(b)) => a.partial_cmp(&b),
            _ => match (left, right) {
                (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
                _ if equality => (left == right).then_some(Ordering::Equal),
                _ => return Err(FormulaError::Type("two numbers or two texts")),
            },
        },
    };
    let equal = order == Some(Ordering::Equal);
    Ok(Value::Bool(match comparison {
        Comparison::Equal => equal,
        Comparison::NotEqual => !equal,
        Comparison::AtMost => order.is_some_and(Ordering::is_le),
        Comparison::AtLeast => order.is_some_and(Ordering::is_ge),
        Comparison::Less => order == Some(Ordering::Less),
        Comparison::Greater => order == Some(Ordering::Greater),
    }))
}

/// The smallest of `values` when `wanted` is `Less`, else the largest. None of them is missing.
fn extreme(values: &[Value], wanted: Ordering) -> Result<Value> {
    fn pick<T: Copy>(values: impl Iterator<Item = T>, wanted: Ordering, order: fn(T, T) -> Ordering) -> Option<T> {
        values.reduce(|best, next| if order(next, best) == wanted { next } else { best })
    }
    if let Some(numbers) = values.iter().map(read_number).collect::<Option<Vec<_>>>() {
        return pick(numbers.into_iter(), wanted, |a, b| a.total_cmp(&b)).map_or(Ok(Value::Null), number_value);
    }
    let texts: Option<Vec<&str>> = values.iter().map(Value::as_str).collect();
    let texts = texts.ok_or(FormulaError::Type("numbers or texts"))?;
    Ok(pick(texts.into_iter(), wanted, Ord::cmp).map_or(Value::Null, Value::from))
}

/// A day number. `month_end` picks which day a month stands for.
fn date(value: &Value, month_end: bool) -> Result<Option<i64>> {
    let wrong = FormulaError::Type("a date");
    let text = match value {
        Value::Null => return Ok(None),
        Value::String(s) if s.is_empty() => return Ok(None),
        Value::String(s) => s,
        _ => return Err(wrong),
    };
    if let Some(day) = parse_date(text) {
        return Ok(Some(day));
    }
    let first = (text.len() == 7).then(|| parse_date(&format!("{text}-01"))).flatten().ok_or(wrong)?;
    if !month_end {
        return Ok(Some(first));
    }
    let (year, month, _) = civil(first);
    Ok(Some(days(year + month / 12, month % 12 + 1, 1) - 1))
}

impl Node {
    fn evaluate(&self, context: &dyn Context) -> Result<Value> {
        Ok(match self {
            Self::Literal(value) => value.clone(),
            Self::Field(id) => bounded(context.value(id).unwrap_or(Value::Null))?,
            Self::Not(of) => boolean(&of.evaluate(context)?)?.map_or(Value::Null, |b| Value::Bool(!b)),
            Self::Negate(of) => match number(&of.evaluate(context)?)? {
                Some(n) => number_value(-n)?,
                None => Value::Null,
            },
            Self::Any(terms) => logic(terms, true, context)?,
            Self::All(terms) => logic(terms, false, context)?,
            Self::Compare(op, left, right) => comparison(*op, &left.evaluate(context)?, &right.evaluate(context)?)?,
            Self::Arithmetic(first, rest) => {
                let mut total = number(&first.evaluate(context)?)?;
                for (operator, operand) in rest {
                    let next = number(&operand.evaluate(context)?)?;
                    total = match (total, next) {
                        (Some(a), Some(b)) => {
                            let result = match operator {
                                '+' => Some(a + b),
                                '-' => Some(a - b),
                                '*' => Some(a * b),
                                _ if b != 0.0 => Some(a / b),
                                _ => None,
                            };
                            if result.is_some_and(|r| !r.is_finite()) {
                                return Err(FormulaError::Overflow);
                            }
                            result
                        }
                        _ => None,
                    };
                }
                total.map_or(Ok(Value::Null), number_value)?
            }
            Self::Call(function, arguments) => call(*function, arguments, context)?,
            Self::Related(aggregate, reference, field) => related(*aggregate, reference, field, context)?,
        })
    }

    fn references(&self, found: &mut Vec<String>) {
        fn add(found: &mut Vec<String>, name: &str) {
            if !found.iter().any(|f| f == name) {
                found.push(name.to_owned());
            }
        }
        match self {
            Self::Literal(_) => {}
            Self::Field(id) => add(found, id),
            Self::Not(of) | Self::Negate(of) => of.references(found),
            Self::Any(nodes) | Self::All(nodes) | Self::Call(_, nodes) => {
                nodes.iter().for_each(|n| n.references(found));
            }
            Self::Compare(_, left, right) => {
                left.references(found);
                right.references(found);
            }
            Self::Arithmetic(first, rest) => {
                first.references(found);
                rest.iter().for_each(|(_, n)| n.references(found));
            }
            Self::Related(_, reference, field) => {
                add(found, reference);
                if !field.is_empty() {
                    add(found, &format!("{reference}.{field}"));
                }
            }
        }
    }
}

/// `or` is settled by a `true`, `and` by a `false`.
fn logic(terms: &[Node], settles: bool, context: &dyn Context) -> Result<Value> {
    let mut unknown = false;
    for term in terms {
        match boolean(&term.evaluate(context)?)? {
            Some(b) if b == settles => return Ok(Value::Bool(settles)),
            Some(_) => {}
            None => unknown = true,
        }
    }
    Ok(if unknown { Value::Null } else { Value::Bool(!settles) })
}

fn call(function: Function, arguments: &[Node], context: &dyn Context) -> Result<Value> {
    // The parser has checked the number of arguments.
    let argument = |i: usize| arguments[i].evaluate(context);
    Ok(match function {
        Function::If => match boolean(&argument(0)?)? {
            Some(true) => argument(1)?,
            Some(false) => argument(2)?,
            None => Value::Null,
        },
        Function::Concat => {
            let mut text = String::new();
            for node in arguments {
                match node.evaluate(context)? {
                    Value::Null => return Ok(Value::Null),
                    Value::String(s) => text.push_str(&s),
                    Value::Bool(b) => text.push_str(if b { "true" } else { "false" }),
                    Value::Number(n) => match n.as_f64().filter(|_| n.is_f64()) {
                        Some(f) => text.push_str(&number_value(f)?.to_string()),
                        None => text.push_str(&n.to_string()),
                    },
                    _ => return Err(FormulaError::Type("single values to join")),
                }
                if text.len() > MAX_SIZE {
                    return Err(FormulaError::TooLarge);
                }
            }
            Value::String(text)
        }
        Function::Len => match argument(0)? {
            Value::Null => Value::Null,
            Value::String(s) => Value::from(s.chars().count()),
            Value::Array(a) => Value::from(a.len()),
            _ => return Err(FormulaError::Type("a text or a list")),
        },
        Function::Lower | Function::Upper => match argument(0)? {
            Value::Null => Value::Null,
            Value::String(s) => bounded(Value::String(match function {
                Function::Lower => s.to_lowercase(),
                _ => s.to_uppercase(),
            }))?,
            _ => return Err(FormulaError::Type("a text")),
        },
        Function::Round => {
            let value = number(&argument(0)?)?;
            let digits = if arguments.len() == 2 { number(&argument(1)?)? } else { Some(0.0) };
            let (Some(value), Some(digits)) = (value, digits) else { return Ok(Value::Null) };
            if digits.fract() != 0.0 || !(0.0..=12.0).contains(&digits) {
                return Err(FormulaError::Arguments("round"));
            }
            let scale = 10_f64.powi(digits as i32);
            let scaled = value * scale;
            // A number too large to scale has no digits after the point.
            number_value(if scaled.is_finite() { scaled.round() / scale } else { value })?
        }
        Function::Min | Function::Max => {
            let mut values = Vec::with_capacity(arguments.len());
            for node in arguments {
                let value = node.evaluate(context)?;
                if value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()) {
                    return Ok(Value::Null);
                }
                values.push(value);
            }
            let wanted = if matches!(function, Function::Min) { Ordering::Less } else { Ordering::Greater };
            extreme(&values, wanted)?
        }
        Function::DaysUntil => {
            date(&argument(0)?, true)?.map_or(Value::Null, |day| Value::from(day.saturating_sub(context.today())))
        }
        Function::DaysSince => {
            date(&argument(0)?, false)?.map_or(Value::Null, |day| Value::from(context.today().saturating_sub(day)))
        }
        Function::Age => date(&argument(0)?, false)?.map_or(Value::Null, |day| {
            let (year, month, day) = civil(day);
            let (now_year, now_month, now_day) = civil(context.today());
            Value::from(now_year - year - i64::from((now_month, now_day) < (month, day)))
        }),
        Function::Filled => Value::Bool(is_filled(&argument(0)?)),
        Function::PercentFilled => {
            let mut filled = 0;
            for node in arguments {
                filled += usize::from(is_filled(&node.evaluate(context)?));
            }
            number_value((filled as f64 * 100.0 / arguments.len() as f64).round())?
        }
    })
}

fn related(aggregate: Aggregate, reference: &str, field: &str, context: &dyn Context) -> Result<Value> {
    let mut values = context.related(reference, field);
    if values.len() > MAX_ITEMS {
        return Err(FormulaError::TooLarge);
    }
    match aggregate {
        Aggregate::Count if field.is_empty() => return Ok(Value::from(values.len())),
        Aggregate::Lookup => {
            return bounded(match values.len() {
                0 => Value::Null,
                1 => values.remove(0),
                _ => Value::Array(values),
            });
        }
        _ => {}
    }
    values.retain(is_filled);
    let values = values.into_iter().map(bounded).collect::<Result<Vec<_>>>()?;
    match aggregate {
        Aggregate::Count => Ok(Value::from(values.len())),
        Aggregate::Min => extreme(&values, Ordering::Less),
        Aggregate::Max => extreme(&values, Ordering::Greater),
        _ => {
            let mut sum = 0.0;
            for value in &values {
                sum += number(value)?.unwrap_or_default();
            }
            match aggregate {
                Aggregate::Average if values.is_empty() => Ok(Value::Null),
                Aggregate::Average => number_value(sum / values.len() as f64),
                _ => number_value(sum),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;

    /// 2027-03-15.
    struct Record;

    impl Context for Record {
        fn value(&self, field: &str) -> Option<Value> {
            Some(match field {
                "price" => json!(12.5),
                "quantity" => json!("4"),
                "name" => json!("Ada"),
                "pin" => json!("007"),
                "empty" => json!(""),
                "tags" => json!(["a", "b"]),
                "born" => json!("1990-03-16"),
                "expires" => json!("2027-03"),
                "rotated" => json!("2027-03-05T10:00:00Z"),
                "big" => json!("x".repeat(40_000)),
                "huge" => json!("x".repeat(MAX_SIZE + 1)),
                _ => return None,
            })
        }

        fn related(&self, reference: &str, field: &str) -> Vec<Value> {
            match (reference, field) {
                ("line-items", "") => vec![json!("1"), json!("2"), json!("3")],
                ("line-items", "cost") => vec![json!("10"), Value::Null, json!(9)],
                ("line-items", "due") => vec![json!("2027-05-01"), json!("2027-04-01")],
                ("owner", "name") => vec![json!("Grace")],
                _ => Vec::new(),
            }
        }

        fn today(&self) -> i64 {
            days(2027, 3, 15)
        }
    }

    fn check(cases: &[(&str, Value)]) {
        for (source, expected) in cases {
            assert_eq!(evaluate(source, &Record).as_ref(), Ok(expected), "{source}");
        }
    }

    fn fails(source: &str) -> FormulaError {
        evaluate(source, &Record).expect_err(source)
    }

    #[test]
    fn arithmetic_follows_precedence_and_reads_numeric_text() {
        check(&[
            ("1 + 2 * 3 - 4 / 2", json!(5)),
            ("(1 + 2) * -3", json!(-9)),
            ("10 - 2 - 3", json!(5)),
            ("{price} * {quantity}", json!(50)),
            ("7 / 2", json!(3.5)),
            ("-{price}", json!(-12.5)),
            ("round({price} / 3, 2)", json!(4.17)),
            ("round(2.5)", json!(3)),
            ("min(3, {quantity}, 10)", json!(3)),
            ("max(3, {quantity}, 10)", json!(10)),
            ("max('2027-01-01', '2026-12-31')", json!("2027-01-01")),
        ]);
    }

    #[test]
    fn missing_values_pass_through_and_division_by_zero_is_null() {
        check(&[
            ("{nope} + 1", Value::Null),
            ("{empty} * 2", Value::Null),
            ("-{nope}", Value::Null),
            ("1 / 0", Value::Null),
            ("1 / 0 + 1", Value::Null),
            ("{nope} == null", Value::Null),
            ("not {nope}", Value::Null),
            ("if({nope} > 1, 1, 2)", Value::Null),
            ("concat({name}, {nope})", Value::Null),
            ("len({nope})", Value::Null),
            ("round({nope})", Value::Null),
            ("min(1, {nope})", Value::Null),
            ("days_until({nope})", Value::Null),
            ("age({empty})", Value::Null),
            ("{nope} and false", json!(false)),
            ("{nope} or true", json!(true)),
            ("{nope} and true", Value::Null),
            ("{nope} or false", Value::Null),
        ]);
    }

    #[test]
    fn comparisons_and_logic() {
        check(&[
            ("1 < 2 and 2 <= 2 and 3 > 2 and 3 >= 4", json!(false)),
            ("not 1 == 2 or false", json!(true)),
            ("{quantity} == 4", json!(true)),
            ("{pin} == '7'", json!(false)),
            ("{pin} != \"7\"", json!(true)),
            ("'10' > '9'", json!(true)),
            ("'2027-03-01' < '2027-03-02'", json!(true)),
            ("{name} == 1", json!(false)),
            ("true != false", json!(true)),
            ("if(false, 1 + 'x', 'taken')", json!("taken")),
        ]);
        assert!(matches!(fails("{name} > 1"), FormulaError::Type(_)));
        assert!(matches!(fails("if(1, 2, 3)"), FormulaError::Type(_)));
        assert!(matches!(fails("{name} + 1"), FormulaError::Type(_)));
        assert!(matches!(fails("1 < 2 < 3"), FormulaError::Syntax { .. }));
    }

    #[test]
    fn text_functions() {
        check(&[
            (r#"concat({name}, " #", 1, ' ', true, {price})"#, json!("Ada #1 true12.5")),
            (r"'a\'b\n\\'", json!("a'b\n\\")),
            ("len('héllo')", json!(5)),
            ("len({tags})", json!(2)),
            ("upper({name})", json!("ADA")),
            ("lower({name})", json!("ada")),
        ]);
    }

    #[test]
    fn dates_count_from_today() {
        check(&[
            ("days_until('2027-03-20')", json!(5)),
            ("days_until({expires})", json!(16)),
            ("days_since({expires})", json!(14)),
            ("days_until('2027-12')", json!(291)),
            ("days_since({rotated})", json!(10)),
            ("age({born})", json!(36)),
            ("age('1990-03-15')", json!(37)),
            ("age('2027-03')", json!(0)),
        ]);
        assert!(matches!(fails("age('soon')"), FormulaError::Type(_)));
        assert!(matches!(fails("days_until(12)"), FormulaError::Type(_)));
    }

    #[test]
    fn completeness() {
        check(&[
            ("filled({name})", json!(true)),
            ("filled({empty})", json!(false)),
            ("filled({nope})", json!(false)),
            ("filled(false)", json!(true)),
            ("percent_filled({name}, {nope}, {empty})", json!(33)),
            ("percent_filled({name}, {price})", json!(100)),
        ]);
    }

    #[test]
    fn related_records() {
        check(&[
            ("count(line-items)", json!(3)),
            ("count({line-items})", json!(3)),
            ("count(line-items.cost)", json!(2)),
            ("sum(line-items.cost)", json!(19)),
            ("avg(line-items.cost)", json!(9.5)),
            ("min(line-items.cost)", json!(9)),
            ("max({line-items.cost})", json!(10)),
            ("min(line-items.due)", json!("2027-04-01")),
            ("max(sum(line-items.cost), 20)", json!(20)),
            ("lookup(owner.name)", json!("Grace")),
            ("lookup(line-items.due)", json!(["2027-05-01", "2027-04-01"])),
            ("count(none)", json!(0)),
            ("sum(none.cost)", json!(0)),
            ("avg(none.cost)", Value::Null),
            ("min(none.cost)", Value::Null),
            ("lookup(none.cost)", Value::Null),
        ]);
        for bad in ["sum(line-items)", "lookup({owner})", "count(1)", "count()", "avg(1, 2)", "count(a.b.c)"] {
            assert!(matches!(fails(bad), FormulaError::Arguments(_)), "{bad}");
        }
    }

    #[test]
    fn references_name_everything_read() {
        let source = "if(filled({a}), lookup(owner.password), {b} + count(items)) + {a} + min(x.y)";
        assert_eq!(references(source).unwrap(), ["a", "owner", "owner.password", "b", "items", "x", "x.y"]);
        assert_eq!(references("min({a}, {b-2})").unwrap(), ["a", "b-2"]);
        assert!(references("{a").is_err());
    }

    #[test]
    fn hostile_input_is_an_error() {
        for deep in ["(", "not ", "-", "len(", "if(", "min("] {
            let source = deep.repeat(MAX_SOURCE / deep.len());
            assert_eq!(fails(&source), FormulaError::TooDeep, "{deep}");
        }
        assert_eq!(fails(&"1".repeat(MAX_SOURCE + 1)), FormulaError::TooLong);
        assert_eq!(fails(&"9".repeat(400)), FormulaError::Overflow);
        let large = "9".repeat(300);
        assert_eq!(fails(&format!("{large} * {large}")), FormulaError::Overflow);
        assert_eq!(fails("{huge}"), FormulaError::TooLarge);
        assert_eq!(fails("concat({big}, {big})"), FormulaError::TooLarge);
        assert_eq!(fails("frob(1)"), FormulaError::UnknownFunction("frob".into()));
        assert_eq!(fails("round(1, 99)"), FormulaError::Arguments("round"));
        assert_eq!(fails("if(1)"), FormulaError::Arguments("if"));
        for bad in [
            "", " ", "'open", "\"open\\", "'\\q'", "{open", "{}", "{a b}", "1.", ".5", "1e9", "1 +", "(1", "1)",
            "len(1,)", "name", "and", "= 1", "1 = 1", "é", "{é}", "len 'a'",
        ] {
            assert!(matches!(fails(bad), FormulaError::Syntax { .. }), "{bad}");
        }
    }

    #[test]
    fn long_runs_do_not_nest() {
        check(&[(&format!("1{}", "+1".repeat(2000)), json!(2001))]);
        check(&[(&format!("true{}", " and true".repeat(400)), json!(true))]);
        check(&[(&format!("{}1{}", "(".repeat(MAX_DEPTH - 1), ")".repeat(MAX_DEPTH - 1)), json!(1))]);
    }

    proptest! {
        #[test]
        fn any_source_returns(source in r#"(\PC|[(){}'".,+*/<>=!-]|if|min|count|not |age){0,60}"#) {
            let _ = evaluate(&source, &Record);
            let _ = references(&source);
        }
    }
}
