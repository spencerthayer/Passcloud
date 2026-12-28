use passcloud_core::{PassType, SiteRecipe};
use serde::{Deserialize, Serialize};

/// One line of the recipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Setting {
    Login,
    Type,
    Length,
    Version,
    Letters,
    Digits,
    Symbols,
    Extended,
    NoRepeats,
    Apart,
    Yearly,
    Year,
}

impl Setting {
    /// The settings that affect this recipe, in order.
    pub fn of(recipe: &SiteRecipe) -> Vec<Self> {
        let config = &recipe.config;
        let mut all = vec![Self::Login, Self::Type];
        if !config.kind.lengths().is_empty() {
            all.push(Self::Length);
        }
        all.push(Self::Version);
        if config.kind == PassType::Password {
            all.extend([Self::Letters, Self::Digits, Self::Symbols, Self::Extended, Self::NoRepeats, Self::Apart]);
        }
        all.push(Self::Yearly);
        if config.yearly {
            all.push(Self::Year);
        }
        all
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Login => "login",
            Self::Type => "type",
            Self::Length => "length",
            Self::Version => "version",
            Self::Letters => "letters",
            Self::Digits => "digits",
            Self::Symbols => "symbols",
            Self::Extended => "extended",
            Self::NoRepeats => "no repeats",
            Self::Apart => "lookalikes",
            Self::Yearly => "yearly",
            Self::Year => "year",
        }
    }

    /// For settings that are on or off.
    pub fn switch(self, recipe: &SiteRecipe) -> Option<bool> {
        let config = &recipe.config;
        Some(match self {
            Self::Letters => config.alpha,
            Self::Digits => config.numeric,
            Self::Symbols => config.special,
            Self::Extended => config.extended,
            Self::NoRepeats => config.unique,
            Self::Apart => config.separate_lookalikes,
            Self::Yearly => config.yearly,
            _ => return None,
        })
    }

    pub fn show(self, recipe: &SiteRecipe, this_year: i32) -> String {
        let config = &recipe.config;
        match (self, self.switch(recipe)) {
            (Self::Apart, Some(on)) => if on { "kept apart" } else { "may touch" }.into(),
            (Self::Yearly, Some(on)) => if on { "changes every year" } else { "off" }.into(),
            (_, Some(on)) => if on { "on" } else { "off" }.into(),
            (Self::Login, _) if config.login.is_empty() => "none".into(),
            (Self::Login, _) => config.login.clone(),
            (Self::Type, _) => match config.kind {
                PassType::Password => "password",
                PassType::Pin => "PIN",
                PassType::Username => "username",
                PassType::Phrase => "phrase",
                PassType::Pronounceable => "pronounceable",
                PassType::Diceware => "diceware words",
            }
            .into(),
            (Self::Length, _) => config.length.to_string(),
            (Self::Version, _) => config.counter.to_string(),
            _ => match recipe.year {
                Some(year) => format!("{year}, fixed"),
                None => format!("{this_year}, current"),
            },
        }
    }

    /// Moves the setting one step forward or back. Lists wrap around; the version stops at 1.
    pub fn step(self, recipe: &mut SiteRecipe, forward: bool, this_year: i32) {
        fn turn<T: Copy + PartialEq>(all: &[T], now: T, forward: bool) -> T {
            let at = all.iter().position(|x| *x == now).unwrap_or(0);
            all[(at + if forward { 1 } else { all.len() - 1 }) % all.len()]
        }
        let config = &mut recipe.config;
        match self {
            Self::Login => {}
            Self::Type => {
                config.kind = turn(&PassType::ALL, config.kind, forward);
                if !config.kind.lengths().contains(&config.length) {
                    config.length = config.kind.default_length();
                }
            }
            Self::Length => config.length = turn(config.kind.lengths(), config.length, forward),
            Self::Version if forward => config.counter += 1,
            Self::Version => config.counter = (config.counter - 1).max(1),
            Self::Letters => config.alpha ^= true,
            Self::Digits => config.numeric ^= true,
            Self::Symbols => config.special ^= true,
            Self::Extended => config.extended ^= true,
            Self::NoRepeats => config.unique ^= true,
            Self::Apart => config.separate_lookalikes ^= true,
            Self::Yearly => {
                config.yearly ^= true;
                recipe.year = None;
            }
            Self::Year => {
                let year = recipe.year.unwrap_or(this_year) + if forward { 1 } else { -1 };
                recipe.year = (year != this_year).then_some(year);
            }
        }
    }
}
