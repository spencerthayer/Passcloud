//! The open record: its password, recipe and fields.

use passcloud_app::{
    App, FieldView, Setting,
    screen::{ChangesScreen, ItemScreen, SettingScreen, VaultScreen},
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style, Stylize},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use super::{
    draw::scrolled,
    text::{fit, keys, pieces, prose, rule, typed, wrap},
    theme::Theme,
};

/// Always the same length, so a hidden password does not show how long it is.
const MASK: &str = "••••••••••••••••";
/// The column of names, of settings and fields.
const LABEL: usize = 12;

pub fn draw(app: &App, vault: &VaultScreen, t: &Theme, area: Rect, frame: &mut Frame) {
    let Some(item) = &vault.item else { return };
    let width = usize::from(area.width);
    let star = if item.favorite { " ★" } else { "" };
    let mut lines = vec![rule(&format!("{}{star}", item.title), t, width)];
    lines.extend(prose(&item.origin, width, t.ink2));
    if !item.about.is_empty() {
        lines.extend(prose(&item.about, width, t.ink2));
    }
    if !item.tags.is_empty() {
        let mut spans = Vec::new();
        for tag in &item.tags {
            spans.push(Span::styled("● ", t.tag(tag.color)));
            spans.push(Span::raw(format!("{}  ", tag.name)));
        }
        lines.push(Line::from(spans));
    }
    lines.push(Line::default());
    if item.password {
        lines.extend(password(item, t, width));
        lines.push(Line::default());
    }
    if let Some(changes) = &item.changes {
        lines.extend(diff(changes, t, width));
    }

    let mut at = 0;
    for setting in &item.settings {
        if setting.live {
            at = lines.len();
        }
        lines.push(setting_line(app, vault, t, setting, width));
    }
    if !item.fields.is_empty() && (item.password || !item.settings.is_empty()) {
        lines.push(Line::default());
    }
    let mut section = "";
    for field in &item.fields {
        if field.section != section {
            section = &field.section;
            if !section.is_empty() {
                lines.push(Line::styled(fit(section, width), t.violet));
            }
        }
        if field.live {
            at = lines.len();
        }
        lines.extend(field_lines(field, t, width));
    }
    if !item.referrers.is_empty() {
        lines.push(Line::styled("Referenced by", t.violet));
        for linked in &item.referrers {
            lines.push(Line::from(vec![
                Span::styled(format!(" ← {}", fit(&linked.title, width.saturating_sub(3))), t.blue),
                Span::styled(format!("  {}", linked.side), t.ink3),
            ]));
        }
    }

    // What can be done with it: the keys that have one, and the rest by name in the commands.
    let keyed: Vec<(&str, &str)> =
        item.actions.iter().filter(|a| !a.key.is_empty()).map(|a| (&*a.key, &*a.label)).collect();
    let rest: Vec<&str> = item.actions.iter().filter(|a| a.key.is_empty()).map(|a| &*a.label).collect();
    if !keyed.is_empty() || !rest.is_empty() {
        lines.push(Line::default());
        if !keyed.is_empty() {
            lines.extend(keys(&keyed, t, width));
        }
        if !rest.is_empty() {
            lines.extend(prose(&format!("ctrl+p: {}", rest.join(" · ")), width, t.ink3));
        }
    }
    scrolled(lines, at, area, frame);
}

fn password(item: &ItemScreen, t: &Theme, width: usize) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(4).max(1);
    let panel = t.panel(t.block);
    let blank = || Line::styled(" ".repeat(width), panel);
    let mut lines = vec![blank()];
    let mut push = |spans: Vec<Span<'static>>, used: usize| {
        let mut all = vec![Span::raw("  ")];
        all.extend(spans);
        all.push(Span::raw(" ".repeat(width.saturating_sub(used + 2))));
        lines.push(Line::from(all).style(panel));
    };
    match (&item.value, &item.problem) {
        (Some(secret), _) => {
            for part in pieces(secret, inner) {
                let used = part.width();
                push(characters(&part, t), used);
            }
        }
        (None, Some(problem)) => {
            for line in wrap(problem, inner) {
                let used = line.width();
                push(vec![Span::styled(line, t.ink2)], used);
            }
        }
        (None, None) => push(vec![fit(MASK, inner).into()], inner.min(MASK.width())),
    }
    lines.push(blank());
    lines
}

/// Digits and symbols stand out, so `0` and `O` are easier to tell apart.
pub fn character(c: char, t: &Theme) -> Color {
    if c.is_ascii_digit() {
        t.blue
    } else if c.is_alphabetic() || c.is_whitespace() {
        t.ink
    } else {
        t.pink
    }
}

fn characters(text: &str, t: &Theme) -> Vec<Span<'static>> {
    text.chars().map(|c| Span::styled(c.to_string(), character(c, t))).collect()
}

fn diff(changes: &ChangesScreen, t: &Theme, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for (sign, side, color) in [("-", &changes.old, t.del), ("+", &changes.new, t.add)] {
        for (label, value) in side {
            for (i, part) in pieces(value, width.saturating_sub(15).max(1)).into_iter().enumerate() {
                let (sign, label) = if i == 0 { (sign, *label) } else { (" ", "") };
                let text = format!(" {sign} {label:<11}{part}");
                let fill = " ".repeat(width.saturating_sub(text.width()));
                lines.push(Line::styled(text + &fill, t.panel(color)));
            }
        }
    }
    lines.push(Line::default());
    lines.extend(prose(changes.note, width, t.ink2));
    lines.push(Line::default());
    lines
}

