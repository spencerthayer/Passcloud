//! The full-screen app. [`App`] holds the state and reacts to keys; [`draw`] only paints it.

mod draw;
#[cfg(test)]
mod tests;
mod theme;

use std::{
    io::{self, IsTerminal},
    time::Duration,
};

use passcloud_app::{App, Key, clipboard, now_ms, system_keeper, this_year};
use passcloud_core::VaultStore;
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{
            self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers,
        },
        execute,
    },
};

use crate::Outcome;
pub use theme::Mode;
use theme::Theme;

pub fn run(dir: VaultStore, mode: Mode) -> Outcome {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("The full-screen app needs a terminal. For the commands, see passcloud --help.".into());
    }
    // Also puts the terminal back if the app crashes.
    let mut terminal = ratatui::try_init()?;
    let _restore = Restore;
    execute!(io::stdout(), EnableBracketedPaste)?;
    let mut app = App::new(dir, Box::new(clipboard::copy_for), system_keeper());
    event_loop(&mut terminal, &mut app, &Theme::detect(mode))
}

struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), DisableBracketedPaste);
        ratatui::restore();
    }
}

fn event_loop(terminal: &mut DefaultTerminal, app: &mut App, theme: &Theme) -> Outcome {
    while !app.quit {
        terminal.draw(|frame| draw::draw(app, theme, frame))?;
        // "Deriving key…" is on screen now. Nothing else can happen until the key is ready.
        if app.is_deriving() {
            app.derive();
            continue;
        }
        let event = if event::poll(Duration::from_millis(500))? { Some(event::read()?) } else { None };
        app.tick(now_ms(), this_year());
        match event {
            Some(Event::Key(event)) if event.kind != KeyEventKind::Release => {
                if let Some(key) = key(event) {
                    app.key(key);
                }
            }
            Some(Event::Paste(text)) => app.paste(&text),
            _ => {}
        }
    }
    Ok(())
}

fn key(event: KeyEvent) -> Option<Key> {
    let has = |modifier| event.modifiers.contains(modifier);
    Some(match event.code {
        // Windows reports AltGr as ctrl+alt, and it types characters.
        KeyCode::Char(c) if has(KeyModifiers::CONTROL) && !has(KeyModifiers::ALT) => Key::Ctrl(c),
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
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
