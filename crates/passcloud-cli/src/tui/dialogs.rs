//! The one dialog on top: a list, a form, a sheet of controls, a question, or a value looked at closely.

use passcloud_app::{
    App, Code, Control, Dialog, Input, Kind,
    screen::{Character, DialogScreen, PickRow},
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
};
use unicode_width::UnicodeWidthStr;

use super::{
    draw::{Modal, boxed},
    item::character,
    text::{fit, keys, pad, pieces, prose, rule, typed, typed_area, wrap},
    theme::Theme,
};

pub fn draw(app: &App, shown: &DialogScreen, t: &Theme, screen: Rect, frame: &mut Frame) {
    // What is inside the widest box these draw.
    let outer = match shown {
        DialogScreen::Sheet { .. } | DialogScreen::Pick { .. } | DialogScreen::Show { .. } => 76,
        _ => 66,
    };
    let outer = screen.width.saturating_sub(2).min(outer);
    let width = usize::from(outer) - 4;
    let head = |title: &str| vec![rule(title, t, width), Line::default()];
    let foot = |hints: &[(&str, &str)]| {
        let mut lines = vec![Line::default()];
        lines.extend(keys(hints, t, width));
        lines
    };
    let sign = || vec![Span::styled("> ", Style::new().fg(t.green).bold())];
    // The field of the dialog as the app holds it, with its cursor.
    let filter = match &app.dialog {
        Some(Dialog::Commands { filter, .. }) => Some(filter),
        Some(Dialog::Pick(list)) => Some(&list.filter),
        _ => None,
    };

    let modal = match shown {
        DialogScreen::Settings { note, rows, pick } => {
            let mut body = Vec::new();
            for (at, row) in rows.iter().enumerate() {
                // A line either turns something on and off, or leads somewhere.
                let (mark, value) = match &row.value {
                    Some(value) => ("› ", value.as_str()),
                    None if row.on => ("● ", "on"),
                    None => ("○ ", "off"),
                };
                let label = fit(row.label, width.saturating_sub(value.width() + 5));
                let gap = " ".repeat(width.saturating_sub(label.width() + value.width() + 4));
                body.push(if at == *pick {
                    Line::styled(format!(" {mark}{label}{gap}{value} "), t.on(t.on_select, t.select))
                } else {
                    let color = if row.on { t.green } else { t.ink };
                    Line::from(vec![
                        " ".into(),
                        Span::styled(mark, color),
                        format!("{label}{gap}").into(),
                        Span::styled(value.to_owned(), t.ink3),
                    ])
                });
            }
            body.push(Line::default());
            body.extend(prose(note, width, t.ink2));
            let foot = foot(&[("↑/↓", "choose"), ("enter", "change"), ("esc", "close")]);
            Modal { head: head("Settings"), body, at: *pick, foot, width: outer }
        }
        DialogScreen::Commands { rows, pick, .. } => {
            let mut top = head("Commands");
            if let Some(filter) = filter {
                top.push(typed(filter, "Type to filter", false, true, t, width as u16 - 2, sign()));
                top.push(Line::default());
            }
            let (body, at) = list(rows, *pick, "No command matches.", t, width);
            let foot = foot(&[("↑/↓", "choose"), ("enter", "confirm"), ("esc", "cancel")]);
            Modal { head: top, body, at, foot, width: outer }
        }
        DialogScreen::History { rows, pick, shown } => {
            let (body, at) = list(rows, *pick, "Nothing has changed.", t, width);
            let show = if *shown { "hide" } else { "show" };
            let foot = foot(&[
                ("↑/↓", "choose"),
                ("enter", "copy"),
                ("d", "compare"),
                ("r", show),
                ("s", "restore"),
                ("esc", "close"),
            ]);
            Modal { head: head("Earlier versions"), body, at, foot, width: outer }
        }
        DialogScreen::Form { title, note, fields, at, problem } => {
            let mut top = head(title);
            top.extend(prose(note, width, t.ink2));
            top.push(Line::default());
            let label = fields.iter().map(|f| f.label.width()).max().unwrap_or(0);
            let inputs = match &app.dialog {
                Some(Dialog::Form(form)) => form.fields.as_slice(),
                _ => &[],
            };
            let body = fields
                .iter()
                .zip(inputs)
                .enumerate()
                .map(|(i, (field, held))| {
                    let live = i == *at;
                    let color = if live { t.green } else { t.ink3 };
                    let name = vec![Span::styled(format!("{:<label$} > ", field.label), color)];
                    let room = width.saturating_sub(label + 3) as u16;
                    typed(&held.input, field.hint, field.hidden, live, t, room, name)
                })
                .collect();
            let mut bottom = vec![Line::default()];
            if let Some(problem) = problem {
                bottom.extend(prose(problem, width, t.bad));
                bottom.push(Line::default());
            }
            let enter = if at + 1 == fields.len() { "confirm" } else { "next" };
            bottom.extend(keys(&[("enter", enter), ("esc", "cancel")], t, width));
            Modal { head: top, body, at: *at, foot: bottom, width: outer }
        }
        DialogScreen::Confirm { title, question, verb, cancel } => {
            let body = prose(question, width, t.ink).collect();
            Modal { head: head(title), body, at: 0, foot: foot(&[("enter", verb), ("esc", cancel)]), width: outer }
        }
        DialogScreen::Pick { title, note, rows, pick, keys: hints, .. } => {
            let mut top = head(title);
            if !note.is_empty() {
                top.extend(prose(note, width, t.ink2));
            }
            if let Some(filter) = filter {
                top.push(typed(filter, "Type to filter", false, true, t, width as u16 - 2, sign()));
            }
            let (body, at) = list(rows, *pick, "Nothing matches.", t, width);
            let hints: Vec<(&str, &str)> = hints.iter().map(|k| (k.key, k.label.as_str())).collect();
            Modal { head: top, body, at, foot: foot(&hints), width: outer }
        }
        DialogScreen::Sheet { title, note, problem, controls, keys: hints } => {
            let input = match &app.dialog {
                Some(Dialog::Sheet(sheet)) => Some(&sheet.input),
                _ => None,
            };
            let mut top = head(title);
            top.extend((!note.is_empty()).then(|| prose(note, width, t.ink2)).into_iter().flatten());
            let label = controls
                .iter()
                .filter(|c| !matches!(c.kind, Kind::Heading | Kind::Note | Kind::Button))
                .map(|c| name_of(c).width() + 2 * usize::from(c.depth))
                .max()
                .unwrap_or(0)
                .min(width / 3);
            let (mut body, mut at) = (Vec::new(), 0);
            for c in controls {
                if c.live {
                    at = body.len();
                }
                body.extend(control(c, input.filter(|_| c.live), label, t, width));
            }
            let mut bottom = vec![Line::default()];
            if let Some(problem) = problem {
                bottom.extend(prose(problem, width, t.bad));
            }
            let hints: Vec<(&str, &str)> = hints.iter().map(|k| (k.key, k.label.as_str())).collect();
            bottom.extend(keys(&hints, t, width));
            // What is under the live line matters too: its problem and its help.
            let at = (at + 1).min(body.len().saturating_sub(1));
            Modal { head: top, body, at, foot: bottom, width: outer }
        }
        DialogScreen::Show { title, note, characters, code, .. } => {
            let mut top = head(title);
            top.extend(prose(note, width, t.ink2));
            top.push(Line::default());
            let close = foot(&[("esc", "close")]);
            match code {
                Some(code) => return show_code(code, title, top, close, outer, t, screen, frame),
                None => Modal { head: top, body: large(characters, t, width), at: 0, foot: close, width: outer },
            }
        }
    };
    boxed(modal, t, screen, frame);
}

