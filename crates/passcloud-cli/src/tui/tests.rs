use std::{cell::RefCell, rc::Rc};

use passcloud_core::{Item, MasterKey, Secret, SiteConfig, V3Recipe, VaultDir, derive_master_key};
use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
};
use tempfile::TempDir;

use super::{
    app::{App, Focus},
    draw::draw,
    theme::{Depth, Mode, Theme},
};

const NOW: u64 = 1_766_500_000_000;
const VECTOR: &str = "|7[0!n>V6&/MD9u8";

struct Ui {
    app: App,
    copied: Rc<RefCell<Vec<String>>>,
    tmp: TempDir,
}

fn key() -> MasterKey {
    derive_master_key("correct horse battery staple").unwrap()
}

impl Ui {
    fn locked() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let copied = Rc::new(RefCell::new(Vec::new()));
        let log = copied.clone();
        let copy = move |text: &str| {
            log.borrow_mut().push(text.to_owned());
            Ok(())
        };
        let mut app = App::new(VaultDir::new(tmp.path().join("personal")), Box::new(copy));
        app.tick(NOW, 2026);
        Self { app, copied, tmp }
    }

    /// Unlocked, with three accounts and one kept secret.
    fn new() -> Self {
        let ui = Self::locked();
        let mut session = ui.app.dir.open(key()).unwrap();
        for (site, login, title, tag) in [
            ("github.com", "spencer", "GitHub", "Work"),
            ("stripe.com", "billing@example.com", "Stripe", "Work"),
            ("netflix.com", "family@example.com", "Netflix", "Home"),
        ] {
            let mut item = Item::derived(V3Recipe::new(SiteConfig::new(site, login)));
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

    /// Presses keys: `<enter>`, `<ctrl+p>`, and anything else as typed.
    fn press(&mut self, keys: &str) -> &mut Self {
        let mut rest = keys;
        while !rest.is_empty() {
            let (code, modifiers);
            if let Some((name, after)) = rest.strip_prefix('<').and_then(|r| r.split_once('>')) {
                rest = after;
                (code, modifiers) = match name {
                    "enter" => (KeyCode::Enter, KeyModifiers::NONE),
                    "tab" => (KeyCode::Tab, KeyModifiers::NONE),
                    "esc" => (KeyCode::Esc, KeyModifiers::NONE),
                    "up" => (KeyCode::Up, KeyModifiers::NONE),
                    "down" => (KeyCode::Down, KeyModifiers::NONE),
                    "left" => (KeyCode::Left, KeyModifiers::NONE),
                    "right" => (KeyCode::Right, KeyModifiers::NONE),
                    "back" => (KeyCode::Backspace, KeyModifiers::NONE),
                    ctrl => {
                        (KeyCode::Char(ctrl.strip_prefix("ctrl+").unwrap().parse().unwrap()), KeyModifiers::CONTROL)
                    }
                };
            } else {
                let c = rest.chars().next().unwrap();
                rest = &rest[c.len_utf8()..];
                (code, modifiers) = (KeyCode::Char(c), KeyModifiers::NONE);
            }
            self.app.key(KeyEvent::new(code, modifiers));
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
        self.copied.borrow().last().cloned().unwrap_or_default()
    }

    fn status(&self) -> &str {
        self.app.status().map_or("", |status| &status.text)
    }

    /// What is saved on disk, by opening it again.
    fn on_disk(&self) -> passcloud_core::Session {
        self.app.dir.open(key()).unwrap()
    }
}

// ── Unlocking ───────────────────────────────────────────────────────────────────────────

#[test]
fn a_new_vault_asks_twice_and_writes_nothing() {
    let mut ui = Ui::locked();
    insta::assert_snapshot!("lock_new", ui.screen(100, 30));
    ui.press("correct horse battery staple<enter>");
    assert!(ui.app.session.is_none() && ui.sees("Type it again"));
    ui.press("something else<enter>");
    assert!(ui.sees("don't match"));
    ui.press("correct horse battery staple<enter>correct horse battery staple<enter>");
    assert_eq!(ui.status(), "Unlocked. Your fingerprint is maroon outsmart.");
    assert!(ui.sees("Nothing saved yet") && !ui.app.dir.exists());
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
    assert_eq!((ui.copied().as_str(), ui.copied.borrow().len()), (VECTOR, 2));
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
        let all = super::recipe::Setting::of(ui.app.recipe().unwrap());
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
    ui.press("<back><back>");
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
    assert!(ui.sees("Could not read it"));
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
    let mut session = passcloud_core::Session::create(key());
    let header = session.header_file();
    std::fs::create_dir_all(ui.app.dir.path().join("items")).unwrap();
    std::fs::write(ui.app.dir.path().join(header.path), header.text).unwrap();
    for i in 0..500 {
        let item = Item::derived(V3Recipe::new(SiteConfig::new(format!("site{i:03}.com"), "")));
        let file = session.put(item, NOW).unwrap();
        std::fs::write(ui.app.dir.path().join(file.path), file.text).unwrap();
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
