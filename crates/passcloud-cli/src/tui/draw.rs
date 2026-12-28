use passcloud_app::{
    Action, App, Changes, Choice, Dialog, Flow, Focus, Input, SETTINGS_NOTE, Setting, Side, Step, changes, commands,
    empty_list, history, lock_hint, lock_note, lock_title, origin, toggles,
};
use passcloud_core::{SiteRecipe, normalize_site};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph, Wrap},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::theme::Theme;

/// Always the same length, so a hidden password does not show how long it is.
const MASK: &str = "••••••••••••••••";
const HATCH: &str = "╱";

const LOGO: [&str; 5] = [
    "1111 1111 1111 1111 1111 1000 1111 1001 1110",
    "1001 1001 1000 1000 1000 1000 1001 1001 1001",
    "1111 1111 1111 1111 1000 1000 1001 1001 1001",
    "1000 1001 0001 0001 1000 1000 1001 1001 1001",
    "1000 1001 1111 1111 1111 1111 1111 1111 1110",
];
const LOGO_WIDTH: u16 = 44;

pub fn draw(app: &App, t: &Theme, frame: &mut Frame) {
    let screen = frame.area();
    frame.render_widget(Block::new().style(Style::new().fg(t.ink).bg(t.ground)), screen);
    if screen.width < 40 || screen.height < 12 {
        frame.render_widget(Paragraph::new("Make this window larger.").wrap(Wrap { trim: true }), screen);
        return;
    }
    let wide = screen.width >= 80;
    let roomy = screen.height >= 20;
    let big = wide && screen.height >= 30;
    let side = if wide { 3 } else { 2 };
    let area = Rect {
        x: side,
        y: u16::from(roomy),
        width: screen.width - 2 * side,
        height: screen.height - 2 * u16::from(roomy),
    };

    let [head, _, meta, _, main, _, prompt, _, foot] = Layout::vertical([
        Constraint::Length(if big { 4 } else { 1 }),
        Constraint::Length(1),
        Constraint::Length(u16::from(roomy)),
        Constraint::Length(u16::from(roomy)),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(if big { 3 } else { 1 }),
        Constraint::Length(u16::from(roomy)),
        Constraint::Length(1),
    ])
    .areas(area);

    header(t, big, head, frame);
    let Some(session) = &app.session else { return lock(app, t, screen, frame) };

    let items = session.items();
    let kept = items.iter().filter(|item| item.is_kept()).count();
    let words = session.fingerprint();
    let meta_line = Line::from(vec![
        Span::styled(format!("{}   ", app.place), t.ink2),
        Span::styled("◆ ", t.pink),
        Span::styled(words, t.ink),
        Span::styled(format!("   {} made, {kept} kept", items.len() - kept), t.ink2),
    ]);
    frame.render_widget(meta_line, meta);

    if wide {
        let width = if screen.width >= 100 { 44 } else { 30 };
        let [left, _, right] =
            Layout::horizontal([Constraint::Length(width), Constraint::Length(4), Constraint::Fill(1)]).areas(main);
        list(app, t, left, frame);
        item(app, t, Rect { width: right.width.min(72), ..right }, frame);
    } else if app.focus == Focus::Recipe {
        item(app, t, main, frame);
    } else {
        list(app, t, main, frame);
    }

    let live = app.focus == Focus::Prompt && app.dialog.is_none();
    let sign = if live { Style::new().fg(t.green).bold() } else { Style::new().fg(t.ink3).bold() };
    let hint = if wide { "Find an account, or type any site" } else { "Find or type any site" };
    let mut lines =
        vec![typed(&app.prompt, hint, false, live, t, prompt.width.saturating_sub(4), Span::styled("  > ", sign))];
    lines.extend((1..prompt.height).map(|_| Line::styled(":::", if live { t.green } else { t.iron })));
    frame.render_widget(Paragraph::new(lines), prompt);

    footer(app, t, wide, foot, frame);
    if let Some(shown) = &app.dialog {
        dialog(shown, app, t, screen, frame);
    }
}

