use std::str::FromStr;

/// A key press, whichever toolkit it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Enter,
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

/// `enter`, `ctrl+p`, or the character itself.
impl FromStr for Key {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let one = |text: &str| {
            let mut chars = text.chars();
            chars.next().filter(|_| chars.next().is_none())
        };
        Ok(match name {
            "enter" => Self::Enter,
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
            _ => match (one(name), name.strip_prefix("ctrl+").and_then(one)) {
                (Some(c), _) => Self::Char(c),
                (_, Some(c)) => Self::Ctrl(c),
                _ => return Err(format!("no key is called {name}")),
            },
        })
    }
}
