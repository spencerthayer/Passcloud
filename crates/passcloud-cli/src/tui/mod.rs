//! The full-screen app. [`App`] holds the state and reacts to keys; [`draw`] only paints it.

mod dialogs;
mod draw;
mod item;
mod layouts;
#[cfg(test)]
mod tests;
mod text;
mod theme;

use std::{
    io::{self, IsTerminal},
    process::{Command, Stdio},
    time::Duration,
};

use passcloud_app::{App, Folders, Key, clipboard, now_ms, system_keeper, this_year};
use passcloud_core::VaultStore;
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{
            self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
            KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
        },
        execute,
    },
};
use zeroize::Zeroize;

use crate::Outcome;
pub use theme::Mode;
use theme::Theme;

pub fn run(dir: VaultStore, mode: Option<Mode>) -> Outcome {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("The full-screen app needs a terminal. For the commands, see passcloud --help.".into());
    }
    let home = dir.location().into();
    let mut app = App::new(dir, Box::new(clipboard::copy_for), system_keeper());
    app.set_device(Box::new(Folders::new(home)));
    app.directory = std::env::current_dir().ok().and_then(|dir| dir.into_os_string().into_string().ok());
    // Also puts the terminal back if the app crashes.
    let mut terminal = ratatui::try_init()?;
    let _restore = Restore;
    execute!(io::stdout(), EnableBracketedPaste)?;
    // So that shift+enter is not just enter, where the terminal can tell. Others ignore it.
    let _ = execute!(io::stdout(), PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES));
    event_loop(&mut terminal, &mut app, mode)
}

struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), PopKeyboardEnhancementFlags);
        let _ = execute!(io::stdout(), DisableBracketedPaste);
        ratatui::restore();
    }
}

fn event_loop(terminal: &mut DefaultTerminal, app: &mut App, override_mode: Option<Mode>) -> Outcome {
    app.tick(now_ms(), this_year());
    let depth = Theme::detect_depth();
    let mut appearance = app.preview_appearance();
    let mut theme = Theme::paint(
        override_mode.unwrap_or(appearance.mode.into()),
        depth,
        appearance.theme.clone(),
        appearance.palette.as_ref(),
    );
    let mut stale = true;
    while !app.quit {
        if stale {
            let next = app.preview_appearance();
            if next != appearance {
                appearance = next;
                theme = Theme::paint(
                    override_mode.unwrap_or(appearance.mode.into()),
                    depth,
                    appearance.theme.clone(),
                    appearance.palette.as_ref(),
                );
            }
            terminal.draw(|frame| draw::draw(app, &theme, frame))?;
        }
        // "Deriving key…" is on screen now. Nothing else can happen until the key is ready.
        if app.is_deriving() {
            app.derive();
            stale = true;
            continue;
        }
        let event = if event::poll(Duration::from_millis(500))? { Some(event::read()?) } else { None };
        stale = app.tick(now_ms(), this_year()) || event.is_some();
        match event {
            Some(Event::Key(event)) if event.kind != KeyEventKind::Release => {
                if let Some(key) = key(event) {
                    app.key(key);
                }
            }
            Some(Event::Paste(text)) => paste(app, text),
            _ => {}
        }
        host(app, open);
    }
    Ok(())
}

/// Terminals send the line breaks of a paste as returns.
fn paste(app: &mut App, mut text: String) {
    if text.contains('\r') {
        let lines = text.replace("\r\n", "\n").replace('\r', "\n");
        text.zeroize();
        text = lines;
    }
    app.paste(&text);
    // It may be a password.
    text.zeroize();
}

/// Does what the app asks of its host: a terminal can open an address, with the system's help.
fn host(app: &mut App, open: impl FnOnce(&str) -> io::Result<()>) {
    if let Some(address) = app.wants_open.take() {
        match open(&address) {
            // Where no browser can come up, as over SSH, it can still be copied from here.
            Ok(()) => app.say(format!("Opening {address}")),
            Err(e) => app.complain(format!("Could not open {address}: {e}")),
        }
    }
}

/// The app gives only web, mail and telephone addresses.
fn open(address: &str) -> io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut command = Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        Command::new("xdg-open")
    };
    let mut child = command.arg(address).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn key(event: KeyEvent) -> Option<Key> {
    let has = |modifier| event.modifiers.contains(modifier);
    let (ctrl, alt) = (has(KeyModifiers::CONTROL), has(KeyModifiers::ALT));
    Some(match event.code {
        KeyCode::Char(c) if ctrl && !alt => Key::Ctrl(c.to_ascii_lowercase()),
        // Windows reports AltGr as ctrl+alt, and it types characters.
        KeyCode::Char(c) if alt && !ctrl => Key::Alt(c.to_ascii_lowercase()),
        KeyCode::Char(c) => Key::Char(c),
        // Terminals that can't tell shift+enter from enter often do tell alt+enter.
        KeyCode::Enter if has(KeyModifiers::SHIFT) || alt => Key::ShiftEnter,
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Tab if has(KeyModifiers::SHIFT) => Key::BackTab,
        KeyCode::Tab => Key::Tab,
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        _ => return None,
    })
}