fn header(t: &Theme, big: bool, area: Rect, frame: &mut Frame) {
    let hatch = |width: u16| Span::styled(HATCH.repeat(width.into()), t.violet);
    if !big {
        let name = "Passcloud ";
        let rest = area.width - name.len() as u16;
        frame.render_widget(Line::from(vec![Span::styled(name, t.pink).bold(), hatch(rest)]), area);
        return;
    }
    let after = area.width.saturating_sub(6 + 1 + LOGO_WIDTH + 1);
    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    let gap = " ".repeat(usize::from(LOGO_WIDTH) - version.len());
    let mut lines = vec![Line::from(vec![
        hatch(6),
        format!(" {gap}").into(),
        Span::styled(version, t.violet),
        " ".into(),
        hatch(after),
    ])];
    for row in 0..3 {
        // Two pixels per cell, one above the other.
        let pixel = |y: usize, x: usize| LOGO.get(y).is_some_and(|line| line.as_bytes()[x] == b'1');
        let mut spans = vec![hatch(6), " ".into()];
        spans.extend((0..usize::from(LOGO_WIDTH)).map(|x| {
            let cell = match (pixel(row * 2, x), pixel(row * 2 + 1, x)) {
                (true, true) => "█",
                (true, false) => "▀",
                (false, true) => "▄",
                (false, false) => " ",
            };
            Span::styled(cell, t.logo(x, LOGO_WIDTH.into()))
        }));
        spans.extend([" ".into(), hatch(after)]);
        lines.push(Line::from(spans));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

// ── Accounts ────────────────────────────────────────────────────────────────────────────

fn list(app: &App, t: &Theme, area: Rect, frame: &mut Frame) {
    let rows = app.rows();
    if rows.is_empty() {
        frame.render_widget(Paragraph::new(empty_list(app)).style(t.ink2).wrap(Wrap { trim: true }), area);
        return;
    }
    let width = usize::from(area.width);
    let mut lines = Vec::with_capacity(rows.len() * 2);
    let mut at = 0;
    let mut group = None;
    for row in &rows {
        // Search results are ranked, not grouped.
        if !row.group.is_empty() && group != Some(&row.group) {
            if group.is_some() {
                lines.push(Line::default());
            }
            group = Some(&row.group);
            let name = fit(&row.group, width.saturating_sub(4));
            let rule = "─".repeat(width.saturating_sub(name.width() + 1));
            lines.push(Line::from(vec![Span::styled(name, t.ink3), " ".into(), Span::styled(rule, t.iron)]));
        }
        let picked = app.selected.as_ref() == Some(&row.choice);
        if picked {
            at = lines.len();
        }
        let (side, color) = match &row.side {
            Side::Login(login) => (login.as_str(), t.ink3),
            Side::Kept => ("kept", t.amber),
            Side::Edited => ("edited", t.pink),
            Side::Of(name) => (name.as_str(), t.ink3),
        };
        let title = fit(&row.title, width.saturating_sub(2));
        let side = fit(side, width.saturating_sub(title.width() + 4));
        let gap = " ".repeat(width.saturating_sub(title.width() + side.width() + 2));
        // The bar goes quiet while the recipe has focus, so only one thing on screen looks live.
        let bar = if app.focus == Focus::Recipe { t.on(t.ink, t.iron) } else { t.on(t.on_select, t.select) };
        lines.push(if picked {
            Line::styled(format!(" {title}{gap}{side} "), bar)
        } else {
            Line::from(vec![Span::raw(format!(" {title}{gap}")), Span::styled(side, color)])
        });
    }
    scrolled(lines, at, area, frame);
}

/// Shows the part of the lines that has the given one in it.
fn scrolled(lines: Vec<Line>, at: usize, area: Rect, frame: &mut Frame) {
    let height = usize::from(area.height);
    let last = lines.len().saturating_sub(height);
    let first = if at < height { 0 } else { (at - height / 2).min(last) };
    let shown: Vec<Line> = lines.into_iter().skip(first).take(height).collect();
    frame.render_widget(Paragraph::new(shown), area);
}

// ── The open account ────────────────────────────────────────────────────────────────────

fn item(app: &App, t: &Theme, area: Rect, frame: &mut Frame) {
    let Some(selected) = &app.selected else { return };
    let width = usize::from(area.width);
    let (title, origin) = match (selected, app.item()) {
        (Choice::New, _) => {
            let site = app.fresh.as_ref().map(|r| normalize_site(&r.config.site)).unwrap_or_default();
            (site, "Made just now, not saved.".to_owned())
        }
        (_, Some(item)) => (item.title.clone(), origin(item)),
        _ => return,
    };
    let star = if app.item().is_some_and(|item| item.favorite) { " ★" } else { "" };
    let mut lines = vec![rule(&format!("{title}{star}"), t, width)];
    lines.extend(wrap(&origin, width).into_iter().map(|line| Line::styled(line, t.ink2)));
    lines.push(Line::default());
    lines.extend(value(app, t, width));
    lines.push(Line::default());
    if let Some(changes) = changes(app) {
        lines.extend(diff(&changes, t, width));
    }

    let mut at = 0;
    if let Some(recipe) = app.recipe() {
        for setting in Setting::of(recipe) {
            let live = app.focus == Focus::Recipe && app.setting == setting;
            if live {
                at = lines.len();
            }
            lines.push(setting_line(app, t, recipe, setting, live, width));
        }
    } else if let Some(item) = app.item() {
        let login = if item.login().is_empty() { "none" } else { item.login() };
        lines.push(Line::from(vec![
            Span::styled(" login      ", t.ink3),
            Span::raw(fit(login, width.saturating_sub(12))),
        ]));
    }
    scrolled(lines, at, area, frame);
}

fn value(app: &App, t: &Theme, width: usize) -> Vec<Line<'static>> {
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
    match app.password() {
        Some(Ok(_)) if !app.shown => push(vec![fit(MASK, inner).into()], inner.min(MASK.width())),
        Some(Ok(secret)) => {
            for part in pieces(&secret, inner) {
                let used = part.width();
                push(part.chars().map(|c| Span::styled(c.to_string(), character(c, t))).collect(), used);
            }
        }
        Some(Err(e)) => {
            for line in wrap(&e.to_string(), inner) {
                let used = line.width();
                push(vec![Span::styled(line, t.ink2)], used);
            }
        }
        None => push(vec![Span::styled("No password", t.ink2)], 11),
    }
    lines.push(blank());
    lines
}

/// Digits and symbols stand out, so `0` and `O` are easier to tell apart.
fn character(c: char, t: &Theme) -> Color {
    if c.is_ascii_digit() {
        t.blue
    } else if c.is_alphabetic() || c.is_whitespace() {
        t.ink
    } else {
        t.pink
    }
}

fn diff(changes: &Changes, t: &Theme, width: usize) -> Vec<Line<'static>> {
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
    lines.extend(wrap(changes.note, width).into_iter().map(|line| Line::styled(line, t.ink2)));
    lines.push(Line::default());
    lines
}

