//! The records: a list, a table, and the other layouts of a saved view, all as text.

use passcloud_app::{
    Focus,
    screen::{RowScreen, VaultScreen},
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style, Stylize},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use super::{
    draw::scrolled,
    text::{beside, fit, pad, prose},
    theme::Theme,
};

/// Lines, and the one with the selected record.
#[derive(Default)]
struct Sheaf {
    lines: Vec<Line<'static>>,
    at: Option<usize>,
}

impl Sheaf {
    fn push(&mut self, line: impl Into<Line<'static>>, selected: bool) {
        if selected {
            self.at.get_or_insert(self.lines.len());
        }
        self.lines.push(line.into());
    }

    /// The name of the rows that follow, with a rule to the edge.
    fn group(&mut self, name: &str, t: &Theme, width: usize) {
        if !self.lines.is_empty() {
            self.lines.push(Line::default());
        }
        let name = fit(name, width.saturating_sub(4));
        let rule = "─".repeat(width.saturating_sub(name.width() + 1));
        self.lines.push(Line::from(vec![Span::styled(name, t.ink3), " ".into(), Span::styled(rule, t.iron)]));
    }
}

/// The bar of the selected record. It goes quiet while the record has the focus, so only one thing on screen
/// looks live.
fn bar(vault: &VaultScreen, t: &Theme) -> Style {
    if vault.focus == Focus::Recipe { t.on(t.ink, t.iron) } else { t.on(t.on_select, t.select) }
}

fn side_color(kind: &str, t: &Theme) -> Color {
    match kind {
        "kept" => t.amber,
        "edited" => t.pink,
        _ => t.ink3,
    }
}

/// `● title` and `side` at the two ends of a line.
fn row_line(vault: &VaultScreen, row: &RowScreen, title: &str, t: &Theme, width: usize) -> Line<'static> {
    let dot = if row.card.color.is_some() { "● " } else { "" };
    let title = fit(title, width.saturating_sub(2 + dot.width()));
    let side = fit(&row.side, width.saturating_sub(title.width() + dot.width() + 4));
    let gap = " ".repeat(width.saturating_sub(dot.width() + title.width() + side.width() + 2));
    let mut spans = vec![Span::raw(" ")];
    if let Some(color) = row.card.color {
        spans.push(Span::styled(dot, t.tag(color)));
    }
    if row.selected {
        spans.push(format!("{title}{gap}{side} ").into());
        Line::from(spans).style(bar(vault, t))
    } else {
        spans.extend([format!("{title}{gap}").into(), Span::styled(side, side_color(row.kind, t))]);
        Line::from(spans)
    }
}

pub fn draw(vault: &VaultScreen, t: &Theme, area: Rect, frame: &mut Frame) {
    let width = usize::from(area.width);
    let mut sheaf = Sheaf::default();
    let kind = vault.layout.as_ref().map(|l| l.kind);
    if let Some(layout) = &vault.layout
        && !layout.note.is_empty()
    {
        sheaf.lines.extend(prose(&layout.note, width, t.ink2));
    }
    // A board and a tree show their empty columns and folders.
    let bare = vault.rows.is_empty()
        && vault.layout.as_ref().is_none_or(|l| match l.kind {
            "kanban" => l.lanes.is_empty(),
            "tree" => l.folders.is_empty(),
            _ => true,
        });
    if bare {
        if sheaf.lines.is_empty() {
            sheaf.lines.extend(prose(vault.empty, width, t.ink2));
        }
    } else {
        match kind {
            None if vault.columns.is_empty() => list(vault, t, width, &mut sheaf),
            None => table(vault, t, width, &mut sheaf),
            Some("gallery") => gallery(vault, t, width, &mut sheaf),
            Some("kanban") => return kanban(vault, t, area, sheaf.lines, frame),
            Some("calendar") => calendar(vault, t, width, &mut sheaf),
            Some("tree") => tree(vault, t, width, &mut sheaf),
            Some("timeline") => timeline(vault, t, width, &mut sheaf),
            Some("graph") => graph(vault, t, width, &mut sheaf),
            Some("map") => map(vault, t, width, &mut sheaf),
            // A layout from a newer version reads as a list.
            Some(_) => list(vault, t, width, &mut sheaf),
        }
    }
    scrolled(sheaf.lines, sheaf.at.unwrap_or(0), area, frame);
}

