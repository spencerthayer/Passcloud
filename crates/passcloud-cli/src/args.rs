use std::path::PathBuf;

use clap::{Args as ClapArgs, Parser, Subcommand, ValueEnum};
use passcloud_core::{Memory, PassType, Settings, SiteRecipe};

use crate::tui::Mode;

/// Passwords made from one master password. Nothing to store, nothing to steal.
#[derive(Parser)]
#[command(version)]
pub struct Args {
    /// Leave it out to open the full-screen app
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Colors of the full-screen app
    #[arg(long, value_enum, default_value_t)]
    pub theme: Mode,

    /// The vault folder to use
    #[arg(long, global = true, value_name = "FOLDER")]
    pub vault_dir: Option<PathBuf>,

    /// Read the master password from the first line of standard input, for scripts
    #[arg(long, global = true)]
    pub master_stdin: bool,

    /// The recovery secret of a High Security vault. Without it, you are asked. `init --high-security`
    /// writes a new one here
    #[arg(long, global = true, value_name = "FILE")]
    pub recovery_secret_file: Option<PathBuf>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Make a vault: a new profile, or one restored from a file
    Init {
        /// Also require a random 256-bit recovery secret, which you have to keep safe
        #[arg(long, conflicts_with = "from")]
        high_security: bool,
        /// Never keep the recovery secret of a High Security vault on a device
        #[arg(long)]
        ask_for_secret: bool,
        /// Argon2id memory in MiB. Phones may not manage more than 64
        #[arg(long, value_name = "64|128|256", conflicts_with = "from", value_parser = memory)]
        memory: Option<Memory>,
        /// A profile file or a .passcloud backup from another device: the same passwords
        #[arg(long, value_name = "FILE")]
        from: Option<PathBuf>,
    },
    /// List the settings kept in the vault, or change one
    Settings {
        #[arg(requires = "value")]
        name: Option<SettingName>,
        value: Option<Switch>,
    },
    /// Print your derivation profile. It is not secret, and without it or a backup your passwords are lost
    Profile,
    /// Lock the vault with a new vault key salt, and optionally more memory. No password changes
    Rekey {
        #[arg(long, value_name = "64|128|256", value_parser = memory)]
        memory: Option<Memory>,
    },
    /// Copy a password, and clear it after 30 seconds
    Get {
        /// A site like github.com, or the name of a saved account
        site: String,
        /// Needed when a site has several accounts
        login: Option<String>,
        /// Write the password to standard output instead of copying it
        #[arg(long)]
        print: bool,
        #[command(flatten)]
        recipe: RecipeArgs,
    },
    /// List saved accounts
    List {
        #[arg(long)]
        json: bool,
    },
    /// Save how a site's password is made, or change it
    Save {
        site: String,
        /// Needed when a site has several accounts
        login: Option<String>,
        /// The name shown in lists
        #[arg(long)]
        title: Option<String>,
        /// Replaces the account's tags; the first one is its group. Repeat for more
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        #[command(flatten)]
        recipe: RecipeArgs,
        /// Don't ask before changing a password
        #[arg(long)]
        yes: bool,
    },
    /// Delete a saved account
    Remove {
        site: String,
        /// Needed when a site has several accounts
        login: Option<String>,
        /// Don't ask first
        #[arg(long)]
        yes: bool,
    },
    /// Merge a .passcloud backup made with this profile
    Import { file: PathBuf },
    /// Write the whole vault to one encrypted file
    Export {
        file: PathBuf,
        /// Replace the file if it exists
        #[arg(long)]
        yes: bool,
    },
    /// Show the two words that identify your master password
    Fingerprint,
    #[command(name = passcloud_app::clipboard::HELPER, hide = true)]
    ClipboardHelper,
}

fn memory(text: &str) -> Result<Memory, String> {
    text.parse().ok().and_then(Memory::from_mib).ok_or_else(|| "choose 64, 128 or 256".into())
}