fn setting_line(
    app: &App,
    t: &Theme,
    recipe: &SiteRecipe,
    setting: Setting,
    live: bool,
    width: usize,
) -> Line<'static> {
    let bar = if live { t.on(t.on_select, t.select) } else { Style::new() };
    let quiet = |color| if live { bar } else { Style::new().fg(color) };
    let label = Span::styled(format!(" {:<11}", setting.label()), quiet(t.ink3));
    let room = width.saturating_sub(12);
    if live && setting == Setting::Login {
        let line = typed(&app.login, "none", false, app.dialog.is_none(), t, room as u16, label);
        return line.style(bar);
    }
    let shown = fit(&setting.show(recipe, app.this_year), room.saturating_sub(4));
    let mut spans = vec![label];
    let mut used = 12 + shown.width();
    if let Some(on) = setting.switch(recipe) {
        spans.extend([
            Span::styled(if on { "● " } else { "○ " }, quiet(if on { t.green } else { t.ink })),
            shown.into(),
        ]);
        used += 2;
    } else if setting == Setting::Login {
        let color = if recipe.config.login.is_empty() { t.ink3 } else { t.ink };
        spans.push(Span::styled(shown, quiet(color)));
    } else {
        spans.extend([Span::styled("‹ ", quiet(t.iron)), shown.into(), Span::styled(" ›", quiet(t.iron))]);
        used += 4;
    }
    spans.push(" ".repeat(width.saturating_sub(used)).into());
    Line::from(spans).style(bar)
}

