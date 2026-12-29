//! The built-in templates, and sharing a definition without its records.
//!
//! The templates are data in `templates.txt`, which describes its own format. They are ordinary [`Schema`]s:
//! nothing else in the crate knows one category from another.

use std::collections::HashSet;
use std::sync::LazyLock;

use serde_json::Value;

use crate::schema::{Condition, FieldDef, Relation, Schema, Section, Sensitivity};

/// Bytes of a shared definition.
const MAX_BYTES: usize = 256 * 1024;
/// Fields of a definition, parts included.
const MAX_FIELDS: usize = 500;
/// Fields within fields.
const MAX_DEPTH: usize = 4;
/// Bytes of an ID, a name or a label.
const MAX_NAME: usize = 256;

static BUILTINS: LazyLock<Vec<Schema>> =
    LazyLock::new(|| read(include_str!("templates.txt")).expect("templates.txt is well formed"));

/// Every built-in template, in the order they are listed.
pub fn builtins() -> &'static [Schema] {
    &BUILTINS
}

pub fn builtin(id: &str) -> Option<&'static Schema> {
    builtins().iter().find(|s| s.id == id)
}

/// The definition as pretty JSON. It holds no records.
pub fn export_schema(schema: &Schema) -> String {
    // Nothing in a schema can fail to serialize: every map key is a string.
    serde_json::to_string_pretty(schema).unwrap_or_default()
}

/// Reads a shared definition, refusing one that is too large or ambiguous.
pub fn parse_schema(json: &str) -> Result<Schema, String> {
    if json.len() > MAX_BYTES {
        return Err(format!("The template is larger than {} KiB.", MAX_BYTES / 1024));
    }
    let schema: Schema = serde_json::from_str(json).map_err(|e| format!("Not a template: {e}."))?;
    if schema.version == 0 {
        return Err("The template version must be 1 or more.".into());
    }
    check_name("template ID", &schema.id)?;
    check_name("template name", &schema.name)?;
    let mut left = MAX_FIELDS;
    check_fields(&schema.fields, 1, &mut left)?;
    Ok(schema)
}

fn check_name(what: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        Err(format!("The {what} is empty."))
    } else if value.len() > MAX_NAME {
        Err(format!("The {what} is longer than {MAX_NAME} bytes."))
    } else {
        Ok(())
    }
}

fn check_fields(fields: &[FieldDef], depth: usize, left: &mut usize) -> Result<(), String> {
    if fields.is_empty() {
        return Ok(());
    }
    if depth > MAX_DEPTH {
        return Err(format!("Fields are nested more than {MAX_DEPTH} deep."));
    }
    *left = left.checked_sub(fields.len()).ok_or_else(|| format!("More than {MAX_FIELDS} fields."))?;
    let mut ids = HashSet::new();
    for field in fields {
        check_name("field ID", &field.id)?;
        check_name("field type", &field.kind)?;
        if field.label.len() > MAX_NAME {
            return Err(format!("The label of `{}` is longer than {MAX_NAME} bytes.", field.id));
        }
        if !ids.insert(field.id.as_str()) {
            return Err(format!("Two fields have the ID `{}`.", field.id));
        }
        check_fields(&field.fields, depth + 1, left)?;
    }
    Ok(())
}

fn slug(name: &str) -> String {
    name.to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Reads the format of `templates.txt`.
fn read(text: &str) -> Result<Vec<Schema>, String> {
    // Each schema with whether it goes without `notes`.
    let mut schemas: Vec<(Schema, bool)> = Vec::new();
    let (mut group, mut section) = ("", String::new());
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        let bad = || format!("line {}: `{line}`", number + 1);
        if line.is_empty() || line.starts_with("//") {
        } else if let Some(name) = line.strip_prefix("= ") {
            group = name;
        } else if let Some(head) = line.strip_prefix("@ ") {
            let mut columns = head.split('|').map(str::trim);
            let (Some(id), Some(name), Some(icon), Some(title)) =
                (columns.next(), columns.next(), columns.next(), columns.next())
            else {
                return Err(bad());
            };
            let schema = Schema {
                id: id.into(),
                version: 1,
                name: name.into(),
                group: group.into(),
                icon: icon.into(),
                title: title.into(),
                ..Schema::default()
            };
            schemas.push((schema, columns.next() == Some("bare")));
            section.clear();
        } else {
            let (schema, _) = schemas.last_mut().ok_or_else(bad)?;
            if let Some(label) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = slug(label);
                if !section.is_empty() {
                    schema.sections.push(Section { id: section.clone(), label: label.into() });
                }
            } else if let Some(part) = line.strip_prefix(". ") {
                let whole = schema.fields.last_mut().ok_or_else(bad)?;
                whole.fields.push(read_field(part).ok_or_else(bad)?);
            } else {
                let mut field = read_field(line).ok_or_else(bad)?;
                field.section.clone_from(&section);
                schema.fields.push(field);
            }
        }
    }
    Ok(schemas
        .into_iter()
        .map(|(mut schema, bare)| {
            if !bare {
                schema.fields.push(FieldDef::new("notes", "Notes", "markdown"));
            }
            schema
        })
        .collect())
}

