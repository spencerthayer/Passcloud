//! Paints the [`Screen`](passcloud_app::screen) that every painter gets. It decides nothing.

use passcloud_app::{
    Action, App, Focus, key_name,
    screen::{LockScreen, VaultScreen},
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph, Wrap},
};
use unicode_width::UnicodeWidthStr;

use super::{
    dialogs, item, layouts,
    text::{fit, hatch, keys, pieces, prose, rule, typed, wrap},
    theme::Theme,
};

const LOGO: [&str; 5] = [
    "1111 1111 1111 1111 1111 1000 1111 1001 1110",
    "1001 1001 1000 1000 1000 1000 1001 1001 1001",
    "1111 1111 1111 1111 1000 1000 1001 1001 1001",
    "1000 1001 0001 0001 1000 1000 1001 1001 1001",
    "1000 1001 1111 1111 1111 1111 1111 1111 1110",
];
const LOGO_WIDTH: u16 = 44;

pub fn draw(app: &App, t: &Theme, frame: &mut Frame) {
    let area = frame.area();
    frame.render_widget(Block::new().style(Style::new().fg(t.ink).bg(t.ground)), area);
    if area.width < 40 || area.height < 12 {
        frame.render_widget(Paragraph::new("Make this window larger.").wrap(Wrap { trim: true }), area);
        return;
    }
    let screen = app.screen(key_name);
    let wide = area.width >= 80;
    let roomy = area.height >= 20;
    let big = wide && area.height >= 30;
    let side = if wide { 3 } else { 2 };
    let inner =
        Rect { x: side, y: u16::from(roomy), width: area.width - 2 * side, height: area.height - 2 * u16::from(roomy) };

    let status = screen.vault.as_ref().and_then(|v| v.status.as_ref());
    // A long report, such as of a sync, takes the lines it needs.
    let status = status.map(|s| {
        let room = usize::from(inner.width).saturating_sub(10);
        let mut lines = wrap(&s.text, room);
        if lines.len() > 3 {
            lines.truncate(3);
            lines[2] = fit(&format!("{}…", lines[2]), room);
        }
        (s.bad, lines)
    });
    let foot_height = status.as_ref().map_or(1, |(_, lines)| lines.len() as u16);
    let scope = screen.vault.as_ref().and_then(|v| v.scope.as_ref());

    let [head, _, meta, _, scoped, main, _, prompt, _, foot] = Layout::vertical([
        Constraint::Length(if big { 4 } else { 1 }),
        Constraint::Length(1),
        Constraint::Length(u16::from(roomy)),
        Constraint::Length(u16::from(roomy)),
        Constraint::Length(u16::from(scope.is_some())),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(if big { 3 } else { 1 }),
        Constraint::Length(u16::from(roomy)),
        Constraint::Length(foot_height),
    ])
    .areas(inner);

    header(t, screen.version, big, head, frame);
    if let Some(lock) = &screen.lock {
        return lock_screen(app, lock, t, area, frame);
    }
    let Some(vault) = &screen.vault else { return };

    let other = if vault.other > 0 { format!(", {} other", vault.other) } else { String::new() };
    let meta_line = Line::from(vec![
        Span::styled(format!("{}   ", screen.place), t.ink2),
        Span::styled("◆ ", t.pink),
        Span::styled(vault.fingerprint.clone(), t.ink),
        Span::styled(format!("   {} made, {} kept{other}", vault.made, vault.kept), t.ink2),
    ]);
    frame.render_widget(meta_line, meta);
    if let Some(scope) = scope {
        // What has a key of its own, then what is found by name in the commands.
        let mut spans = vec![Span::styled(format!("{}  ", scope.label), t.violet).bold()];
        for action in scope.actions.iter().filter(|a| !a.key.is_empty()) {
            spans.push(Span::styled(format!(" {} ", action.key), t.ink2));
            spans.push(Span::styled(action.label.clone().into_owned(), t.ink3));
        }
        let named: Vec<&str> = scope.actions.iter().filter(|a| a.key.is_empty()).map(|a| &*a.label).collect();
        if !named.is_empty() {
            spans.push(Span::styled("  ctrl+p ", t.ink2));
            spans.push(Span::styled(named.join(", "), t.ink3));
        }
        frame.render_widget(Line::from(spans), scoped);
    }

    // Anything but a plain list takes the whole width, and a record takes its place once opened.
    let whole = vault.layout.is_some() || !vault.columns.is_empty();
    if wide && !whole {
        let width = if area.width >= 100 { 44 } else { 30 };
        let [left, _, right] =
            Layout::horizontal([Constraint::Length(width), Constraint::Length(4), Constraint::Fill(1)]).areas(main);
        layouts::draw(vault, t, left, frame);
        item::draw(app, vault, t, Rect { width: right.width.min(72), ..right }, frame);
    } else if vault.focus == Focus::Recipe {
        item::draw(app, vault, t, Rect { width: main.width.min(100), ..main }, frame);
    } else {
        layouts::draw(vault, t, main, frame);
    }

    let live = vault.focus == Focus::Prompt && vault.dialog.is_none();
    let sign = if live { Style::new().fg(t.green).bold() } else { Style::new().fg(t.ink3).bold() };
    let hint = if wide { "Find an account, or type any site" } else { "Find or type any site" };
    let mut lines = vec![typed(
        &app.prompt,
        hint,
        false,
        live,
        t,
        prompt.width.saturating_sub(4),
        vec![Span::styled("  > ", sign)],
    )];
    lines.extend((1..prompt.height).map(|_| Line::styled(":::", if live { t.green } else { t.iron })));
    frame.render_widget(Paragraph::new(lines), prompt);

    match status {
        Some((bad, lines)) => {
            let (tag, color, tag_color) = if bad { (" ERROR ", t.bad, t.bad) } else { (" OKAY! ", t.okay, t.okay_tag) };
            frame.render_widget(Block::new().style(t.on(t.on_bright, color)), foot);
            let lines: Vec<Line> = lines
                .into_iter()
                .enumerate()
                .map(|(at, text)| {
                    let tag = if at == 0 {
                        Span::styled(tag, t.on(t.on_bright, tag_color)).bold()
                    } else {
                        Span::raw("       ")
                    };
                    Line::from(vec![tag, format!(" {text}").into()])
                })
                .collect();
            frame.render_widget(Paragraph::new(lines).style(t.on(t.on_bright, color)), foot);
        }
        None => footer(app, vault, wide, t, foot, frame),
    }
    if let Some(shown) = &vault.dialog {
        dialogs::draw(app, shown, t, area, frame);
    }
}