// ── Footer ──────────────────────────────────────────────────────────────────────────────

fn footer(app: &App, t: &Theme, wide: bool, area: Rect, frame: &mut Frame) {
    if let Some(status) = app.status() {
        let (tag, color, tag_color) =
            if status.bad { (" ERROR ", t.bad, t.bad) } else { (" OKAY! ", t.okay, t.okay_tag) };
        let text = fit(&status.text, usize::from(area.width).saturating_sub(9));
        frame.render_widget(Block::new().style(t.on(t.on_bright, color)), area);
        let line = Line::from(vec![Span::styled(tag, t.on(t.on_bright, tag_color)).bold(), format!(" {text}").into()]);
        frame.render_widget(line.style(t.on(t.on_bright, color)), area);
        return;
    }
    let typing = app.is_typing();
    let tiny = area.width < 46;
    let mut hints = Vec::new();
    if !wide && app.focus == Focus::Recipe {
        hints.push(("esc", "back"));
    }
    if app.can(Action::Copy) {
        hints.push(if app.focus != Focus::Recipe {
            ("enter", "copy")
        } else if typing {
            ("tab", "done")
        } else {
            ("c", "copy")
        });
        if tiny {
            hints.push(("ctrl+p", "commands"));
        }
        hints.push((if typing { "ctrl+o" } else { "r" }, if app.shown { "hide" } else { "show" }));
    }
    if app.can(Action::Save) {
        hints.push(("ctrl+s", "save"));
    }
    if app.can(Action::Undo) && !typing {
        hints.extend([("o", "copy old"), ("u", "undo")]);
    }
    // Early on, because on a narrow screen the last ones do not fit and this one lists them all.
    if !tiny || !app.can(Action::Copy) {
        hints.push(("ctrl+p", "commands"));
    }
    if app.focus == Focus::Recipe && !typing && app.recipe().is_some() {
        hints.push(("←/→", "change"));
    }
    hints.push(("tab", "change focus"));
    if app.all_hints {
        hints.push(("↑/↓", "choose"));
        if app.can(Action::NewVersion) && !typing {
            hints.push(("v", "new version"));
        }
        hints.extend([("ctrl+l", "lock"), ("ctrl+c", "quit")]);
    }
    hints.push(("ctrl+g", if app.all_hints { "less" } else { "more" }));
    frame.render_widget(keys(&hints, t, area.width), area);
}

/// `enter copy • tab change focus`, as many as fit.
fn keys(hints: &[(&str, &str)], t: &Theme, width: u16) -> Line<'static> {
    let mut spans = Vec::new();
    let mut used = 0;
    for (key, label) in hints {
        let gap = if used == 0 { 0 } else { 3 };
        used += gap + key.width() + 1 + label.width();
        if used > usize::from(width) {
            break;
        }
        if gap > 0 {
            spans.push(Span::styled(" • ", t.iron));
        }
        spans.extend([Span::styled((*key).to_owned(), t.ink2), Span::styled(format!(" {label}"), t.ink3)]);
    }
    Line::from(spans)
}

// ── Dialogs ─────────────────────────────────────────────────────────────────────────────

/// Draws the frame of a dialog around its lines.
fn boxed(lines: Vec<Line>, t: &Theme, screen: Rect, frame: &mut Frame) {
    let width = 66.min(screen.width - 2);
    let height = (lines.len() as u16 + 4).min(screen.height);
    let area = Rect { x: (screen.width - width) / 2, y: (screen.height - height) / 2, width, height };
    let border = Block::bordered().border_type(BorderType::Rounded).border_style(t.violet);
    frame.render_widget(Clear, area);
    frame.render_widget(border.style(Style::new().fg(t.ink).bg(t.ground)), area);
    let inside = Rect { x: area.x + 2, y: area.y + 2, width: width - 4, height: height.saturating_sub(3) };
    frame.render_widget(Paragraph::new(lines), inside);
}