fn setting_line(app: &App, vault: &VaultScreen, t: &Theme, setting: &SettingScreen, width: usize) -> Line<'static> {
    let live = setting.live;
    let bar = if live { t.on(t.on_select, t.select) } else { Style::new() };
    let quiet = |color| if live { bar } else { Style::new().fg(color) };
    let label = Span::styled(format!(" {:<11}", setting.label), quiet(t.ink3));
    let room = width.saturating_sub(LABEL);
    if live && setting.id == Setting::Login {
        let line = typed(&app.login, "none", false, vault.dialog.is_none(), t, room as u16, vec![label]);
        return line.style(bar);
    }
    let shown = if setting.value.is_empty() { "none" } else { &setting.value };
    let shown = fit(shown, room.saturating_sub(4));
    let mut spans = vec![label];
    let mut used = LABEL + shown.width();
    if let Some(on) = setting.on {
        spans.extend([
            Span::styled(if on { "● " } else { "○ " }, quiet(if on { t.green } else { t.ink })),
            shown.into(),
        ]);
        used += 2;
    } else if setting.id == Setting::Login {
        let color = if setting.value.is_empty() { t.ink3 } else { t.ink };
        spans.push(Span::styled(shown, quiet(color)));
    } else {
        spans.extend([Span::styled("‹ ", quiet(t.iron)), shown.into(), Span::styled(" ›", quiet(t.iron))]);
        used += 4;
    }
    spans.push(" ".repeat(width.saturating_sub(used)).into());
    Line::from(spans).style(bar)
}

fn tone(tone: &str, t: &Theme) -> Style {
    match tone {
        "dim" => Style::new().fg(t.ink2),
        "badge" => t.panel(t.block),
        "ok" => Style::new().fg(t.green),
        "warn" => Style::new().fg(t.amber),
        "bad" => Style::new().fg(t.bad),
        _ => Style::new(),
    }
}

/// A field: its name, and beside it what it holds, as text.
fn field_lines(field: &FieldView, t: &Theme, width: usize) -> Vec<Line<'static>> {
    let room = width.saturating_sub(LABEL + 1).max(1);
    // A meter colors its own line, and leaves the value its color.
    let style = if field.meter.is_some() { Style::new() } else { tone(field.tone, t) };
    let mut values: Vec<Vec<Span<'static>>> = Vec::new();
    let text = |line: &str, style: Style, values: &mut Vec<Vec<Span<'static>>>| {
        // What keeps its spacing is split where it must be; anything else breaks between words.
        let parts = if field.block { pieces(line, room) } else { wrap(line, room) };
        values.extend(parts.into_iter().map(|part| vec![Span::styled(part, style)]));
    };
    if !field.files.is_empty() {
        for file in &field.files {
            text(&format!("▤ {}", file.about), style, &mut values);
            if file.missing {
                text("This file is not on this device.", Style::new().fg(t.bad), &mut values);
            } else if file.image {
                text("A picture: save a copy to see it.", Style::new().fg(t.ink3), &mut values);
            }
        }
    } else if !field.links.is_empty() {
        for link in &field.links {
            values.push(vec![
                Span::styled(format!("→ {}", fit(&link.title, room.saturating_sub(2))), t.blue),
                Span::styled(format!("  {}", link.side), t.ink3),
            ]);
        }
    } else if let Some(code) = &field.code {
        let drawn = code.lines();
        if drawn.first().is_some_and(|line| line.width() <= room) {
            values.extend(drawn.into_iter().map(|line| vec![Span::styled(line, t.code())]));
        } else {
            let how = if code.kind == "qr" { "QR code" } else { "barcode" };
            text(&format!("ctrl+p, Show as {how}, draws it."), Style::new().fg(t.ink2), &mut values);
        }
    } else {
        let secret = field.reveal == Some(true) && field.chart.is_none();
        let meter = field.meter.as_ref().map(|_| field.lines.len().saturating_sub(1));
        for (at, line) in field.lines.iter().enumerate() {
            if meter == Some(at) {
                text(line, tone(field.tone, t), &mut values);
            } else if field.large {
                let spaced: String = line.chars().flat_map(|c| [c, ' ']).collect();
                values.extend(pieces(&spaced, room).into_iter().map(|part| {
                    let spans = characters(&part, t);
                    spans.into_iter().map(Stylize::bold).collect()
                }));
            } else if secret {
                values.extend(pieces(line, room).into_iter().map(|part| characters(&part, t)));
            } else if field.href.is_some() {
                text(line, style.add_modifier(Modifier::UNDERLINED), &mut values);
            } else {
                text(line, style, &mut values);
            }
        }
    }
    if let Some(swatch) = field.swatch.as_deref().and_then(|value| t.swatch(value))
        && let Some(first) = values.first_mut()
    {
        first.insert(0, Span::styled("■ ", swatch));
    }
    if let Some(problem) = &field.problem {
        text(problem, Style::new().fg(t.bad), &mut values);
    }

    let bar = if field.live { t.on(t.on_select, t.select) } else { Style::new().fg(t.ink3) };
    let mut lines = Vec::with_capacity(values.len() + 1);
    let mut name = format!(" {}", field.label);
    // A long name has a line of its own.
    if name.width() >= LABEL {
        lines.push(Line::styled(fit(&name, width), bar));
        name.clear();
    }
    if values.is_empty() {
        values.push(Vec::new());
    }
    for (at, value) in values.into_iter().enumerate() {
        let head = if at == 0 { name.as_str() } else { "" };
        let shade = if head.is_empty() { Style::new() } else { bar };
        let mut spans = vec![Span::styled(format!("{head:<0$}", LABEL - 1), shade), "  ".into()];
        spans.extend(value);
        lines.push(Line::from(spans));
    }
    lines
}
