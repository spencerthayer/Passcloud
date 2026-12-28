use std::sync::{Arc, Mutex};

use passcloud_app::{App, Focus, MemoryKeeper, Setting, Step};
use passcloud_core::{
    Item, Keys, Memory, ProfileFile, Secret, SecurityMode, Session, Settings, SiteConfig, VaultStore,
};
use ratatui::{Terminal, backend::TestBackend};
use tempfile::TempDir;

use super::{
    draw::draw,
    theme::{Depth, Mode, Theme},
};

const NOW: u64 = 1_766_500_000_000;
/// The password of spencer at github.com under [`setup`] and [`MASTER`].
const VECTOR: &str = "?S'0[h{x3JHg^|D%";
const MASTER: &str = "correct horse battery staple";

struct Ui {
    app: App,
    copied: Arc<Mutex<Vec<String>>>,
    tmp: TempDir,
}

/// A fixed profile, so that the passwords are the same every run.
fn setup() -> ProfileFile {
    ProfileFile::parse(include_str!("../../tests/profile.json")).unwrap()
}

fn key() -> Keys {
    Keys::derive(MASTER, None, &setup()).unwrap()
}

impl Ui {
    fn locked() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let copied = Arc::new(Mutex::new(Vec::new()));
        let log = copied.clone();
        let copy = move |text: &str, _| {
            log.lock().unwrap().push(text.to_owned());
            Ok(())
        };
        let mut app = App::new(
            VaultStore::folder(tmp.path().join("personal")),
            Box::new(copy),
            Box::new(MemoryKeeper::default()),
        );
        app.tick(NOW, 2026);
        Self { app, copied, tmp }
    }

    /// Unlocked, with three accounts and one kept secret.
    fn new() -> Self {
        let ui = Self::locked();
        let mut session = ui.create();
        for (site, login, title, tag) in [
            ("github.com", "spencer", "GitHub", "Work"),
            ("stripe.com", "billing@example.com", "Stripe", "Work"),
            ("netflix.com", "family@example.com", "Netflix", "Home"),
        ] {
            let mut item = Item::derived(session.recipe(SiteConfig::new(site, login)));
            item.title = title.into();
            item.tags = vec![tag.into()];
            ui.app.dir.save(&mut session, item, NOW).unwrap();
        }
        let mut wifi = Item::kept("Home Wi-Fi", "", Secret::new("hunter2-hunter2"));
        wifi.tags = vec!["Home".into()];
        ui.app.dir.save(&mut session, wifi, NOW).unwrap();
        let mut ui = ui;
        ui.app.unlock(key());
        // Past the greeting.
        ui.app.tick(NOW + 10_000, 2026);
        ui
    }

    /// A vault whose profile is saved already, so that nothing reminds about it.
    fn create(&self) -> Session {
        let mut session = Session::create_with(key(), &setup()).unwrap();
        session.set_settings(Settings { profile_saved: true, ..Settings::default() }, NOW).unwrap();
        self.app.dir.create(&mut session).unwrap();
        session
    }

    /// Presses keys: `<enter>`, `<ctrl+p>`, and anything else as typed.
    fn press(&mut self, keys: &str) -> &mut Self {
        let mut rest = keys;
        while !rest.is_empty() {
            let name;
            (name, rest) = match rest.strip_prefix('<').and_then(|r| r.split_once('>')) {
                Some(named) => named,
                None => rest.split_at(rest.chars().next().unwrap().len_utf8()),
            };
            self.app.key(name.parse().unwrap());
            if self.app.is_deriving() {
                self.app.derive();
                self.app.tick(self.app.now_ms(), 2026);
            }
        }
        self
    }

    fn command(&mut self, name: &str) -> &mut Self {
        self.press("<ctrl+p>").press(name).press("<enter>")
    }

    fn screen(&self, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let theme = Theme::new(Mode::Dark, Depth::Full);
        terminal.draw(|frame| draw(&self.app, &theme, frame)).unwrap();
        terminal.backend().to_string()
    }

    fn sees(&self, text: &str) -> bool {
        self.screen(120, 40).contains(text)
    }

    fn copied(&self) -> String {
        self.copied.lock().unwrap().last().cloned().unwrap_or_default()
    }

    fn status(&self) -> &str {
        self.app.status().map_or("", |status| &status.text)
    }

    /// What is saved on disk, by opening it again.
    fn on_disk(&self) -> Session {
        self.app.dir.open(key()).unwrap()
    }
}