fn lock(app: &App, t: &Theme, screen: Rect, frame: &mut Frame) {
    let width = usize::from(66.min(screen.width - 2)) - 4;
    let sign = Span::styled("> ", Style::new().fg(t.green).bold());
    let mut lines = vec![rule(lock_title(app), t, width), Line::default()];
    // The whole secret, on as many lines as it takes: it is being written down.
    if let Some(secret) = app.new_secret() {
        lines.extend(pieces(&secret, width).into_iter().map(|line| Line::styled(line, t.pink).bold()));
        lines.push(Line::default());
    }
    let step = app.lock_step();
    if app.is_deriving() {
        lines.push(Line::styled("Deriving key…", t.ink2));
    } else if app.lock_types() {
        let hidden = !matches!(step, Step::File | Step::Record | Step::Discard);
        lines.push(typed(&app.lock.input, lock_hint(app), hidden, true, t, width as u16 - 2, sign));
    } else {
        lines.extend(wrap(lock_hint(app), width).into_iter().map(Line::from));
        lines.push(Line::default());
        for (i, (label, detail)) in app.lock_options().iter().enumerate() {
            let number = format!(" {} ", i + 1);
            let label = fit(label, width.saturating_sub(number.width()));
            lines.push(if i == app.lock.pick {
                let gap = " ".repeat(width.saturating_sub(number.width() + label.width()));
                Line::styled(format!("{number}{label}{gap}"), t.on(t.on_select, t.select))
            } else {
                Line::from(vec![Span::styled(number, t.ink3), label.into()])
            });
            let detail = wrap(detail, width.saturating_sub(3));
            lines.extend(detail.into_iter().map(|line| Line::styled(format!("   {line}"), t.ink2)));
        }
    }
    lines.push(Line::default());
    if let Some((note, bad)) = lock_note(app) {
        let color = if bad { t.bad } else { t.ink2 };
        lines.extend(wrap(note, width).into_iter().map(|line| Line::styled(line, color)));
        lines.push(Line::default());
    }
    for (key, label) in app.lock_choices() {
        lines.push(keys(&[(key, &label)], t, width as u16));
    }
    let flow = app.flow();
    let enter = match (step, flow) {
        (Step::Discard, _) => "delete",
        (_, Flow::Open) => "unlock",
        _ => "continue",
    };
    let back = matches!(step, Step::Again | Step::Secret | Step::Discard)
        || (step != Step::Welcome && matches!(flow, Flow::New | Flow::Restore));
    let mut hints = Vec::with_capacity(4);
    if !app.lock_types() {
        hints.push(("↑/↓", "choose"));
    }
    hints.push(("enter", enter));
    if back {
        hints.push(("esc", "back"));
    }
    hints.push(("ctrl+c", "quit"));
    lines.push(keys(&hints, t, width as u16));
    boxed(lines, t, screen, frame);
}

