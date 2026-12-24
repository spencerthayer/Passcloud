use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use zeroize::Zeroize;

/// One line of text being typed. Wiped when dropped, since it may be a password.
#[derive(Default)]
pub struct Input {
    text: String,
    /// In characters.
    cursor: usize,
}

impl Input {
    pub fn new(text: &str) -> Self {
        Self { text: text.to_owned(), cursor: text.chars().count() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn clear(&mut self) {
        self.text.zeroize();
        self.cursor = 0;
    }

    /// Pasted line breaks and control characters are dropped, so a paste can never press Enter.
    pub fn insert(&mut self, text: &str) {
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        // Growing in place would leave the old copy in memory.
        let at = self.byte(self.cursor);
        let grown = [&self.text[..at], &clean, &self.text[at..]].concat();
        self.text.zeroize();
        self.text = grown;
        self.cursor += clean.chars().count();
    }

    /// Whether the key was an editing key.
    pub fn key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let end = self.text.chars().count();
        match key.code {
            // Windows reports AltGr as ctrl+alt, and it types characters.
            KeyCode::Char(c) if !ctrl || key.modifiers.contains(KeyModifiers::ALT) => {
                self.insert(c.encode_utf8(&mut [0; 4]));
            }
            KeyCode::Char('u') if ctrl => {
                self.text.drain(..self.byte(self.cursor));
                self.cursor = 0;
            }
            KeyCode::Char('w') if ctrl => {
                let before: Vec<char> = self.text.chars().take(self.cursor).collect();
                let kept = before.iter().rposition(|c| !c.is_whitespace()).map_or(0, |last| {
                    before[..last].iter().rposition(|c| c.is_whitespace()).map_or(0, |space| space + 1)
                });
                self.text.drain(self.byte(kept)..self.byte(self.cursor));
                self.cursor = kept;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.text.remove(self.byte(self.cursor));
            }
            KeyCode::Delete if self.cursor < end => {
                self.text.remove(self.byte(self.cursor));
            }
            KeyCode::Backspace | KeyCode::Delete => {}
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(end),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = end,
            _ => return false,
        }
        true
    }

    fn byte(&self, index: usize) -> usize {
        self.text.char_indices().nth(index).map_or(self.text.len(), |(at, _)| at)
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        self.text.zeroize();
    }
}