// ── Unlocking ───────────────────────────────────────────────────────────────────────────

#[test]
fn onboarding_asks_how_then_twice_and_then_for_the_profile_to_be_saved() {
    let mut ui = Ui::locked();
    insta::assert_snapshot!("lock_welcome", ui.screen(100, 30));
    ui.press("<enter>");
    insta::assert_snapshot!("lock_security", ui.screen(100, 30));
    ui.press("<enter>");
    insta::assert_snapshot!("lock_new", ui.screen(100, 30));
    ui.press("too short<enter>");
    assert!(ui.sees("Use at least 12 characters"));
    ui.press(&format!("{MASTER}<enter>"));
    assert!(ui.app.session.is_none() && ui.sees("Type it again"));
    ui.press("something else<enter>");
    assert!(ui.sees("don't match") && !ui.app.dir.exists());
    ui.press(&format!("{MASTER}<enter>{MASTER}<enter>"));
    assert!(ui.status().starts_with("Created. Your fingerprint is "), "{}", ui.status());
    // The profile is new each time, and so are the words made from it, which are as wide as they happen to be.
    let words = ui.app.session.as_ref().unwrap().fingerprint();
    let screen = ui.screen(100, 30).replace(ui.status(), "Created.");
    let steady: Vec<&str> =
        screen.lines().filter(|line| !line.contains(&words)).map(|line| line.trim_end_matches([' ', '"'])).collect();
    insta::assert_snapshot!("save_profile", steady.join("\n"));
    let header = ui.app.dir.header().unwrap().unwrap();
    assert_eq!((header.profile.security_mode, header.profile.memory()), (SecurityMode::Standard, Memory::Mib64));
    ui.press("<esc>");
    assert!(ui.sees("Nothing saved yet") && ui.app.dir.exists());
    // The same password opens what was just made, and the profile is still not saved.
    ui.press(&format!("<ctrl+l>{MASTER}<enter>"));
    assert!(ui.app.session.is_some() && ui.sees("Save your recovery profile"));
    let file = ui.tmp.path().join("profile.json");
    ui.press("<enter><ctrl+u>");
    ui.app.paste(file.to_str().unwrap());
    ui.press("<enter>");
    assert!(file.exists());
    ui.press(&format!("<ctrl+l>{MASTER}<enter>"));
    assert!(ui.app.dialog.is_none());
}

#[test]
fn a_high_security_vault_wants_its_secret_written_down_first() {
    let mut ui = Ui::locked();
    ui.press("<enter><down><enter><ctrl+y>");
    assert!(ui.sees("recovery secret: kept on this device") && ui.sees("memory: 128 MiB"));
    ui.press(&format!("<ctrl+y><ctrl+y>{MASTER}<enter>{MASTER}<enter>"));
    let secret = ui.app.new_secret().unwrap().to_string();
    // All of it is on screen, on a narrow window too.
    for width in [40, 80] {
        let screen: String = ui.screen(width, 30).chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        assert!(screen.contains(&secret), "{screen}");
    }
    ui.press("PC1-WRONG<enter>");
    assert!(ui.sees("That is not the secret above") && !ui.app.dir.exists());
    ui.app.paste(&secret.to_lowercase());
    ui.press("<enter>");
    assert!(ui.app.session.is_some(), "{:?}", ui.app.lock.problem);
    assert!(ui.app.new_secret().is_none());

    // Kept on the device, so it is typed only when asked for.
    ui.press(&format!("<esc><ctrl+l>{MASTER}<enter>"));
    assert!(ui.app.session.is_some());
    ui.press("<esc><ctrl+l><ctrl+t>");
    ui.press(&format!("{MASTER}<enter>"));
    assert!(ui.app.lock_step() == Step::Secret && ui.sees("Recovery secret"));
    ui.app.paste(&passcloud_core::RecoverySecret::generate().reveal());
    ui.press("<enter>");
    assert!(ui.app.session.is_none() && ui.sees("Could not open the vault"));
    ui.press(&format!("{MASTER}<enter>"));
    ui.app.paste(&secret);
    assert!(!ui.sees(&secret));
    ui.press("<enter>");
    assert!(ui.app.session.is_some());
}