fn dialog(shown: &Dialog, app: &App, t: &Theme, screen: Rect, frame: &mut Frame) {
    let width = usize::from(66.min(screen.width - 2)) - 4;
    let room = usize::from(screen.height).saturating_sub(10).max(1);
    let bar = |left: &str, right: &str, picked: bool| {
        let left = fit(left, width.saturating_sub(right.width() + 3));
        let gap = " ".repeat(width.saturating_sub(left.width() + right.width() + 2));
        if picked {
            Line::styled(format!(" {left}{gap}{right} "), t.on(t.on_select, t.select))
        } else {
            Line::from(vec![Span::raw(format!(" {left}{gap}")), Span::styled(right.to_owned(), t.ink3)])
        }
    };
    // Keeps the chosen line in view when the window is short.
    let window = |lines: Vec<Line<'static>>, pick: usize| {
        let first = (pick + 1).saturating_sub(room);
        lines.into_iter().skip(first).take(room).collect::<Vec<_>>()
    };
    let lines = match shown {
        Dialog::Settings { pick } => {
            let mut lines = vec![rule("Settings", t, width), Line::default()];
            let rows = toggles(app).into_iter().enumerate().map(|(i, toggle)| {
                let mark = if toggle.on { "● " } else { "○ " };
                let value = if toggle.on { "on" } else { "off" };
                let label = fit(toggle.label, width.saturating_sub(value.len() + 5));
                let gap = " ".repeat(width.saturating_sub(label.width() + value.len() + 4));
                if i == *pick {
                    Line::styled(format!(" {mark}{label}{gap}{value} "), t.on(t.on_select, t.select))
                } else {
                    let color = if toggle.on { t.green } else { t.ink };
                    Line::from(vec![
                        " ".into(),
                        Span::styled(mark, color),
                        format!("{label}{gap}").into(),
                        Span::styled(value, t.ink3),
                    ])
                }
            });
            lines.extend(window(rows.collect(), *pick));
            lines.push(Line::default());
            lines.extend(wrap(SETTINGS_NOTE, width).into_iter().map(|line| Line::styled(line, t.ink2)));
            lines.extend([
                Line::default(),
                keys(&[("↑/↓", "choose"), ("enter", "change"), ("esc", "close")], t, width as u16),
            ]);
            lines
        }
        Dialog::Commands { filter, pick } => {
            let sign = Span::styled("> ", Style::new().fg(t.green).bold());
            let found = commands(app, filter.text());
            let mut lines = vec![
                rule("Commands", t, width),
                Line::default(),
                typed(filter, "Type to filter", false, true, t, width as u16 - 2, sign),
                Line::default(),
            ];
            let rows = found.iter().enumerate().map(|(i, (_, label, key))| bar(label, key, i == *pick)).collect();
            lines.extend(window(rows, *pick));
            if found.is_empty() {
                lines.push(Line::styled(" No command matches.", t.ink2));
            }
            lines.extend([
                Line::default(),
                keys(&[("↑/↓", "choose"), ("enter", "confirm"), ("esc", "cancel")], t, width as u16),
            ]);
            lines
        }
        Dialog::History { pick } => {
            let past = history(app);
            let mut lines = vec![rule("Earlier passwords", t, width), Line::default()];
            let rows = past.iter().enumerate().map(|(i, past)| {
                let value = match &past.value {
                    Some(value) if app.shown => fit(value, width.saturating_sub(16)),
                    _ => past.what.clone(),
                };
                bar(&value, &past.when, i == *pick)
            });
            lines.extend(window(rows.collect(), *pick));
            if past.is_empty() {
                lines.push(Line::styled(" The password has not changed.", t.ink2));
            }
            let show = if app.shown { "hide" } else { "show" };
            lines.extend([
                Line::default(),
                keys(&[("↑/↓", "choose"), ("enter", "copy"), ("r", show), ("esc", "close")], t, width as u16),
            ]);
            lines
        }
        Dialog::Form(form) => {
            let mut lines = vec![rule(form.title, t, width)];
            lines.extend(wrap(form.note, width).into_iter().map(|line| Line::styled(line, t.ink2)));
            lines.push(Line::default());
            for (i, field) in form.fields.iter().enumerate() {
                let live = i == form.at;
                let color = if live { t.green } else { t.ink3 };
                let label = Span::styled(format!("{:<7}> ", field.label), color);
                lines.push(typed(&field.input, field.hint, field.hidden, live, t, width as u16 - 9, label));
            }
            lines.push(Line::default());
            if let Some(problem) = &form.problem {
                lines.extend(wrap(problem, width).into_iter().map(|line| Line::styled(line, t.bad)));
                lines.push(Line::default());
            }
            let enter = if form.at + 1 == form.fields.len() { "confirm" } else { "next" };
            lines.push(keys(&[("enter", enter), ("esc", "cancel")], t, width as u16));
            lines
        }
        Dialog::Pick(list) => {
            let mut lines = vec![rule(&list.title(app), t, width), Line::default()];
            let sign = Span::styled("> ", Style::new().fg(t.green).bold());
            lines.push(typed(&list.filter, "Type to filter", false, true, t, width as u16 - 2, sign));
            let rows = list.lines(app).into_iter().enumerate().map(|(i, row)| {
                let mark = row.on.map_or("", |on| if on { "● " } else { "○ " });
                bar(&format!("{mark}{}", row.label), &row.side, i == list.pick)
            });
            lines.extend(window(rows.collect(), list.pick));
            lines.extend([Line::default(), keys(&list.keys(app), t, width as u16)]);
            lines
        }
        Dialog::Sheet(sheet) => {
            let mut lines = vec![rule(&sheet.title(), t, width), Line::default()];
            let controls = sheet.controls(app);
            let at = controls.iter().position(|c| c.live).unwrap_or(0);
            let rows = controls.iter().map(|c| {
                let value = if c.secret && !c.revealed && c.filled { "••••••••" } else { &c.value };
                let mark = c.on.map_or("", |on| if on { "● " } else { "○ " });
                bar(&format!("{mark}{} {value}", c.label), c.error.as_deref().unwrap_or_default(), c.live)
            });
            lines.extend(window(rows.collect(), at));
            if let Some(problem) = &sheet.problem {
                lines.extend(wrap(problem, width).into_iter().map(|line| Line::styled(line, t.bad)));
            }
            lines.extend([Line::default(), keys(&sheet.keys(app), t, width as u16)]);
            lines
        }
        Dialog::Confirm(confirm) => {
            let mut lines = vec![rule(confirm.title, t, width), Line::default()];
            lines.extend(wrap(&confirm.question, width).into_iter().map(Line::from));
            lines.extend([Line::default(), keys(&[("enter", confirm.verb), ("esc", confirm.cancel)], t, width as u16)]);
            lines
        }
    };
    boxed(lines, t, screen, frame);
}