#[derive(Clone, Copy, ValueEnum)]
enum TypeArg {
    Password,
    Pin,
    Username,
    Phrase,
    Pronounceable,
    Diceware,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
pub enum Switch {
    On,
    Off,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
pub enum SettingName {
    /// Spencer and spencer are one login
    LoginsIgnoreCase,
    /// www.github.com and github.com are one site
    IgnoreWww,
    /// Never keep the recovery secret on a device
    AskForSecret,
}

impl SettingName {
    pub fn of(self, settings: &mut Settings) -> &mut bool {
        match self {
            Self::LoginsIgnoreCase => &mut settings.login_ignores_case,
            Self::IgnoreWww => &mut settings.ignore_www,
            Self::AskForSecret => &mut settings.ask_for_secret,
        }
    }
}

/// How to make the password. Anything left out keeps the saved or default setting.
#[derive(ClapArgs)]
#[command(next_help_heading = "Recipe")]
pub struct RecipeArgs {
    #[arg(long = "type", value_name = "TYPE")]
    kind: Option<TypeArg>,
    /// Characters, digits or words, depending on the type
    #[arg(long)]
    length: Option<u32>,
    /// Go up by one to get a new password for the same site
    #[arg(long)]
    counter: Option<u64>,
    /// Make a new password every year
    #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
    yearly: Option<Switch>,
    /// Get the yearly password of another year
    #[arg(long, value_parser = clap::value_parser!(i32).range(1..=9999))]
    year: Option<i32>,
    /// Upper and lower case letters
    #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
    letters: Option<Switch>,
    /// Digits 0 to 9
    #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
    digits: Option<Switch>,
    /// Symbols like ! and %
    #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
    symbols: Option<Switch>,
    /// Characters like © and ¿
    #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
    extended: Option<Switch>,
    /// Let a character appear more than once
    #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
    repeats: Option<Switch>,
    /// Let look-alikes such as l and 1 sit side by side
    #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
    adjacent_lookalikes: Option<Switch>,
}

impl RecipeArgs {
    pub fn any(&self) -> bool {
        let switches = [
            self.yearly,
            self.letters,
            self.digits,
            self.symbols,
            self.extended,
            self.repeats,
            self.adjacent_lookalikes,
        ];
        self.kind.is_some()
            || self.length.is_some()
            || self.counter.is_some()
            || self.year.is_some()
            || switches.iter().any(Option::is_some)
    }

    pub fn apply(&self, recipe: &mut SiteRecipe) -> Result<(), String> {
        let config = &mut recipe.config;
        if let Some(kind) = self.kind {
            config.kind = match kind {
                TypeArg::Password => PassType::Password,
                TypeArg::Pin => PassType::Pin,
                TypeArg::Username => PassType::Username,
                TypeArg::Phrase => PassType::Phrase,
                TypeArg::Pronounceable => PassType::Pronounceable,
                TypeArg::Diceware => PassType::Diceware,
            };
            if !config.kind.lengths().contains(&config.length) {
                config.length = config.kind.default_length();
            }
        }
        if let Some(length) = self.length {
            let lengths = config.kind.lengths();
            if lengths.is_empty() {
                return Err("This type has no length setting.".into());
            }
            if !lengths.contains(&length) {
                let offered: Vec<_> = lengths.iter().map(u32::to_string).collect();
                return Err(format!("Lengths for this type: {}.", offered.join(", ")));
            }
            config.length = length;
        }
        if let Some(counter) = self.counter {
            config.counter = counter;
        }
        if self.year.is_some() {
            (config.yearly, recipe.year) = (true, self.year);
        }
        let set = |setting: &mut bool, switch: Option<Switch>, on: Switch| {
            if let Some(switch) = switch {
                *setting = switch == on;
            }
        };
        set(&mut config.yearly, self.yearly, Switch::On);
        set(&mut config.alpha, self.letters, Switch::On);
        set(&mut config.numeric, self.digits, Switch::On);
        set(&mut config.special, self.symbols, Switch::On);
        set(&mut config.extended, self.extended, Switch::On);
        set(&mut config.unique, self.repeats, Switch::Off);
        set(&mut config.separate_lookalikes, self.adjacent_lookalikes, Switch::Off);
        if !config.yearly {
            recipe.year = None;
        }
        Ok(())
    }
}