fn list(vault: &VaultScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    let mut group = None;
    for row in &vault.rows {
        // Search results are ranked, not grouped.
        if !row.group.is_empty() && group != Some(&row.group) {
            sheaf.group(&row.group, t, width);
            group = Some(&row.group);
        }
        sheaf.push(row_line(vault, row, &row.title, t, width), row.selected);
    }
}

/// The widths of a table's columns: as wide as what is in them, the widest giving way first, and the last
/// left out where not even that fits.
fn columns(vault: &VaultScreen, width: usize) -> Vec<usize> {
    let mut widths: Vec<usize> = vault
        .columns
        .iter()
        .enumerate()
        .map(|(at, label)| {
            let cells = vault.rows.iter().filter_map(|row| row.cells.get(at)).map(|cell| cell.width());
            cells.chain([label.width()]).max().unwrap_or(0).clamp(3, 40)
        })
        .collect();
    let total = |widths: &[usize]| widths.iter().sum::<usize>() + 2 * widths.len().saturating_sub(1) + 1;
    while total(&widths) > width {
        let widest = widths.iter().copied().max().unwrap_or(0);
        if widest > 8 {
            let at = widths.iter().rposition(|w| *w == widest).unwrap_or(0);
            widths[at] -= 1;
        } else if widths.len() > 1 {
            widths.pop();
        } else {
            break;
        }
    }
    widths
}

fn table(vault: &VaultScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    let widths = columns(vault, width);
    let cells = |values: &[String]| {
        let line: Vec<String> = widths.iter().zip(values).map(|(&w, value)| pad(value, w)).collect();
        pad(&format!(" {}", line.join("  ")), width)
    };
    sheaf.push(Line::styled(cells(&vault.columns), t.violet).bold(), false);
    let mut group = None;
    for row in &vault.rows {
        if !row.group.is_empty() && row.group != "All" && group != Some(&row.group) {
            sheaf.group(&row.group, t, width);
            group = Some(&row.group);
        }
        let style = if row.selected { bar(vault, t) } else { Style::new() };
        sheaf.push(Line::styled(cells(&row.cells), style), row.selected);
    }
}

/// Rows that share a group, in order.
fn grouped(rows: &[RowScreen]) -> impl Iterator<Item = &[RowScreen]> {
    rows.chunk_by(|a, b| a.group == b.group)
}

const CARD: usize = 28;

fn card(vault: &VaultScreen, row: &RowScreen, t: &Theme, width: usize) -> Vec<Line<'static>> {
    let edge = if row.selected { "▌" } else { "│" };
    let edge_style = if row.selected { Style::new().fg(t.violet) } else { Style::new().fg(t.iron) };
    let inner = width.saturating_sub(2);
    let line = |spans: Vec<Span<'static>>| {
        let mut all = vec![Span::styled(edge, edge_style), " ".into()];
        all.extend(spans);
        Line::from(all)
    };
    let title = fit(&row.title, inner.saturating_sub(2));
    let dot = match row.card.color {
        Some(color) => Span::styled("● ", t.tag(color)),
        None => "".into(),
    };
    let title_style = if row.selected { bar(vault, t) } else { Style::new().bold() };
    let mut lines = vec![
        line(vec![dot, Span::styled(title, title_style)]),
        line(vec![Span::styled(fit(&row.side, inner), side_color(row.kind, t))]),
    ];
    lines.extend(row.card.lines.iter().map(|l| line(vec![Span::styled(fit(&l.text, inner), t.ink2)])));
    if row.card.image.is_some() {
        lines.push(line(vec![Span::styled("▣ picture", t.ink3)]));
    }
    lines
}