// ── Text ────────────────────────────────────────────────────────────────────────────────

/// A title and then hatching to the edge.
fn rule(title: &str, t: &Theme, width: usize) -> Line<'static> {
    let title = fit(title, width);
    let rest = width.saturating_sub(title.width() + 1);
    let mut spans = vec![Span::styled(title, t.violet).bold(), " ".into()];
    spans.extend((0..rest).map(|i| Span::styled(HATCH, t.rule(i, rest))));
    Line::from(spans)
}

/// A text field with a block cursor. Long text scrolls to keep the cursor in view.
fn typed(
    input: &Input,
    hint: &str,
    hidden: bool,
    live: bool,
    t: &Theme,
    width: u16,
    before: Span<'static>,
) -> Line<'static> {
    let mut spans = vec![before];
    let empty = input.text().is_empty();
    let text: Vec<char> = if empty {
        hint.chars().collect()
    } else if hidden {
        vec!['•'; input.text().chars().count()]
    } else {
        input.text().chars().collect()
    };
    let cursor = if empty { 0 } else { input.cursor() };
    let width = usize::from(width).max(1);
    // Everything after `first` up to the cursor has to fit.
    let mut first = cursor;
    let mut used = 1;
    while first > 0 {
        used += text[first - 1].width().unwrap_or(0);
        if used > width {
            break;
        }
        first -= 1;
    }
    let mut used = 0;
    for (i, c) in text.iter().copied().chain([' ']).enumerate().skip(first) {
        used += c.width().unwrap_or(0);
        if used > width || (i == text.len() && !(live && i == cursor)) {
            break;
        }
        let style = if live && i == cursor {
            t.on(t.on_bright, t.pink)
        } else if empty {
            Style::new().fg(t.ink3)
        } else {
            Style::new()
        };
        spans.push(Span::styled(c.to_string(), style));
    }
    Line::from(spans)
}

/// Cuts text to a width, with `…` if anything is lost.
fn fit(text: &str, width: usize) -> String {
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

/// Splits text that must not lose a character, such as a password, at a width.
fn pieces(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut used = 0;
    for c in text.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > width {
            lines.push(String::new());
            used = 0;
        }
        used += w;
        lines.last_mut().expect("at least one line").push(c);
    }
    lines
}

/// Breaks a sentence between words.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let last = lines.last_mut().expect("at least one line");
        if last.is_empty() {
            *last = fit(word, width);
        } else if last.width() + 1 + word.width() <= width {
            last.push(' ');
            last.push_str(word);
        } else {
            lines.push(fit(word, width));
        }
    }
    lines
}
