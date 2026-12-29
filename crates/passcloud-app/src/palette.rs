//! The quick-access palette (quick access 20.1): the same app, narrowed to search, run and dismiss. What
//! the full window shows is put aside while it is up, and comes back after.

use std::mem;

use passcloud_core::Id;

use crate::{App, Choice, Dialog, Flow, Focus, Input, Key, Scope, Step};

#[derive(Default)]
pub(crate) struct Palette {
    /// The application that was in front when it was summoned, for ranking.
    pub app: Option<String>,
    saved: Saved,
}

/// What the full window was showing.
#[derive(Default)]
struct Saved {
    prompt: Input,
    focus: Option<Focus>,
    selected: Option<Choice>,
    scope: Scope,
    view: Option<Id>,
    line: Option<String>,
    dialog: Option<Dialog>,
    below: Vec<Dialog>,
}

/// How the palette is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leave {
    /// Put it away: the user is done, or gave up.
    Hide,
    /// What was asked for takes the full window.
    Show,
}

impl App {
    pub fn in_palette(&self) -> bool {
        self.palette.is_some()
    }

    /// The application in front when the palette was summoned.
    pub(crate) fn front_app(&self) -> Option<&str> {
        self.palette.as_ref().and_then(|p| p.app.as_deref())
    }

    /// Whether there is something for a palette to do: not before a vault is made.
    pub fn palette_can_open(&self) -> bool {
        self.session.is_some() || self.flow() != Flow::New && matches!(self.lock_step(), Step::Master | Step::Secret)
    }

    /// Summons the palette, with the application in front.
    pub fn open_palette(&mut self, app: Option<String>) {
        if self.palette.is_some() {
            return;
        }
        self.active();
        self.palette = Some(Palette { app, saved: Saved::default() });
        self.retrieved = false;
        if self.session.is_some() {
            self.set_aside();
        }
    }

    /// Keeps what the window shows, and starts a search of everything.
    pub(crate) fn set_aside(&mut self) {
        let saved = Saved {
            prompt: mem::take(&mut self.prompt),
            focus: Some(mem::replace(&mut self.focus, Focus::Prompt)),
            selected: self.selected.take(),
            scope: mem::replace(&mut self.scope, Scope::All),
            view: self.view.take(),
            line: self.line.take(),
            dialog: self.dialog.take(),
            below: mem::take(&mut self.below),
        };
        if let Some(palette) = &mut self.palette {
            palette.saved = saved;
        }
        self.fresh = None;
        self.shown = false;
        self.revealed.clear();
        self.search_changed();
    }

    fn put_back(&mut self, saved: Saved) {
        // Nothing was set aside while the vault was locked.
        let Some(focus) = saved.focus else { return };
        self.prompt = saved.prompt;
        self.focus = focus;
        self.scope = saved.scope;
        self.view = saved.view;
        self.dialog = saved.dialog;
        self.below = saved.below;
        self.fresh = None;
        self.shown = false;
        self.revealed.clear();
        self.verified = None;
        let still = |choice: &Choice| match choice {
            Choice::Saved(id) => self.session.as_ref().is_some_and(|s| s.get(id).is_some()),
            Choice::New => false,
        };
        self.selected = saved.selected.filter(still);
        self.line = saved.line;
        if self.selected.is_none() {
            self.search_changed();
        }
    }

    pub fn close_palette(&mut self) {
        if let Some(palette) = self.palette.take()
            && self.session.is_some()
        {
            self.close_dialogs();
            self.put_back(palette.saved);
        }
    }

    /// Whether losing the focus should leave it up, so that what is half typed is not lost.
    pub fn palette_holds(&self) -> bool {
        self.palette.is_some() && self.editing()
    }

    /// What the host should do with its palette window, once.
    pub fn take_leave(&mut self) -> Option<Leave> {
        self.leave.take()
    }

    /// Says whether what the palette had selected is what the window now shows.
    pub(crate) fn leave_palette(&mut self, how: Leave) -> bool {
        if self.palette.is_none() {
            return false;
        }
        self.leave = Some(how);
        match how {
            Leave::Hide => self.close_palette(),
            Leave::Show => {
                if let Some(palette) = self.palette.take()
                    && palette.saved.dialog.is_some()
                {
                    // Something is being edited in the window: it stays as it was.
                    self.close_dialogs();
                    self.put_back(palette.saved);
                    return false;
                }
                return true;
            }
        }
        false
    }

    /// Drops what was set aside, when the vaults lock.
    pub(crate) fn forget_aside(&mut self) {
        if let Some(palette) = &mut self.palette {
            palette.saved = Saved::default();
        }
    }

    pub(crate) fn palette_back(&mut self) {
        if let Scope::Folder(id) = &self.scope {
            let parent = self.session.as_ref().and_then(|s| s.entry(id)).and_then(|f| f.folder.clone());
            self.go_to(parent.map_or(Scope::All, Scope::Folder));
        } else {
            self.leave_palette(Leave::Hide);
        }
    }

    /// Keys that mean something else in the palette. Says whether this was one.
    pub(crate) fn palette_key(&mut self, key: Key) -> bool {
        if self.palette.is_none() {
            return false;
        }
        match key {
            // Back through the lock screen's questions, then away.
            Key::Esc if self.session.is_none() && !self.lock_goes_back() => {
                self.leave_palette(Leave::Hide);
            }
            Key::Esc if self.session.is_some() => self.palette_back(),
            Key::Tab if self.session.is_some() => self.act(crate::Action::Actions),
            Key::BackTab if self.session.is_some() => self.act(crate::Action::Folders),
            Key::Right if self.item().is_some() => self.act(crate::Action::SelectField),
            Key::Ctrl('c') => {}
            _ => return false,
        }
        true
    }

    /// After something was done in the palette: away once a secret was fetched, or over to the window for
    /// what only it can show.
    pub(crate) fn settle_palette(&mut self) {
        let retrieved = mem::take(&mut self.retrieved);
        if self.palette.is_none() || self.session.is_none() {
            return;
        }
        if self.wants_file.is_some() || self.dialog.is_none() && self.focus == Focus::Recipe && !retrieved {
            self.leave_palette(Leave::Show);
        } else if retrieved && self.dialog.is_none() {
            self.leave_palette(Leave::Hide);
        }
    }

    /// Selects a record just made in the palette, ready for Enter.
    pub(crate) fn pick_in_palette(&mut self, id: &Id) {
        self.prompt.clear();
        self.focus = Focus::Prompt;
        self.search_changed();
        self.select(Some(Choice::Saved(id.clone())));
    }
}