fn gallery(vault: &VaultScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    let across = ((width + 2) / (CARD + 2)).max(1);
    let size = if across == 1 { width } else { CARD };
    for group in grouped(&vault.rows) {
        if group[0].group != "All" && !group[0].group.is_empty() {
            sheaf.group(&group[0].group, t, width);
        }
        for cards in group.chunks(across) {
            let columns: Vec<_> = cards.iter().map(|row| (size, card(vault, row, t, size))).collect();
            if cards.iter().any(|row| row.selected) {
                sheaf.at.get_or_insert(sheaf.lines.len());
            }
            sheaf.lines.extend(beside(&columns, 2));
            sheaf.lines.push(Line::default());
        }
    }
}

/// The columns of a board side by side, as many as fit around the one with the selected card, each scrolled to
/// keep its own in view.
fn kanban(vault: &VaultScreen, t: &Theme, area: Rect, mut head: Vec<Line<'static>>, frame: &mut Frame) {
    let Some(layout) = &vault.layout else { return };
    let width = usize::from(area.width);
    let lanes = &layout.lanes;
    let across = ((width + 2) / 20).clamp(1, lanes.len().max(1));
    let size = (width + 2) / across - 2;
    let selected = vault.rows.iter().find(|row| row.selected).map(|row| &row.group);
    let live = selected.and_then(|group| lanes.iter().position(|lane| lane == group)).unwrap_or(0);
    let first = live.saturating_sub(across / 2).min(lanes.len().saturating_sub(across));
    if lanes.len() > across {
        let note = format!("Columns {}–{} of {}.", first + 1, first + across, lanes.len());
        head.push(Line::styled(note, t.ink3));
    }
    let room = usize::from(area.height).saturating_sub(head.len() + 2);
    let columns: Vec<_> = lanes
        .iter()
        .skip(first)
        .take(across)
        .map(|lane| {
            let mut sheaf = Sheaf::default();
            let members: Vec<&RowScreen> = vault.rows.iter().filter(|row| &row.group == lane).collect();
            for row in &members {
                for (at, line) in card(vault, row, t, size).into_iter().enumerate() {
                    sheaf.push(line, row.selected && at == 0);
                }
                sheaf.lines.push(Line::default());
            }
            let skip = sheaf.at.unwrap_or(0).saturating_sub(room / 2).min(sheaf.lines.len().saturating_sub(room));
            let name = fit(&format!("{lane} {}", members.len()), size);
            let mut column = vec![Line::styled(name, t.violet).bold(), Line::styled("─".repeat(size), t.iron)];
            column.extend(sheaf.lines.into_iter().skip(skip).take(room));
            (size, column)
        })
        .collect();
    head.extend(beside(&columns, 2));
    scrolled(head, 0, area, frame);
}

const WEEKDAYS: &str = " Mo  Tu  We  Th  Fr  Sa  Su ";

/// A month as weeks from Monday, with each day that has something marked.
fn month(members: &[RowScreen], today: &str, t: &Theme) -> Vec<Line<'static>> {
    let Some(first) = members[0].card.day.as_deref().and_then(|day| day.get(..8)) else { return Vec::new() };
    let Ok(start) = format!("{first}01").parse::<jiff::civil::Date>() else { return Vec::new() };
    let mut lines = vec![Line::styled(WEEKDAYS, t.ink3)];
    let mut week = vec![Span::raw("    ".repeat(start.weekday().to_monday_zero_offset() as usize))];
    let mut column = start.weekday().to_monday_zero_offset();
    for day in 1..=start.days_in_month() {
        let date = format!("{first}{day:02}");
        let due = members.iter().filter(|row| row.card.day.as_deref() == Some(date.as_str()));
        let tones: Vec<&str> = due.map(|row| row.card.tone).collect();
        let mut style = match () {
            () if tones.is_empty() => Style::new().fg(t.ink2),
            () if tones.contains(&"bad") => t.on(t.on_bright, t.bad),
            () if tones.contains(&"warn") => t.on(t.on_bright, t.amber),
            () => t.on(t.on_select, t.select),
        };
        if date == today {
            style = style.underlined().bold();
        }
        week.extend([" ".into(), Span::styled(format!("{day:>2}"), style), " ".into()]);
        column += 1;
        if column == 7 {
            column = 0;
            lines.push(Line::from(std::mem::take(&mut week)));
        }
    }
    if !week.is_empty() {
        lines.push(Line::from(week));
    }
    lines
}