#[test]
fn a_new_computer_restores_from_a_profile_or_a_backup() {
    let mut old = Ui::new();
    let backup = old.tmp.path().join("all.passcloud");
    std::fs::write(&backup, old.app.session.as_ref().unwrap().export()).unwrap();
    old.press("git<enter>");

    let restore = |file: &std::path::Path, typed: &str| {
        let mut ui = Ui::locked();
        ui.press("2");
        ui.app.paste(file.to_str().unwrap());
        ui.press("<enter>").press(typed);
        ui
    };
    // A backup can tell a wrong password.
    let ui = restore(&backup, "wrong<enter>");
    assert!(ui.app.session.is_none() && !ui.app.dir.exists() && ui.sees("Wrong master password"));
    let mut ui = restore(&backup, &format!("{MASTER}<enter>"));
    assert!(ui.status().starts_with("Restored."), "{}", ui.status());
    ui.press("git<enter>");
    assert_eq!(ui.copied(), VECTOR);

    // A profile file cannot, so the password is typed twice.
    let profile = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/profile.json");
    let mut ui = restore(std::path::Path::new(profile), &format!("{MASTER}<enter>"));
    assert!(ui.sees("Type it again"));
    ui.press(&format!("{MASTER}<enter>"));
    ui.press("github.com<ctrl+s>");
    assert!(ui.app.session.is_some() && ui.app.password().unwrap().is_ok());

    let ui = restore(std::path::Path::new("/no/such/file"), "");
    assert!(ui.sees("Could not read "));
}

#[test]
fn settings_are_switched_and_saved_in_the_vault() {
    let mut ui = Ui::new();
    ui.command("settings");
    insta::assert_snapshot!("settings", ui.screen(100, 30));
    ui.press("<down> <esc>");
    assert!(!ui.on_disk().settings().ignore_www && ui.on_disk().settings().login_ignores_case);
    // Now www. names a site of its own.
    ui.press("www.example.org<ctrl+s>");
    assert_eq!(ui.on_disk().find("www.example.org", None)[0].site.as_deref(), Some("www.example.org"));
}

#[test]
fn a_wrong_master_password_stays_locked() {
    let mut ui = Ui::new();
    ui.press("<ctrl+l>");
    assert!(ui.app.session.is_none());
    ui.press("wrong<enter>");
    assert!(ui.app.session.is_none());
    insta::assert_snapshot!("lock_wrong", ui.screen(80, 24));
    ui.press("correct horse battery staple<enter>");
    assert!(ui.app.session.is_some());
}

#[test]
fn locks_itself_after_five_idle_minutes() {
    let mut ui = Ui::new();
    ui.press("gith<ctrl+o>").press("<tab><tab>v");
    assert_eq!(ui.app.unsaved(), 1);
    let now = ui.app.now_ms();
    ui.app.tick(now + 299_000, 2026);
    assert!(ui.app.session.is_some());
    ui.app.tick(now + 300_000, 2026);
    assert!(ui.app.session.is_none() && ui.app.unsaved() == 0 && ui.app.prompt.text().is_empty());
    let screen = ui.screen(120, 40);
    assert!(!screen.contains("GitHub") && screen.contains("Locked after 5 minutes"));
}

/// Left half done and walked away from: the choices stay, and the window is told to repaint.
#[test]
fn an_idle_lock_screen_keeps_the_choices() {
    let mut ui = Ui::locked();
    assert!(!ui.app.tick(NOW + 300_000, 2026), "nothing was typed");
    ui.press(&format!("<enter><down><enter><ctrl+y>{MASTER}<enter>"));
    assert!(ui.app.lock_step() == Step::Again);
    let now = ui.app.now_ms();
    assert!(ui.app.tick(now + 300_000, 2026));
    assert!(ui.app.lock_step() == Step::Master && ui.sees("Started again"));
    assert!(ui.app.lock.high && ui.sees("memory: 128 MiB"));
    // A new secret does not stay on screen either.
    ui.press(&format!("{MASTER}<enter>{MASTER}<enter>"));
    assert!(ui.app.new_secret().is_some());
    let now = ui.app.now_ms();
    ui.app.tick(now + 600_000, 2026);
    assert!(ui.app.new_secret().is_none() && !ui.app.dir.exists());
}

/// A kept secret that cannot be saved stays in its form.
#[cfg(unix)]
#[test]
fn a_form_stays_open_when_saving_fails() {
    use std::os::unix::fs::PermissionsExt;
    let mut ui = Ui::new();
    let items = ui.tmp.path().join("personal/items");
    std::fs::set_permissions(&items, std::fs::Permissions::from_mode(0o500)).unwrap();
    ui.command("keep");
    ui.press("Alarm<enter><enter>1234<enter>");
    assert!(ui.app.dialog.is_some() && ui.sees("Could not write"));
    std::fs::set_permissions(&items, std::fs::Permissions::from_mode(0o700)).unwrap();
    ui.press("<enter>");
    assert_eq!(ui.status(), "Saved Alarm.");
}

