//! Cutting, wrapping and editing text in cells.

use passcloud_app::Input;
use ratatui::{
    style::{Style, Stylize},
    text::{Line, Span},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::theme::Theme;

const HATCH: &str = "╱";

/// A title and then hatching to the edge.
pub fn rule(title: &str, t: &Theme, width: usize) -> Line<'static> {
    let title = fit(title, width);
    let rest = width.saturating_sub(title.width() + 1);
    let mut spans = vec![Span::styled(title, t.violet).bold(), " ".into()];
    spans.extend((0..rest).map(|i| Span::styled(HATCH, t.rule(i, rest))));
    Line::from(spans)
}

pub fn hatch(t: &Theme, width: u16) -> Span<'static> {
    Span::styled(HATCH.repeat(width.into()), t.violet)
}

/// A text field with a block cursor. Long text scrolls to keep the cursor in view.
pub fn typed(
    input: &Input,
    hint: &str,
    hidden: bool,
    live: bool,
    t: &Theme,
    width: u16,
    before: Vec<Span<'static>>,
) -> Line<'static> {
    let empty = input.text().is_empty();
    let text: Vec<char> = if empty {
        hint.chars().collect()
    } else if hidden {
        vec!['•'; input.text().chars().count()]
    } else {
        input.text().chars().collect()
    };
    let cursor = if empty { 0 } else { input.cursor() };
    let mut spans = before;
    spans.extend(cells(&text, live.then_some(cursor), empty, t, usize::from(width).max(1)));
    Line::from(spans)
}

/// One line of characters, with the cursor where it is.
fn cells(text: &[char], cursor: Option<usize>, hint: bool, t: &Theme, width: usize) -> Vec<Span<'static>> {
    // Everything after `first` up to the cursor has to fit.
    let mut first = cursor.unwrap_or(0).min(text.len());
    let mut used = 1;
    while first > 0 {
        used += text[first - 1].width().unwrap_or(0);
        if used > width {
            break;
        }
        first -= 1;
    }
    let mut spans = Vec::new();
    let mut used = 0;
    for (i, c) in text.iter().copied().chain([' ']).enumerate().skip(first) {
        used += c.width().unwrap_or(0);
        if used > width || (i == text.len() && cursor != Some(i)) {
            break;
        }
        let style = if cursor == Some(i) {
            t.on(t.on_bright, t.pink)
        } else if hint {
            Style::new().fg(t.ink3)
        } else {
            Style::new()
        };
        spans.push(Span::styled(c.to_string(), style));
    }
    spans
}

/// A field of several lines, each on its own.
pub fn typed_area(input: &Input, hint: &str, hidden: bool, t: &Theme, width: usize) -> Vec<Vec<Span<'static>>> {
    if input.text().is_empty() {
        let hint: Vec<char> = hint.chars().collect();
        return vec![cells(&hint, Some(0), true, t, width)];
    }
    let mut left = input.cursor();
    input
        .text()
        .split('\n')
        .map(|line| {
            let chars: Vec<char> = if hidden { vec!['•'; line.chars().count()] } else { line.chars().collect() };
            // The cursor is on this line if it is not past its end.
            let cursor = (left <= chars.len()).then_some(left);
            left = if cursor.is_some() { usize::MAX } else { left - chars.len() - 1 };
            cells(&chars, cursor, false, t, width)
        })
        .collect()
}

/// Cuts text to a width, with `…` if anything is lost.
pub fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 1;
    for c in text.chars() {
        used += c.width().unwrap_or(0);
        if used > width {
            break;
        }
        out.push(c);
    }
    if width > 0 { out + "…" } else { out }
}

/// Text and then spaces up to a width.
pub fn pad(text: &str, width: usize) -> String {
    let mut out = fit(text, width);
    let used = out.width();
    out.extend(std::iter::repeat_n(' ', width.saturating_sub(used)));
    out
}

/// Splits text that must not lose a character, such as a password, at a width.
pub fn pieces(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > width && used > 0 {
            lines.push(String::new());
            used = 0;
        }
        used += w;
        lines.last_mut().expect("at least one line").push(c);
    }
    lines
}

/// Breaks text between words, keeping its own line breaks. A word too long for a line is split, never cut.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        lines.push(String::new());
        for word in paragraph.split_whitespace() {
            let last = lines.last_mut().expect("at least one line");
            if !last.is_empty() && last.width() + 1 + word.width() <= width {
                last.push(' ');
                last.push_str(word);
                continue;
            }
            if !last.is_empty() {
                lines.push(String::new());
            }
            let mut parts = pieces(word, width.max(1)).into_iter();
            *lines.last_mut().expect("at least one line") = parts.next().unwrap_or_default();
            lines.extend(parts);
        }
    }
    lines
}

/// Wrapped lines in one color.
pub fn prose(text: &str, width: usize, style: impl Into<Style>) -> impl Iterator<Item = Line<'static>> {
    let style = style.into();
    wrap(text, width).into_iter().map(move |line| Line::styled(line, style))
}

/// `enter copy • tab change focus`, on as many lines as it takes to show every one.
pub fn keys<K: AsRef<str>, L: AsRef<str>>(hints: &[(K, L)], t: &Theme, width: usize) -> Vec<Line<'static>> {
    let mut lines = vec![Vec::<Span<'static>>::new()];
    let mut used = 0;
    for (key, label) in hints {
        let (key, label) = (key.as_ref(), label.as_ref());
        let long = key.width() + 1 + label.width();
        if used > 0 && used + 3 + long > width {
            lines.push(Vec::new());
            used = 0;
        }
        let line = lines.last_mut().expect("at least one line");
        if used > 0 {
            line.push(Span::styled(" • ", t.iron));
            used += 3;
        }
        line.extend([Span::styled(key.to_owned(), t.ink2), Span::styled(format!(" {label}"), t.ink3)]);
        used += long;
    }
    lines.into_iter().map(Line::from).collect()
}

/// Lines side by side, each column padded to its width.
pub fn beside(columns: &[(usize, Vec<Line<'static>>)], gap: usize) -> Vec<Line<'static>> {
    let height = columns.iter().map(|(_, lines)| lines.len()).max().unwrap_or(0);
    (0..height)
        .map(|row| {
            let mut spans = Vec::new();
            for (at, (width, lines)) in columns.iter().enumerate() {
                if at > 0 {
                    spans.push(Span::raw(" ".repeat(gap)));
                }
                let line = lines.get(row);
                let used = line.map_or(0, Line::width);
                if let Some(line) = line {
                    spans.extend(line.spans.iter().map(|s| Span::styled(s.content.clone(), line.style.patch(s.style))));
                }
                spans.push(Span::raw(" ".repeat(width.saturating_sub(used))));
            }
            Line::from(spans)
        })
        .collect()
}