/// The lines of a list, and the one that is picked. Long labels wrap: a password or a changed line is not cut.
fn list(rows: &[PickRow], pick: usize, none: &str, t: &Theme, width: usize) -> (Vec<Line<'static>>, usize) {
    if rows.is_empty() {
        return (vec![Line::styled(format!(" {none}"), t.ink2)], 0);
    }
    let (mut lines, mut at, mut group) = (Vec::new(), 0, "");
    for (i, row) in rows.iter().enumerate() {
        if row.group != group {
            group = &row.group;
            if !group.is_empty() {
                lines.push(Line::styled(fit(group, width), t.violet));
            }
        }
        let picked = i == pick;
        if picked {
            at = lines.len();
        }
        let mark = row.on.map_or("", |on| if on { "● " } else { "○ " });
        let dot = if row.color.is_some() { "● " } else { "" };
        let side = fit(&row.side, width / 2);
        let before = 1 + mark.width() + dot.width();
        let room = width.saturating_sub(before + side.width() + 2).max(1);
        let ground = match (picked, row.tone) {
            (true, _) => t.on(t.on_select, t.select),
            (false, "add") => t.panel(t.add),
            (false, "del") => t.panel(t.del),
            _ => Style::new(),
        };
        for (n, part) in pieces(&row.label, room).into_iter().enumerate() {
            let side = if n == 0 { side.as_str() } else { "" };
            let text = pad(&part, width.saturating_sub(before + side.width() + 1));
            let mut spans = vec![Span::raw(" ")];
            spans.push(Span::raw(if n == 0 { mark.to_owned() } else { " ".repeat(mark.width()) }));
            if let Some(color) = row.color {
                let dot = Span::raw(if n == 0 { dot } else { "  " });
                spans.push(if picked { dot } else { dot.fg(t.tag(color)) });
            }
            spans.push(text.into());
            let side = Span::raw(format!("{side} "));
            spans.push(if picked { side } else { side.fg(t.ink3) });
            lines.push(Line::from(spans).style(ground));
        }
    }
    (lines, at)
}