// ── Finding and copying ─────────────────────────────────────────────────────────────────

#[test]
fn screens_at_every_size() {
    let mut ui = Ui::new();
    for (width, height) in [(120, 40), (90, 30), (60, 24), (40, 12), (30, 10)] {
        insta::assert_snapshot!(format!("home_{width}x{height}"), ui.screen(width, height));
    }
    ui.press("git<tab><tab>");
    insta::assert_snapshot!("item_60x24", ui.screen(60, 24));
    // Every size there is, just to know that none of them crashes.
    for width in 1..130 {
        for height in [1, 5, 12, 19, 20, 30, 50] {
            ui.screen(width, height);
        }
    }
}

#[test]
fn enter_copies_the_best_match() {
    let mut ui = Ui::new();
    ui.press("git<enter>");
    assert_eq!(ui.copied(), VECTOR);
    assert_eq!(ui.status(), "Copied the password for GitHub. It clears in 30 seconds.");
    // A pasted address finds its account.
    ui.press("<esc>");
    ui.app.paste("https://www.github.com/login\n");
    ui.press("<enter>");
    assert_eq!((ui.copied().as_str(), ui.copied.lock().unwrap().len()), (VECTOR, 2));
    ui.press("<esc>wi-fi<enter>");
    assert_eq!(ui.copied(), "hunter2-hunter2");
}

#[test]
fn a_new_site_beats_a_mere_partial_match() {
    let mut ui = Ui::new();
    // "hub.com" is inside "github.com", and must not copy that password.
    ui.press("hub.com");
    assert!(ui.sees("Made just now, not saved.") && ui.sees("GitHub"));
    ui.press("<enter>");
    assert_ne!(ui.copied(), VECTOR);
    assert_eq!(ui.status(), "Copied the password for hub.com. It clears in 30 seconds.");
    // Still on the way to typing github.com.
    ui.press("<esc>github.co<enter>");
    assert_eq!(ui.copied(), VECTOR);
    // Names without a dot work too, as they did in v3.
    ui.press("<esc>my bank<ctrl+s>");
    assert_eq!(ui.on_disk().find("My Bank", None).len(), 1);
}

#[test]
fn filters_narrow_the_list() {
    let mut ui = Ui::new();
    let titles = |ui: &Ui| ui.app.rows().into_iter().map(|row| row.title).collect::<Vec<_>>();
    assert_eq!(titles(&ui), ["Home Wi-Fi", "Netflix", "GitHub", "Stripe"]);
    ui.press("#work");
    assert_eq!(titles(&ui), ["GitHub", "Stripe"]);
    ui.press(" bill");
    assert_eq!(titles(&ui), ["Stripe"]);
    ui.press("<esc>is:kept");
    assert_eq!(titles(&ui), ["Home Wi-Fi"]);
    ui.press("<esc>netf").command("favorite").press("<esc>is:favorite");
    assert_eq!(titles(&ui), ["Netflix"]);
}

#[test]
fn a_shown_password_is_complete_and_hides_again() {
    let mut ui = Ui::new();
    ui.press("git");
    assert!(!ui.sees(VECTOR));
    ui.press("<ctrl+o>");
    insta::assert_snapshot!("shown", ui.screen(120, 40));
    ui.press("<esc><down>");
    assert!(!ui.app.shown);

    // 64 characters in a narrow pane take more than one line, and none is lost.
    ui.press("<esc>long.example.com<tab><tab><down>");
    ui.press("<right><right><right><ctrl+o>");
    let secret = ui.app.password().unwrap().unwrap();
    assert_eq!(secret.chars().count(), 64);
    let screen = ui.screen(60, 24);
    let block: String = screen.lines().map(|l| l.trim_matches('"')).skip(9).take(2).map(str::trim).collect();
    assert_eq!(block, *secret);
}

// ── Changing recipes ────────────────────────────────────────────────────────────────────

