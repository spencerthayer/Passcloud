use std::{fmt, str::FromStr};

/// A key press, whichever toolkit it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Alt(char),
    Enter,
    ShiftEnter,
    Esc,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Backspace,
    Delete,
}

/// The name [`Key::from_str`] reads.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Char(c) => return write!(f, "{c}"),
            Self::Ctrl(c) => return write!(f, "ctrl+{c}"),
            Self::Alt(c) => return write!(f, "alt+{c}"),
            Self::Enter => "enter",
            Self::ShiftEnter => "shift+enter",
            Self::Esc => "esc",
            Self::Tab => "tab",
            Self::BackTab => "backtab",
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::Home => "home",
            Self::End => "end",
            Self::Backspace => "backspace",
            Self::Delete => "delete",
        };
        f.write_str(name)
    }
}

/// `enter`, `shift+enter`, `ctrl+p`, `alt+p`, or the character itself.
impl FromStr for Key {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let one = |text: &str| {
            let mut chars = text.chars();
            chars.next().filter(|_| chars.next().is_none())
        };
        Ok(match name {
            "enter" => Self::Enter,
            "shift+enter" => Self::ShiftEnter,
            "esc" => Self::Esc,
            "tab" => Self::Tab,
            "backtab" => Self::BackTab,
            "up" => Self::Up,
            "down" => Self::Down,
            "left" => Self::Left,
            "right" => Self::Right,
            "home" => Self::Home,
            "end" => Self::End,
            "backspace" => Self::Backspace,
            "delete" => Self::Delete,
            _ => {
                let held = |prefix: &str| name.strip_prefix(prefix).and_then(one);
                match (one(name), held("ctrl+"), held("alt+")) {
                    (Some(c), ..) => Self::Char(c),
                    (_, Some(c), _) => Self::Ctrl(c),
                    (.., Some(c)) => Self::Alt(c),
                    _ => return Err(format!("no key is called {name}")),
                }
            }
        })
    }
}
