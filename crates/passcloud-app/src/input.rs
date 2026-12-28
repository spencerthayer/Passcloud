use zeroize::Zeroize;

use crate::key::Key;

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

    /// As [`Input::insert`], keeping line breaks, for a field of several lines.
    pub fn insert_lines(&mut self, text: &str) {
        for (at, line) in text.split('\n').enumerate() {
            if at > 0 {
                self.newline();
            }
            self.insert(line);
        }
    }

    pub fn newline(&mut self) {
        let at = self.byte(self.cursor);
        let grown = [&self.text[..at], "\n", &self.text[at..]].concat();
        self.text.zeroize();
        self.text = grown;
        self.cursor += 1;
    }

    /// Whether the key was an editing key.
    pub fn key(&mut self, key: Key) -> bool {
        let end = self.text.chars().count();
        match key {
            Key::Char(c) => self.insert(c.encode_utf8(&mut [0; 4])),
            Key::Ctrl('u') => {
                self.text.drain(..self.byte(self.cursor));
                self.cursor = 0;
            }
            Key::Ctrl('w') => {
                let before: Vec<char> = self.text.chars().take(self.cursor).collect();
                let kept = before.iter().rposition(|c| !c.is_whitespace()).map_or(0, |last| {
                    before[..last].iter().rposition(|c| c.is_whitespace()).map_or(0, |space| space + 1)
                });
                self.text.drain(self.byte(kept)..self.byte(self.cursor));
                self.cursor = kept;
            }
            Key::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.text.remove(self.byte(self.cursor));
            }
            Key::Delete if self.cursor < end => {
                self.text.remove(self.byte(self.cursor));
            }
            Key::Backspace | Key::Delete => {}
            Key::Left => self.cursor = self.cursor.saturating_sub(1),
            Key::Right => self.cursor = (self.cursor + 1).min(end),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = end,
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