#[test]
fn a_change_is_a_diff_until_it_is_saved() {
    let mut ui = Ui::new();
    ui.press("git<tab><tab>v");
    insta::assert_snapshot!("diff_hidden", ui.screen(120, 40));
    ui.press("r");
    insta::assert_snapshot!("diff_shown", ui.screen(120, 40));
    let new = ui.app.password().unwrap().unwrap().to_string();
    ui.press("o");
    assert_eq!(ui.copied(), VECTOR);
    ui.press("c");
    assert_eq!(ui.copied(), new);
    assert_eq!(ui.on_disk().find("github.com", None)[0].recipe().unwrap().config.counter, 1);

    ui.press("u");
    assert_eq!((*ui.app.password().unwrap().unwrap()).as_str(), VECTOR);
    ui.press("v<ctrl+s>");
    assert_eq!(ui.status(), "Saved the recipe for GitHub.");
    assert_eq!(ui.on_disk().find("github.com", None)[0].recipe().unwrap().config.counter, 2);

    // The site still wants the old password to change it.
    ui.command("earlier");
    insta::assert_snapshot!("history", ui.screen(100, 30));
    ui.press("<enter>");
    assert_eq!(ui.copied(), VECTOR);
}

#[test]
fn going_back_to_the_saved_settings_leaves_no_change() {
    let mut ui = Ui::new();
    ui.press("git<tab><tab><down><right>");
    assert_eq!(ui.app.unsaved(), 1);
    ui.press("<left>");
    assert_eq!(ui.app.unsaved(), 0);
    // Version 1 is the lowest.
    ui.press("<down><left>");
    assert_eq!(ui.app.unsaved(), 0);
}

