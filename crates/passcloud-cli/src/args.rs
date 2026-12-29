use std::{ffi::OsString, path::PathBuf, time::Duration};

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

    /// Override the full-screen app's light or dark setting for this run
    #[arg(long, value_enum)]
    pub theme: Option<Mode>,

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
    /// Copy a password or another field, and clear it after 30 seconds
    #[command(visible_alias = "copy")]
    Get {
        /// A site like github.com, or the name of a saved account
        site: String,
        /// Needed when a site has several accounts
        login: Option<String>,
        #[command(flatten)]
        to: Deliver,
        /// Another field of a saved record, by name: username, recovery-codes, variables.API_KEY
        #[arg(long)]
        field: Option<String>,
        #[command(flatten)]
        recipe: RecipeArgs,
    },
    /// List saved records
    List {
        #[arg(long)]
        json: bool,
        /// Only records of this template
        #[arg(long)]
        template: Option<String>,
        /// Only records in this folder or below it
        #[arg(long)]
        folder: Option<String>,
        #[arg(long)]
        tag: Option<String>,
        /// What is in the trash
        #[arg(long, conflicts_with_all = ["template", "folder", "tag"])]
        trashed: bool,
    },
    /// Show a record. Concealed values stay hidden
    Show {
        /// A title, another name, a site or an ID
        record: String,
        #[arg(long)]
        json: bool,
    },
    /// Make a record from a template
    Add {
        /// A template's ID, as `passcloud templates` lists them
        #[arg(long)]
        template: String,
        /// Without it, the template makes one
        #[arg(long)]
        title: Option<String>,
        #[command(flatten)]
        values: Values,
        /// Put it in this folder
        #[arg(long)]
        folder: Option<String>,
        /// Repeat for more
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
    },
    /// Change a record. With nothing to change, asks field by field
    Edit {
        record: String,
        #[arg(long)]
        title: Option<String>,
        #[command(flatten)]
        values: Values,
        /// Remove a field's value
        #[arg(long, value_name = "FIELD")]
        unset: Vec<String>,
        /// Move it to this folder
        #[arg(long, conflicts_with = "no_folder")]
        folder: Option<String>,
        /// Take it out of its folder
        #[arg(long)]
        no_folder: bool,
        /// Replaces the tags. Repeat for more
        #[arg(long = "tag", value_name = "TAG")]
        tags: Vec<String>,
        #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
        favorite: Option<Switch>,
        #[arg(long, value_name = "ON|OFF", hide_possible_values = true)]
        archived: Option<Switch>,
        /// Don't ask before replacing a made password
        #[arg(long)]
        yes: bool,
    },
    /// Put a record in the trash
    Trash { record: String },
    /// Take a record out of the trash
    Restore { record: String },
    /// Templates: list them, show one, or share your own
    #[command(visible_alias = "template")]
    Templates {
        #[command(subcommand)]
        action: Option<TemplateAction>,
    },
    /// Find records. `tag:`, `type:`, `folder:`, `is:` and other filters work as in the apps
    Search {
        query: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Copy the one-time code of a record
    Otp {
        record: String,
        /// When a record has several
        #[arg(long)]
        field: Option<String>,
        #[command(flatten)]
        to: Deliver,
    },
    /// Make a random password, passphrase, PIN, token, UUID or recovery codes. Needs no vault
    Generate(Generate),
    /// List, make, rename or delete folders
    Folder {
        #[command(subcommand)]
        action: Option<FolderAction>,
    },
    /// List tags, or add and remove them on a record
    Tag {
        #[command(subcommand)]
        action: Option<TagAction>,
    },
    /// Check the vault for weak, reused, old and expiring secrets
    Health {
        #[arg(long)]
        json: bool,
    },
    /// Open a record's website
    Open { record: String },
    /// List the records linked to and from one
    Related { record: String },
    /// Start ssh with a saved SSH connection or server
    Connect { record: String },
    /// Run a program with secrets in its environment
    Run {
        /// A record whose variables to pass on, such as an environment configuration. Repeat for more
        #[arg(long = "profile", short, value_name = "RECORD")]
        profiles: Vec<String>,
        /// One variable: NAME=passcloud://record/field
        #[arg(long = "env", short, value_name = "NAME=REFERENCE")]
        env: Vec<String>,
        /// The program and its arguments, after `--`
        #[arg(required = true, last = true)]
        command: Vec<OsString>,
    },
    /// Fill in the `passcloud://record/field` references of a template file
    Inject {
        /// The template, or `-` for standard input
        template: PathBuf,
        /// Write the result to a file only you can read
        #[arg(long, short, conflicts_with = "print", value_name = "FILE")]
        output: Option<PathBuf>,
        /// Write the result to standard output instead of copying it
        #[arg(long)]
        print: bool,
        /// Replace the output file if it exists
        #[arg(long)]
        yes: bool,
    },
    /// Serve the vault's SSH keys to ssh and git, until you stop it
    #[command(name = "ssh-agent")]
    SshAgent {
        /// Where to listen. Without it, a new private folder
        #[arg(long, value_name = "PATH")]
        socket: Option<PathBuf>,
        /// Ask before every signature, with $SSH_ASKPASS or at the terminal
        #[arg(long)]
        confirm: bool,
        /// Lock and stop after this long unused: 30s, 15m, 1h or never
        #[arg(long, default_value = "15m", value_name = "TIME", value_parser = idle)]
        idle: Idle,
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
    /// Delete a record for good
    #[command(visible_alias = "delete")]
    Remove {
        site: String,
        /// Needed when a site has several accounts
        login: Option<String>,
        /// Don't ask first
        #[arg(long)]
        yes: bool,
    },
    /// Merge a .passcloud backup, or bring in another program's export
    Import {
        /// The file, or `-` for standard input
        file: PathBuf,
        /// What kind of file it is, when that can't be told: passcloud, bitwarden, onepux, kdbx, chrome, pass, ...
        #[arg(long)]
        format: Option<String>,
        /// The template of the records of a generic CSV or JSON file
        #[arg(long)]
        template: Option<String>,
        /// Which column or key goes to which field: COLUMN=FIELD. Repeat for more
        #[arg(long = "map", value_name = "COLUMN=FIELD")]
        map: Vec<String>,
        /// A KeePass key file
        #[arg(long, value_name = "FILE")]
        keyfile: Option<PathBuf>,
        /// The entry's path in a password store, for its title
        #[arg(long)]
        name: Option<String>,
    },
    /// Write the whole vault to one encrypted file, or to another program's format
    Export {
        file: PathBuf,
        #[arg(long, value_enum, default_value_t)]
        format: ExportFormat,
        /// The record to write, for `--format env`
        #[arg(long)]
        record: Option<String>,
        /// Allow a file that holds secrets in plain text
        #[arg(long)]
        yes_plaintext: bool,
        /// Replace the file if it exists
        #[arg(long)]
        yes: bool,
    },
    /// Attach files to records, and get them back
    Attach {
        #[command(subcommand)]
        action: AttachAction,
    },
    /// Merge a sync service's conflict copies, and sync a git repository
    Sync {
        #[command(subcommand)]
        action: Option<SyncAction>,
    },
    /// Serve AI agents over the Model Context Protocol on standard input and output: only what `mcp grant`
    /// allows, and no stored secret
    Mcp {
        #[command(subcommand)]
        action: Option<McpAction>,
        /// Lock and stop after this long unused: 30s, 15m, 1h or never
        #[arg(long, default_value = "15m", value_name = "TIME", value_parser = idle)]
        idle: Idle,
    },
    /// The steps that enter a record somewhere: type a field, press a key, wait
    Sequence {
        #[command(subcommand)]
        action: SequenceAction,
    },
    /// Read an existing `pass` or `passage` store where it is. Weaker than a vault: its names are not encrypted
    Pass {
        #[command(subcommand)]
        action: PassAction,
    },
    /// Show the two words that identify your master password
    Fingerprint,
    #[command(name = passcloud_app::clipboard::HELPER, hide = true)]
    ClipboardHelper,
}

/// Where a secret goes: the clipboard, unless said otherwise.
#[derive(ClapArgs)]
pub struct Deliver {
    /// Write it to standard output instead of copying it
    #[arg(long)]
    pub print: bool,
    /// Copy it, which is what happens anyway
    #[arg(long, conflicts_with = "print")]
    pub copy: bool,
}

#[derive(ClapArgs)]
pub struct Values {
    /// FIELD=VALUE, or just FIELD to be asked, as secrets must be. Repeat for more
    #[arg(long = "set", value_name = "FIELD[=VALUE]")]
    pub set: Vec<String>,
    /// Read a field from a file, or from the rest of standard input with `-`
    #[arg(long = "set-file", value_name = "FIELD=PATH")]
    pub set_file: Vec<String>,
}

impl Values {
    pub fn is_empty(&self) -> bool {
        self.set.is_empty() && self.set_file.is_empty()
    }
}

#[derive(Subcommand)]
pub enum McpAction {
    /// Allow agents something
    Grant {
        #[command(subcommand)]
        what: McpGrant,
    },
    /// Take a grant back
    Revoke {
        #[command(subcommand)]
        what: McpRevoke,
    },
    /// List what agents may do
    Grants {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
pub enum McpGrant {
    /// See records' names, sites, tags and field names, never their values
    Metadata {
        #[arg(required_unless_present = "all")]
        records: Vec<String>,
        /// Every record, those made later too
        #[arg(long, conflicts_with = "records")]
        all: bool,
    },
    /// Get the current one-time code of a record
    Totp {
        record: String,
        /// When a record has several
        #[arg(long)]
        field: Option<String>,
    },
    /// Run one command, exactly as written here, with secrets in its environment
    Run {
        /// What an agent calls it: small letters, digits, - and _
        name: String,
        /// NAME=passcloud://record/field. Repeat for more
        #[arg(long = "env", short, required = true, value_name = "NAME=REFERENCE")]
        env: Vec<String>,
        /// Where it runs. Without it, the folder you are in now
        #[arg(long, value_name = "FOLDER")]
        cwd: Option<PathBuf>,
        /// Also give the agent what the command prints, with the secrets blanked
        #[arg(long)]
        output: bool,
        /// Stop it after this many seconds
        #[arg(long, default_value_t = 60, value_name = "SECONDS", value_parser = clap::value_parser!(u64).range(1..=600))]
        timeout: u64,
        /// The program and its arguments, after `--`
        #[arg(required = true, last = true)]
        command: Vec<String>,
    },
}

#[derive(Subcommand)]
pub enum McpRevoke {
    Metadata {
        #[arg(required_unless_present = "all")]
        records: Vec<String>,
        #[arg(long, conflicts_with = "records")]
        all: bool,
    },
    Totp {
        record: String,
    },
    Run {
        name: String,
    },
    /// Every grant
    All,
}

#[derive(Subcommand)]
pub enum SequenceAction {
    /// Show a record's steps
    Show {
        record: String,
        #[arg(long)]
        json: bool,
    },
    /// Replace a record's steps: type:FIELD, key:tab, key:enter, key:space, delay:MILLISECONDS
    Set {
        record: String,
        #[arg(required = true)]
        steps: Vec<String>,
    },
    Remove {
        record: String,
    },
}

#[derive(ClapArgs)]
pub struct PassStore {
    /// The store. Without it, $PASSWORD_STORE_DIR or ~/.password-store
    #[arg(long, value_name = "FOLDER")]
    pub store: Option<PathBuf>,
    /// The age identities of a passage store. Without it, $PASSAGE_IDENTITIES_FILE or ~/.passage/identities
    #[arg(long, value_name = "FILE")]
    pub identity: Option<PathBuf>,
}

#[derive(Subcommand)]
pub enum PassAction {
    /// List the entries
    List {
        #[command(flatten)]
        store: PassStore,
        #[arg(long)]
        json: bool,
    },
    /// Decrypt one entry with gpg or age, and copy its password or another field
    Get {
        name: String,
        /// Another field: username, url, notes, otp for the current code, or the entry's own key
        #[arg(long)]
        field: Option<String>,
        #[command(flatten)]
        to: Deliver,
        #[command(flatten)]
        store: PassStore,
    },
    /// Bring entries into the vault. The store is left as it is
    Import {
        /// Entries or folders of the store. Without any, everything
        names: Vec<String>,
        #[command(flatten)]
        store: PassStore,
    },
}

#[derive(Subcommand)]
pub enum TemplateAction {
    /// List every template
    List,
    /// Show a template's fields
    Show { template: String },
    /// Print a template's definition, which holds no records
    Export { template: String },
    /// Add or update one of your own from a definition file
    Add { file: PathBuf },
    /// Put one of your own in the trash. Its records stay
    Remove { template: String },
}

#[derive(Subcommand)]
pub enum AttachAction {
    /// Encrypt a file into the vault and put it on a record
    Add {
        record: String,
        file: PathBuf,
        /// Which field, when the record has several for files
        #[arg(long)]
        field: Option<String>,
        /// The name to keep it under, instead of the file's own
        #[arg(long)]
        name: Option<String>,
        /// Such as application/pdf, when the name does not tell
        #[arg(long = "type", value_name = "TYPE")]
        media_type: Option<String>,
    },
    /// List the files of a record, or every attached file
    List {
        record: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Write a record's file out, decrypted
    Get {
        record: String,
        /// The file's name or ID, when there are several
        file: Option<String>,
        /// The file or folder to write. Without it, the file's name here
        #[arg(long, short, conflicts_with = "print", value_name = "PATH")]
        output: Option<PathBuf>,
        /// Write the content to standard output
        #[arg(long)]
        print: bool,
        /// Replace the file if it exists
        #[arg(long)]
        yes: bool,
    },
    /// Take a file off a record. The record's history keeps it
    Remove {
        record: String,
        file: Option<String>,
        /// Don't ask first
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum SyncAction {
    /// Make the vault folder a git repository that syncs with a repository of yours
    Init {
        /// An address git understands: SSH, HTTPS without a password, or a folder
        url: String,
        #[arg(long, default_value = "main")]
        branch: String,
    },
    /// Make the vault folder from a repository that holds a vault
    Clone { url: String },
    /// Take in the repository's changes without sending
    Pull,
    /// Send this device's changes, if it has all of the repository's
    Push,
    /// Show the repository and what is not yet synced
    Status,
}

#[derive(Subcommand)]
pub enum FolderAction {
    /// List the folders
    List,
    New {
        name: String,
        /// The folder to make it in
        #[arg(long)]
        parent: Option<String>,
    },
    Rename {
        folder: String,
        name: String,
    },
    /// Delete a folder. What is in it moves up
    #[command(visible_alias = "delete")]
    Remove {
        folder: String,
        /// Don't ask first
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum TagAction {
    /// List the tags in use
    List,
    Add {
        record: String,
        #[arg(required = true)]
        tags: Vec<String>,
    },
    Remove {
        record: String,
        #[arg(required = true)]
        tags: Vec<String>,
    },
}

#[derive(Clone, Copy, Default, PartialEq, ValueEnum)]
pub enum RandomKind {
    #[default]
    Password,
    Passphrase,
    Pin,
    Token,
    Uuid,
    RecoveryCodes,
}

#[derive(Clone, Copy, Default, ValueEnum)]
pub enum TokenEncoding {
    #[default]
    Hex,
    Base32,
    Base64,
}

#[derive(ClapArgs)]
pub struct Generate {
    #[arg(long, value_enum, default_value_t)]
    pub kind: RandomKind,
    /// Characters of a password (20), digits of a PIN (6) or characters of a recovery code (10)
    #[arg(long)]
    pub length: Option<usize>,
    /// Words of a passphrase
    #[arg(long, default_value_t = 6)]
    pub words: usize,
    #[arg(long, default_value = "-")]
    pub separator: String,
    /// Capitalize the words of a passphrase
    #[arg(long)]
    pub capitalize: bool,
    #[arg(long)]
    pub no_lowercase: bool,
    #[arg(long)]
    pub no_uppercase: bool,
    #[arg(long)]
    pub no_digits: bool,
    #[arg(long)]
    pub no_symbols: bool,
    /// Characters never to use in a password
    #[arg(long, default_value = "")]
    pub exclude: String,
    /// Random bits of a token
    #[arg(long, default_value_t = 256)]
    pub bits: usize,
    #[arg(long, value_enum, default_value_t)]
    pub encoding: TokenEncoding,
    /// How many recovery codes
    #[arg(long, default_value_t = 10)]
    pub count: usize,
    #[command(flatten)]
    pub to: Deliver,
}

#[derive(Clone, Copy, Default, PartialEq, ValueEnum)]
pub enum ExportFormat {
    /// The encrypted .passcloud backup
    #[default]
    Backup,
    Json,
    Csv,
    /// KeePass KDBX 4, locked with a password you choose
    Kdbx,
    /// The variables of one record
    Env,
    SshConfig,
    OtpUris,
}

/// How long the agent waits unused before it locks. `None` is never.
#[derive(Clone, Copy)]
pub struct Idle(pub Option<Duration>);

fn idle(text: &str) -> Result<Idle, String> {
    if text == "never" {
        return Ok(Idle(None));
    }
    let bad = || "use 30s, 15m, 1h or never".to_owned();
    let (number, unit) = text.split_at_checked(text.len().saturating_sub(1)).ok_or_else(bad)?;
    let unit = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        _ => return Err(bad()),
    };
    let seconds = number.parse::<u64>().ok().filter(|n| *n > 0).and_then(|n| n.checked_mul(unit)).ok_or_else(bad)?;
    Ok(Idle(Some(Duration::from_secs(seconds))))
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