fn name_of(c: &Control) -> String {
    if c.required { format!("{} *", c.label) } else { c.label.clone() }
}

/// The lines of one control of a sheet. `input` holds what is being typed, for the live one.
fn control(c: &Control, input: Option<&Input>, label: usize, t: &Theme, width: usize) -> Vec<Line<'static>> {
    let indent = " ".repeat(2 * usize::from(c.depth));
    let bar = if c.live { t.on(t.on_select, t.select) } else { Style::new() };
    let mut lines = Vec::new();
    let under = |lines: &mut Vec<Line<'static>>| {
        let room = width.saturating_sub(indent.len() + 2);
        if let Some(error) = &c.error {
            lines.extend(wrap(error, room).into_iter().map(|l| Line::styled(format!("{indent}  {l}"), t.bad)));
        }
        if c.live && !c.help.is_empty() {
            lines.extend(wrap(&c.help, room).into_iter().map(|l| Line::styled(format!("{indent}  {l}"), t.ink2)));
        }
    };
    match c.kind {
        Kind::Note => {
            let room = width.saturating_sub(indent.len() + 1);
            lines.extend(wrap(&c.label, room).into_iter().map(|l| Line::styled(format!(" {indent}{l}"), t.ink2)));
            return lines;
        }
        Kind::Heading => {
            let name = fit(&name_of(c), width.saturating_sub(indent.len() + 4));
            let rest = width.saturating_sub(indent.len() + name.width() + 3);
            lines.push(Line::from(vec![
                format!(" {indent}").into(),
                Span::styled(name, if c.live { bar } else { Style::new().fg(t.violet).bold() }),
                Span::styled(format!(" {}", "─".repeat(rest)), t.iron),
            ]));
            under(&mut lines);
            return lines;
        }
        Kind::Button => {
            let style = if c.live { bar } else { Style::new().fg(t.violet) };
            lines.push(Line::from(vec![
                format!(" {indent}").into(),
                Span::styled(fit(&format!("[ {} ]", c.label), width.saturating_sub(indent.len() + 1)), style),
            ]));
            under(&mut lines);
            return lines;
        }
        _ => {}
    }

    let name = name_of(c);
    let room = width.saturating_sub(label + 4).max(8);
    let concealed = c.secret && !c.revealed;
    // What the value reads as while it is not being typed: concealed, or its hint while it is empty.
    let (value, quiet) = match () {
        () if concealed && c.filled => ("••••••••".to_owned(), false),
        () if c.value.is_empty() => (c.hint.clone(), true),
        () => (c.value.clone(), false),
    };
    let value_style = if quiet { Style::new().fg(t.ink3) } else { Style::new() };
    let text = |value: &str, style: Style| -> Vec<Vec<Span<'static>>> {
        if c.secret && c.revealed {
            pieces(value, room)
                .into_iter()
                .map(|part| part.chars().map(|ch| Span::styled(ch.to_string(), character(ch, t))).collect())
                .collect()
        } else {
            wrap(value, room).into_iter().map(|part| vec![Span::styled(part, style)]).collect()
        }
    };
    let typing_hint = if concealed && c.filled { "•••••••• type to replace" } else { &c.hint };
    let on = |on: Option<bool>| match on {
        Some(true) => "● ",
        Some(false) => "○ ",
        None => "",
    };
    let step = |shown: String| {
        let arrow = Style::new().fg(if c.live { t.violet } else { t.iron });
        vec![vec![Span::styled("‹ ", arrow), shown.into(), Span::styled(" ›", arrow)]]
    };
    let values: Vec<Vec<Span<'static>>> = match c.kind {
        Kind::Text | Kind::Number | Kind::Date | Kind::Time | Kind::Month => match input {
            Some(input) => {
                let line = typed(input, typing_hint, concealed, true, t, room as u16, Vec::new());
                vec![line.spans]
            }
            None => text(&value, value_style),
        },
        Kind::Area => match input {
            Some(input) => typed_area(input, typing_hint, concealed, t, room),
            None => value.split('\n').flat_map(|line| text(line, value_style)).collect(),
        },
        Kind::Slider => {
            let [min, max, _] = c.range.unwrap_or([0.0, 100.0, 1.0]);
            let now = c.value.parse::<f64>().unwrap_or(min);
            let full = (((now - min) / (max - min).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0) * 10.0).round() as usize;
            let shown = if c.value.is_empty() { "none" } else { &c.value };
            step(format!("{}{} {shown}", "█".repeat(full), "░".repeat(10 - full)))
        }
        Kind::Select => step(if c.value.is_empty() { "none".into() } else { value.clone() }),
        Kind::Toggle => {
            vec![vec![Span::styled(on(c.on), if c.on == Some(true) { t.green } else { t.ink }), c.value.clone().into()]]
        }
        Kind::Radio => {
            let mut all = vec![Vec::new()];
            let mut used = 0;
            for option in &c.options {
                let chosen = *option == c.value;
                let long = option.width() + 4;
                if used > 0 && used + long > room {
                    all.push(Vec::new());
                    used = 0;
                }
                used += long;
                let style = if chosen { Style::new().fg(t.green) } else { Style::new().fg(t.ink2) };
                let mark = if chosen { "● " } else { "○ " };
                all.last_mut().expect("a line").push(Span::styled(format!("{mark}{option}  "), style));
            }
            all
        }
        // An entry with words of its own, after its box; or a choice to mark.
        Kind::Check => {
            let box_ = Span::raw(match c.on {
                Some(true) => "☒ ",
                Some(false) => "☐ ",
                None => "☐ ",
            });
            let mut all = match input {
                Some(input) if !c.hint.is_empty() => {
                    vec![typed(input, typing_hint, concealed, true, t, room.saturating_sub(2) as u16, Vec::new()).spans]
                }
                _ if !c.hint.is_empty() => text(&value, value_style),
                _ => vec![Vec::new()],
            };
            all[0].insert(0, box_);
            all
        }
        Kind::Open => {
            let mut all = text(if value.is_empty() { "none" } else { &value }, value_style);
            all[0].push(Span::styled(" ›", t.ink3));
            all
        }
        Kind::File => text(&c.value, Style::new()),
        _ => text(&value, Style::new().fg(t.ink2)),
    };
    let mut values = values;
    if let Some(swatch) = c.swatch.as_deref().and_then(|value| t.swatch(value))
        && let Some(first) = values.first_mut()
    {
        first.insert(0, Span::styled("■ ", swatch));
    }
    if c.preview.is_some() {
        values.push(vec![Span::styled("A picture: save a copy to see it.", t.ink3)]);
    }

    // A choice to mark is named by the box itself.
    let choice = c.kind == Kind::Check && c.hint.is_empty();
    if choice {
        let box_ = values.remove(0);
        let mut spans = vec![Span::raw(format!(" {indent}"))];
        spans.extend(box_);
        spans.push(Span::styled(fit(&name, width.saturating_sub(indent.len() + 4)), bar));
        lines.push(Line::from(spans));
    } else {
        let head = format!(" {indent}{name}");
        let wide = head.width() > label + 1;
        if wide {
            lines.push(Line::styled(fit(&head, width), if c.live { bar } else { Style::new().fg(t.ink3) }));
        }
        for (at, value) in values.into_iter().enumerate() {
            let head = if at == 0 && !wide { head.as_str() } else { "" };
            let style = if head.is_empty() {
                Style::new()
            } else if c.live {
                bar
            } else {
                Style::new().fg(t.ink3)
            };
            let mut spans = vec![Span::styled(pad(head, label + 1), style), "  ".into()];
            spans.extend(value);
            lines.push(Line::from(spans));
        }
    }
    // Words that can be typed as they are.
    if c.live && c.kind == Kind::Text && !c.options.is_empty() {
        let all = c.options.join(", ");
        lines.push(Line::styled(fit(&format!("{indent}  such as {all}"), width), t.ink3));
    }
    under(&mut lines);
    lines
}