/// `id | Label | type | attributes...`
fn read_field(line: &str) -> Option<FieldDef> {
    let mut columns = line.split('|').map(str::trim);
    let mut field = FieldDef::new(columns.next()?, columns.next()?, columns.next()?);
    let list = |s: &str| s.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
    let equals = |s: &str| {
        let (other, value) = s.split_once('=')?;
        Some(Condition::Equals { field: other.into(), value: Value::from(value) })
    };
    for attribute in columns {
        match attribute {
            "!" => field.required = true,
            "*" => field.repeated = true,
            "secret" => field.sensitivity = Some(Sensitivity::Secret),
            _ => {
                let (mark, rest) = attribute.split_at_checked(1)?;
                match mark {
                    "=" => field.options.choices = list(rest),
                    ">" => field.relation = Some(Relation { schemas: list(rest), many: false }),
                    "?" => field.visible_when = Some(equals(rest)?),
                    "!" => field.required_when = Some(equals(rest)?),
                    _ => return None,
                }
            }
        }
    }
    // Several references are one value that links to many, not a list of values.
    if let Some(relation) = &mut field.relation {
        relation.many = std::mem::take(&mut field.repeated);
    }
    Some(field)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REQUIREMENTS: &str = include_str!("../../../docs/requirements/data-architecture.md");

    /// Tables in the requirements use leading and trailing pipes.
    fn first_column(from: &str, to: &str) -> Vec<&'static str> {
        REQUIREMENTS
            .lines()
            .skip_while(|l| *l != from)
            .take_while(|l| *l != to)
            .filter_map(|l| l.strip_prefix("| ")?.split_once(" |"))
            .map(|(first, _)| first.trim_matches('`'))
            .filter(|first| !["Type ID", "Template", "---"].contains(first))
            .collect()
    }

    fn all_fields(fields: &[FieldDef]) -> Vec<&FieldDef> {
        fields.iter().flat_map(|f| std::iter::once(f).chain(all_fields(&f.fields))).collect()
    }

    #[test]
    fn every_template_of_the_requirements_is_built_in() {
        let names =
            first_column("## 4. Built-in record templates", "### Template decisions that change real workflows");
        assert_eq!(names.len(), 104);
        assert_eq!(builtins().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), names);
    }

    #[test]
    fn ids_are_unique_and_named_after_the_template() {
        let mut ids = HashSet::new();
        for schema in builtins() {
            assert!(ids.insert(&schema.id), "{}", schema.id);
            let expected = if schema.name == "Custom record" { "custom".into() } else { slug(&schema.name) };
            assert_eq!(schema.id, expected);
            assert!(!schema.group.is_empty() && !schema.icon.is_empty(), "{}", schema.id);
            assert_eq!(builtin(&schema.id), Some(schema));
        }
        assert_eq!(builtin("nothing"), None);
    }

    #[test]
    fn fields_the_app_relies_on() {
        let login = builtin("login").unwrap();
        for (id, kind) in [
            ("username", "username"),
            ("password", "password"),
            ("websites", "url"),
            ("totp", "totp-secret"),
            ("recovery-codes", "recovery-code-set"),
            ("notes", "markdown"),
        ] {
            assert_eq!(login.field(id).map(|f| f.kind.as_str()), Some(kind), "{id}");
        }
        assert!(login.field("websites").unwrap().repeated);
        assert_eq!(builtin("password").unwrap().field("password").unwrap().kind, "password");
        assert!(builtin("custom").unwrap().fields.is_empty());
        for schema in builtins() {
            let notes = !matches!(schema.id.as_str(), "secure-note" | "custom");
            assert_eq!(schema.field("notes").is_some(), notes, "{}", schema.id);
        }
    }

    #[test]
    fn fields_are_consistent() {
        let kinds = first_column("## 2. Complete field type catalog", "## 3. Field interfaces and display components");
        assert_eq!(kinds, crate::field_types().iter().map(|kind| kind.id).collect::<Vec<_>>());
        for schema in builtins() {
            parse_schema(&export_schema(schema)).unwrap_or_else(|e| panic!("{}: {e}", schema.id));
            for field in all_fields(&schema.fields) {
                let at = format!("{}.{}", schema.id, field.id);
                assert!(kinds.contains(&field.kind.as_str()), "{at}: {}", field.kind);
                assert_eq!(field.kind == "record-reference", field.relation.is_some(), "{at}");
                for target in field.relation.iter().flat_map(|r| &r.schemas) {
                    assert!(builtin(target).is_some(), "{at}: {target}");
                }
                for condition in [&field.visible_when, &field.required_when].into_iter().flatten() {
                    let Condition::Equals { field: other, value } = condition else { panic!("{at}") };
                    let choices = &schema.field(other).expect(&at).options.choices;
                    assert!(choices.iter().any(|c| value == c.as_str()), "{at}: {value}");
                }
            }
            for placeholder in schema.title.split('{').skip(1) {
                let id = placeholder.split_once('}').expect(&schema.id).0;
                assert!(schema.field(id).is_some(), "{}: {{{id}}}", schema.id);
            }
        }
    }

    #[test]
    fn documented_record_passes_its_schema_checks() {
        let section =
            REQUIREMENTS.split_once("## 9. Example schema and record\n").unwrap().1.split_once("\n## 10.").unwrap().0;
        let mut json = section.split("```json\n").skip(1).map(|block| block.split_once("\n```").unwrap().0);
        let schema = parse_schema(json.next().unwrap()).unwrap();
        let record: crate::Item = serde_json::from_str(json.next().unwrap()).unwrap();
        assert_eq!(record.schema, schema.id);
        for field in &record.fields {
            assert!(schema.field(&field.id).is_some(), "undefined field {}", field.id);
        }
        let value = |id: &str| match record.value(id)? {
            crate::FieldValue::Stored { value } => Some(value.reveal().clone()),
            crate::FieldValue::Reference { to } => to.first().map(|link| link.item.as_str().into()),
            crate::FieldValue::Derived { .. } => None,
        };
        assert!(crate::validate(&schema.fields, &value, 0).is_empty());
        let without_key = |id: &str| if id == "key" { None } else { value(id) };
        let problems = crate::validate(&schema.fields, &without_key, 0);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].field, "key");
    }

    #[test]
    fn several_references_are_many_not_repeated() {
        let keys = builtin("server").unwrap().field("ssh-keys").unwrap();
        assert!(!keys.repeated);
        assert_eq!(keys.relation, Some(Relation { schemas: vec!["ssh-key".into()], many: true }));
        assert_eq!(keys.section, "access");
    }

    #[test]
    fn definitions_round_trip() {
        for schema in builtins() {
            assert_eq!(parse_schema(&export_schema(schema)).as_ref(), Ok(schema));
        }
    }

    #[test]
    fn a_shared_definition_is_checked() {
        let base = builtin("login").unwrap();
        let refused = |change: fn(&mut Schema)| {
            let mut schema = base.clone();
            change(&mut schema);
            parse_schema(&export_schema(&schema)).is_err()
        };
        assert!(refused(|s| s.name = "  ".into()));
        assert!(refused(|s| s.id.clear()));
        assert!(refused(|s| s.version = 0));
        assert!(refused(|s| s.fields.push(s.fields[0].clone())));
        assert!(refused(|s| s.fields[0].id.clear()));
        assert!(refused(|s| s.fields[0].label = "x".repeat(MAX_NAME + 1)));
        assert!(refused(|s| s.fields = (0..=MAX_FIELDS).map(|i| FieldDef::new(format!("f{i}"), "", "uuid")).collect()));
        assert!(refused(|s| {
            for _ in 0..MAX_DEPTH {
                let mut outer = FieldDef::new("outer", "Outer", "field-group");
                outer.fields = std::mem::take(&mut s.fields);
                s.fields = vec![outer];
            }
        }));
        assert!(refused(|s| s.fields[0].help = "x".repeat(MAX_BYTES)));
        for junk in ["", "[]", "{}", r#"{"id":"a","name":"A","fields":[]}"#, &"[".repeat(100_000)] {
            assert!(parse_schema(junk).is_err());
        }
    }
}
