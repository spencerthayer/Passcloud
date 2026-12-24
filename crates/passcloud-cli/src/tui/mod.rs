//! The full-screen app. [`app::App`] holds the state and reacts to keys; [`draw`] only paints it.

mod app;
mod dialogs;
mod draw;
mod input;
mod recipe;
#[cfg(test)]
mod tests;
mod theme;

use std::{
    io::{self, IsTerminal},
    time::Duration,
};

use passcloud_core::VaultDir;
use ratatui::{
    DefaultTerminal,
    crossterm::{
        event::{self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind},
        execute,
    },
};

use crate::{Outcome, clipboard, commands};
use app::App;
pub use theme::Mode;
use theme::Theme;

pub fn run(dir: VaultDir, mode: Mode) -> Outcome {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("The full-screen app needs a terminal. For the commands, see passcloud --help.".into());
    }
    // Also puts the terminal back if the app crashes.
    let mut terminal = ratatui::try_init()?;
    let _restore = Restore;
    execute!(io::stdout(), EnableBracketedPaste)?;
    let mut app = App::new(dir, Box::new(clipboard::copy));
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
        app.tick(commands::now_ms(), commands::this_year());
        match event {
            Some(Event::Key(key)) if key.kind != KeyEventKind::Release => app.key(key),
            Some(Event::Paste(text)) => app.paste(&text),
            _ => {}
        }
    }
    Ok(())
}