const CELL: usize = 5;

/// Each character in a cell of its own, with its place and what it is.
fn large(characters: &[Character], t: &Theme, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (row, chunk) in characters.chunks((width / CELL).max(1)).enumerate() {
        let start = row * (width / CELL).max(1);
        let (mut big, mut place, mut kind) = (Vec::new(), Vec::new(), Vec::new());
        for (at, c) in chunk.iter().enumerate() {
            let first = c.text.chars().next().unwrap_or(' ');
            let shown = if first.is_whitespace() { "␣" } else { &c.text };
            let short = match c.kind {
                "digit" => "num",
                "upper case" => "UP",
                "lower case" => "low",
                "symbol" => "sym",
                "space" => "spc",
                "line break or tab" => "brk",
                _ => "ltr",
            };
            let color = character(first, t);
            big.push(Span::styled(format!("  {}  ", pad(shown, 1)), Style::new().fg(color)).bold());
            place.push(Span::styled(format!("{:^CELL$}", start + at + 1), t.ink3));
            kind.push(Span::styled(format!("{short:^CELL$}"), color));
        }
        lines.extend([Line::from(big), Line::from(place), Line::from(kind), Line::default()]);
    }
    lines
}

/// A code is all or nothing, as part of one cannot be scanned: in the box if it fits there, else over the
/// whole screen.
#[allow(clippy::too_many_arguments)]
fn show_code(
    code: &Code,
    title: &str,
    head: Vec<Line<'static>>,
    foot: Vec<Line<'static>>,
    outer: u16,
    t: &Theme,
    screen: Rect,
    frame: &mut Frame,
) {
    let room = usize::from(screen.width);
    let lines = drawn(code, room);
    let width = lines.first().map_or(0, |line| line.width());
    let body: Vec<Line> = lines.into_iter().map(|line| Line::styled(line, t.code())).collect();
    let fits_box =
        width + 4 <= usize::from(outer) && head.len() + body.len() + foot.len() + 2 <= usize::from(screen.height);
    if fits_box {
        let inside = usize::from(outer) - 4;
        let margin = " ".repeat((inside - width) / 2);
        let body = body
            .into_iter()
            .map(|line| Line::from(vec![margin.clone().into(), Span::styled(line.to_string(), t.code())]))
            .collect();
        return boxed(Modal { head, body, at: 0, foot, width: outer }, t, screen, frame);
    }
    frame.render_widget(Clear, screen);
    frame.render_widget(Block::new().style(Style::new().fg(t.ink).bg(t.ground)), screen);
    let height = body.len() as u16;
    if width > room || height >= screen.height {
        let note = format!(
            "This code needs a window {width} wide and {} high. This one is {} by {}. Make it larger, or the text \
             smaller.",
            height + 1,
            screen.width,
            screen.height
        );
        let mut lines = vec![rule(title, t, room), Line::default()];
        lines.extend(prose(&note, room, t.ink));
        lines.push(Line::default());
        lines.extend(keys(&[("esc", "close")], t, room));
        frame.render_widget(Paragraph::new(lines), screen);
        return;
    }
    let y = (screen.height - height - 1) / 2;
    let area = Rect { x: (screen.width - width as u16) / 2, y, width: width as u16, height };
    frame.render_widget(Paragraph::new(body), area);
    if y > 0 {
        frame.render_widget(rule(title, t, width), Rect { y: y - 1, height: 1, ..area });
    }
    let close = Rect { x: area.x, y: area.bottom(), width: screen.width - area.x, height: 1 };
    if let Some(line) = keys(&[("esc", "close")], t, room).into_iter().next() {
        frame.render_widget(line, close);
    }
}

/// A code's lines for a screen so wide. A barcode too long for it takes two bars to a cell.
fn drawn(code: &Code, width: usize) -> Vec<String> {
    if code.kind != "barcode" || code.rows.first().is_none_or(|row| row.len() <= width) {
        return code.lines();
    }
    // Light bars are the filled ones.
    let line: String = code.rows[0]
        .as_bytes()
        .chunks(2)
        .map(|pair| match (pair[0] == b'0', pair.get(1).is_none_or(|b| *b == b'0')) {
            (true, true) => '█',
            (true, false) => '▌',
            (false, true) => '▐',
            (false, false) => ' ',
        })
        .collect();
    vec![line; 4]
}