fn header(t: &Theme, version: &'static str, big: bool, area: Rect, frame: &mut Frame) {
    if !big {
        let name = "Passcloud ";
        let rest = area.width - name.len() as u16;
        frame.render_widget(Line::from(vec![Span::styled(name, t.pink).bold(), hatch(t, rest)]), area);
        return;
    }
    let after = area.width.saturating_sub(6 + 1 + LOGO_WIDTH + 1);
    let gap = " ".repeat(usize::from(LOGO_WIDTH).saturating_sub(version.len()));
    let mut lines = vec![Line::from(vec![
        hatch(t, 6),
        format!(" {gap}").into(),
        Span::styled(version, t.violet),
        " ".into(),
        hatch(t, after),
    ])];
    for row in 0..3 {
        // Two pixels per cell, one above the other.
        let pixel = |y: usize, x: usize| LOGO.get(y).is_some_and(|line| line.as_bytes()[x] == b'1');
        let mut spans = vec![hatch(t, 6), " ".into()];
        spans.extend((0..usize::from(LOGO_WIDTH)).map(|x| {
            let cell = match (pixel(row * 2, x), pixel(row * 2 + 1, x)) {
                (true, true) => "█",
                (true, false) => "▀",
                (false, true) => "▄",
                (false, false) => " ",
            };
            Span::styled(cell, t.logo(x, LOGO_WIDTH.into()))
        }));
        spans.extend([" ".into(), hatch(t, after)]);
        lines.push(Line::from(spans));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

/// Shows the part of the lines that has the given one in it.
pub fn scrolled(lines: Vec<Line>, at: usize, area: Rect, frame: &mut Frame) {
    let height = usize::from(area.height);
    let last = lines.len().saturating_sub(height);
    let first = if at < height { 0 } else { (at - height / 2).min(last) };
    let shown: Vec<Line> = lines.into_iter().skip(first).take(height).collect();
    frame.render_widget(Paragraph::new(shown), area);
}

// ── Footer ──────────────────────────────────────────────────────────────────────────────

fn footer(app: &App, vault: &VaultScreen, wide: bool, t: &Theme, area: Rect, frame: &mut Frame) {
    let recipe = vault.focus == Focus::Recipe;
    // Letters are typed into the login, so they are no shortcuts there.
    let typing = recipe && app.is_typing();
    let mut hints: Vec<(&str, &str, bool)> = Vec::new();
    if !wide && recipe && !vault.hints.iter().any(|h| h.action == Action::Back) {
        hints.push(("esc", "back", false));
    }
    if typing {
        hints.push(("tab", "done", false));
    }
    for hint in &vault.hints {
        let key: &str = &hint.key;
        if key.is_empty() || typing && key.chars().count() == 1 {
            continue;
        }
        hints.push((key, &hint.label, hint.action == Action::Commands));
    }
    let kanban = vault.layout.as_ref().is_some_and(|l| l.kind == "kanban");
    if recipe && !typing && vault.item.as_ref().is_some_and(|i| !i.settings.is_empty()) {
        hints.push(("←/→", "change", false));
    } else if kanban && vault.focus == Focus::List {
        hints.push(("←/→", "move card", false));
    }
    if !typing && !vault.hints.iter().any(|h| h.action == Action::Focus) {
        hints.push(("tab", "change focus", false));
    }
    // What does not fit goes from the end, but the list of all commands stays.
    let width = |hints: &[(&str, &str, bool)]| {
        hints.iter().map(|(k, l, _)| k.width() + 1 + l.width() + 3).sum::<usize>().saturating_sub(3)
    };
    while width(&hints) > usize::from(area.width) {
        let Some(at) = hints.iter().rposition(|(.., keep)| !keep) else { break };
        hints.remove(at);
    }
    let shown: Vec<(&str, &str)> = hints.iter().map(|&(k, l, _)| (k, l)).collect();
    if let Some(line) = keys(&shown, t, area.width.into()).into_iter().next() {
        frame.render_widget(line, area);
    }
}

// ── Lock screen ─────────────────────────────────────────────────────────────────────────

fn lock_screen(app: &App, lock: &LockScreen, t: &Theme, screen: Rect, frame: &mut Frame) {
    let width = usize::from(66.min(screen.width - 2)) - 4;
    let sign = Span::styled("> ", Style::new().fg(t.green).bold());
    let title = match &lock.vault {
        Some(vault) => format!("{} · {vault}", lock.title),
        None => lock.title.to_owned(),
    };
    let mut lines = vec![rule(&title, t, width), Line::default()];
    // The whole secret, on as many lines as it takes: it is being written down.
    if let Some(secret) = &lock.reveal {
        lines.extend(pieces(secret, width).into_iter().map(|line| Line::styled(line, t.pink).bold()));
        lines.push(Line::default());
    }
    let mut at = 0;
    if lock.deriving {
        lines.push(Line::styled("Deriving key…", t.ink2));
    } else if lock.field {
        lines.push(typed(&app.lock.input, lock.hint, lock.hidden, true, t, width as u16 - 2, vec![sign]));
    } else {
        lines.extend(prose(lock.hint, width, t.ink));
        lines.push(Line::default());
        for (i, option) in lock.options.iter().enumerate() {
            let number = format!(" {} ", i + 1);
            let label = fit(option.label, width.saturating_sub(number.width()));
            lines.push(if option.selected {
                at = lines.len();
                let gap = " ".repeat(width.saturating_sub(number.width() + label.width()));
                Line::styled(format!("{number}{label}{gap}"), t.on(t.on_select, t.select))
            } else {
                Line::from(vec![Span::styled(number, t.ink3), label.into()])
            });
            let detail = wrap(option.detail, width.saturating_sub(3));
            lines.extend(detail.into_iter().map(|line| Line::styled(format!("   {line}"), t.ink2)));
        }
    }
    lines.push(Line::default());
    if let Some(note) = &lock.note {
        lines.extend(prose(note, width, if lock.bad { t.bad } else { t.ink2 }));
        lines.push(Line::default());
    }
    let mut foot: Vec<Line> =
        lock.keys.iter().flat_map(|key| keys(&[(key.key, key.label.as_str())], t, width)).collect();
    let mut hints = Vec::with_capacity(4);
    if !lock.field {
        hints.push(("↑/↓", "choose"));
    }
    hints.push(("enter", lock.enter));
    if lock.back {
        hints.push(("esc", "back"));
    }
    hints.push(("ctrl+c", "quit"));
    foot.extend(keys(&hints, t, width));
    boxed(Modal { head: Vec::new(), body: lines, at, foot, width: 66 }, t, screen, frame);
}

// ── Boxes ───────────────────────────────────────────────────────────────────────────────

/// What a box over the screen holds: what stays on top and at the bottom, and between them lines that scroll
/// to keep one in view.
pub struct Modal {
    pub head: Vec<Line<'static>>,
    pub body: Vec<Line<'static>>,
    /// The line of the body to keep in view.
    pub at: usize,
    pub foot: Vec<Line<'static>>,
    pub width: u16,
}

pub fn boxed(modal: Modal, t: &Theme, screen: Rect, frame: &mut Frame) {
    let Modal { head, body, at, foot, width } = modal;
    let width = width.min(screen.width - 2);
    let total = head.len() + body.len() + foot.len();
    // Blank lines around the content, where there is room for them.
    let spare = if total + 4 <= usize::from(screen.height) { 2 } else { 0 };
    let height = (total + 2 + spare).min(usize::from(screen.height)) as u16;
    let area = Rect { x: (screen.width - width) / 2, y: (screen.height - height) / 2, width, height };
    let border = Block::bordered().border_type(BorderType::Rounded).border_style(t.violet);
    frame.render_widget(Clear, area);
    frame.render_widget(border.style(Style::new().fg(t.ink).bg(t.ground)), area);
    let inside = Rect {
        x: area.x + 2,
        y: area.y + 1 + spare as u16 / 2,
        width: width - 4,
        height: height.saturating_sub(2 + spare as u16 / 2),
    };
    let room = usize::from(inside.height).saturating_sub(head.len() + foot.len()).max(1);
    let first = if body.len() <= room { 0 } else { at.saturating_sub(room / 2).min(body.len() - room) };
    let mut lines = head;
    let clipped = body.len().saturating_sub(first) > room;
    lines.extend(body.into_iter().skip(first).take(room));
    lines.extend(foot);
    frame.render_widget(Paragraph::new(lines), inside);
    // Says that there is more above or below.
    let corner = Rect { x: area.right() - 4, width: 2, height: 1, y: area.y };
    if first > 0 {
        frame.render_widget(Line::styled("▲ ", t.violet), corner);
    }
    if clipped {
        frame.render_widget(Line::styled("▼ ", t.violet), Rect { y: area.bottom() - 1, ..corner });
    }
}