fn toned(tone: &str, t: &Theme) -> Style {
    match tone {
        "bad" => Style::new().fg(t.bad),
        "warn" => Style::new().fg(t.amber),
        _ => Style::new(),
    }
}

fn calendar(vault: &VaultScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    let today = vault.layout.as_ref().map_or("", |l| l.today.as_str());
    for group in grouped(&vault.rows) {
        sheaf.group(&group[0].group, t, width);
        sheaf.lines.extend(month(group, today, t));
        for row in group {
            let line = row_line(vault, row, &row.title, t, width);
            let line = if row.selected { line } else { line.patch_style(toned(row.card.tone, t)) };
            sheaf.push(line, row.selected);
        }
    }
}

fn tree(vault: &VaultScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    let Some(layout) = &vault.layout else { return };
    let leaves = |path: &str, depth: usize, sheaf: &mut Sheaf| {
        let inside: Vec<&RowScreen> = vault.rows.iter().filter(|row| row.group == path).collect();
        for (at, row) in inside.iter().enumerate() {
            let branch = if at + 1 < inside.len() { "├─" } else { "└─" };
            let indent = format!("{}{branch}", "  ".repeat(depth));
            let line = row_line(vault, row, &row.title, t, width.saturating_sub(indent.width()));
            let style = line.style;
            let mut spans = vec![Span::styled(indent, t.iron)];
            spans.extend(line.spans.into_iter().map(|s| Span::styled(s.content, style.patch(s.style))));
            sheaf.push(Line::from(spans), row.selected);
        }
    };
    let folder = |name: &str, depth: usize| Line::styled(format!("{}▾ {name}", "  ".repeat(depth)), t.violet);
    for found in &layout.folders {
        sheaf.push(folder(&found.name, found.depth), false);
        leaves(&found.path, found.depth + 1, sheaf);
    }
    if vault.rows.iter().any(|row| row.group == "No folder") {
        sheaf.push(folder("No folder", 0), false);
        leaves("No folder", 1, sheaf);
    }
}

fn timeline(vault: &VaultScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    for group in grouped(&vault.rows) {
        sheaf.group(&group[0].group, t, width);
        for row in group {
            let title = format!("● {}", row.title);
            let line = row_line(vault, row, &title, t, width);
            let line = if row.selected { line } else { line.patch_style(toned(row.card.tone, t)) };
            sheaf.push(line, row.selected);
        }
    }
}

/// The record, then what it links to and what links to it.
fn linked(vault: &VaultScreen, row: &RowScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    sheaf.push(row_line(vault, row, &row.title, t, width), row.selected);
    for line in &row.card.lines {
        sheaf.push(Line::styled(format!("   {}", fit(&line.text, width.saturating_sub(3))), t.ink2), false);
    }
}

fn graph(vault: &VaultScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    for group in grouped(&vault.rows) {
        sheaf.group(&group[0].group, t, width);
        for row in group {
            linked(vault, row, t, width, sheaf);
        }
    }
}

fn map(vault: &VaultScreen, t: &Theme, width: usize, sheaf: &mut Sheaf) {
    for row in &vault.rows {
        linked(vault, row, t, width, sheaf);
    }
}