#[test]
fn every_setting_can_be_changed() {
    let mut ui = Ui::new();
    ui.press("git<tab><tab>");
    let labels = |ui: &Ui| {
        let all = Setting::of(ui.app.recipe().unwrap());
        all.into_iter().map(|s| s.label()).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(labels(&ui), "login type length version letters digits symbols extended no repeats lookalikes yearly");
    // From the type, up twice is the last line.
    ui.press("<up><up><right><down>");
    assert!(labels(&ui).ends_with("yearly year") && ui.sees("2026, current"));
    ui.press("<left>");
    assert!(ui.sees("2025, fixed"));
    ui.press("<right>u<right>");
    assert_eq!(labels(&ui), "login type length version yearly");
    assert!(ui.sees("PIN"));

    // Letters typed in the login are text, not shortcuts.
    ui.press("u<up>cv");
    assert_eq!(ui.app.recipe().unwrap().config.login, "spencercv");
    ui.press("<backspace><backspace>");
    assert_eq!(ui.app.unsaved(), 0);
}

#[test]
fn settings_that_make_nothing_cannot_be_saved() {
    let mut ui = Ui::new();
    ui.press("git<tab><tab><down><down><down> <down> <down> ");
    assert!(ui.sees("Enable at least one character set.") && ui.sees("can't make a password"));
    ui.press("<ctrl+s>");
    assert_eq!(ui.status(), "Enable at least one character set.");
    assert!(ui.on_disk().find("github.com", None)[0].recipe().unwrap().config.alpha);
}

#[test]
fn leaving_with_unsaved_changes_asks_once() {
    let mut ui = Ui::new();
    ui.press("git<tab><tab>v<ctrl+l>");
    assert!(ui.app.session.is_some() && ui.sees("One recipe change is not saved."));
    ui.press("<esc>");
    assert_eq!(ui.app.unsaved(), 1);
    ui.press("<ctrl+c>");
    assert!(!ui.app.quit);
    ui.press("<enter>");
    assert!(ui.app.quit && ui.app.session.is_none());
}

// ── Dialogs ─────────────────────────────────────────────────────────────────────────────

#[test]
fn commands_only_offer_what_applies() {
    let mut ui = Ui::new();
    ui.press("git/");
    assert_eq!(ui.app.prompt.text(), "git/");
    ui.press("<esc>/");
    insta::assert_snapshot!("commands", ui.screen(120, 40));
    assert!(!ui.sees("Undo recipe change"));
    ui.press("nonsense");
    assert!(ui.sees("No command matches."));
    ui.press("<enter><esc>");
    assert!(ui.app.dialog.is_none());
}

#[test]
fn a_secret_can_be_kept_and_changed() {
    let mut ui = Ui::new();
    ui.command("keep");
    ui.press("Alarm<enter>me<enter>");
    ui.app.paste("12\n34");
    insta::assert_snapshot!("keep", ui.screen(100, 30));
    ui.press("<enter>");
    assert_eq!(ui.status(), "Saved Alarm.");
    ui.press("<enter>");
    assert_eq!(ui.copied(), "1234");

    // An empty secret leaves the kept one alone.
    ui.command("details").press(" code<enter>home<enter><enter><enter>").press("<enter>");
    assert_eq!(ui.copied(), "1234");
    ui.command("details").press("<enter><enter><enter>5678<enter>").press("<enter>");
    assert_eq!(ui.copied(), "5678");
    let saved = ui.on_disk();
    let item = saved.find("Alarm code", None)[0];
    assert_eq!((item.tags.as_slice(), item.login()), (&["home".to_owned()][..], "me"));
}

#[test]
fn renaming_keeps_the_password() {
    let mut ui = Ui::new();
    ui.press("git").command("details").press(" at work<enter><enter>");
    assert_eq!(ui.status(), "Saved GitHub at work.");
    ui.press("<enter>");
    assert_eq!(ui.copied(), VECTOR);
}

#[test]
fn a_site_can_have_two_logins() {
    let mut ui = Ui::new();
    ui.press("git").command("another login").press("work<ctrl+s>");
    let saved = ui.on_disk();
    let mut logins: Vec<_> = saved.find("github.com", None).iter().map(|item| item.login().to_owned()).collect();
    logins.sort();
    assert_eq!(logins, ["spencer", "work"]);
}

#[test]
fn deleting_asks_first() {
    let mut ui = Ui::new();
    ui.press("wi-fi").command("delete");
    assert!(ui.sees("cannot be made again"));
    ui.press("<esc>");
    assert_eq!(ui.on_disk().items().len(), 4);
    ui.command("delete").press("<enter>");
    assert_eq!(ui.on_disk().items().len(), 3);
}

#[test]
fn backups_go_out_and_come_in() {
    let mut ui = Ui::new();
    let file = ui.tmp.path().join("my backup.passcloud");
    let path = file.to_str().unwrap().to_owned();
    ui.command("export").press("<ctrl+u>");
    ui.app.paste(&path);
    ui.press("<enter>");
    assert!(ui.status().starts_with("Wrote 4 accounts"));
    ui.command("export").press("<ctrl+u>");
    ui.app.paste(&path);
    ui.press("<enter>");
    assert!(ui.sees("Replace it?"));
    ui.press("<enter>");
    assert!(ui.status().starts_with("Wrote 4 accounts"));

    ui.press("wi-fi").command("delete").press("<enter>").command("import");
    ui.press("/no/such/file<enter>");
    assert!(ui.sees("Could not read "));
    ui.press("<ctrl+u>");
    ui.app.paste(&format!("'{path}'"));
    ui.press("<enter>");
    assert_eq!(ui.status(), "Added 1, updated 0, 3 already up to date.");
    assert_eq!(ui.on_disk().items().len(), 4);
}

// ── The rest ────────────────────────────────────────────────────────────────────────────

#[test]
fn five_hundred_accounts_scroll() {
    let mut ui = Ui::locked();
    let mut session = ui.create();
    for i in 0..500 {
        let item = Item::derived(session.recipe(SiteConfig::new(format!("site{i:03}.com"), "")));
        ui.app.dir.save(&mut session, item, NOW).unwrap();
    }
    ui.app.unlock(key());
    ui.press("<up>");
    assert!(ui.sees(" site499.com"));
    ui.press("<down>");
    assert!(ui.sees(" site000.com"));
    ui.press("<tab>").press(&"<down>".repeat(250));
    assert!(ui.sees(" site250.com") && ui.app.focus == Focus::List);
}

#[test]
fn works_without_color() {
    let mut ui = Ui::new();
    ui.press("git<tab><tab>v");
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(&ui.app, &Theme::new(Mode::Light, Depth::None), frame)).unwrap();
    use ratatui::style::{Color, Modifier};
    let cells = &terminal.backend().buffer().content;
    assert!(cells.iter().all(|cell| cell.fg == Color::Reset && cell.bg == Color::Reset));
    assert!(cells.iter().any(|cell| cell.modifier.contains(Modifier::REVERSED)));
}

#[test]
fn old_and_new_look_different_with_256_colors() {
    use ratatui::style::Color;
    for mode in [Mode::Dark, Mode::Light] {
        let theme = Theme::new(mode, Depth::Indexed);
        let seen = [theme.del, theme.add, theme.ground, theme.block];
        for (i, a) in seen.iter().enumerate() {
            assert!(matches!(a, Color::Indexed(_)) && !seen[..i].contains(a));
        }
    }
}
