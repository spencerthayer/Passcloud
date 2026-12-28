//! What the search field finds, by the core's search: words, `key:value` filters and how often and lately
//! records are used. Words are also searched in the other vaults that are unlocked.

use std::borrow::Cow;

use passcloud_core::{
    Filter, Hit, Item, Query, SearchContext, Session, State, Surface, UsageLog, is_site_like, normalize_site,
};

use crate::{App, Scope};

/// A record a search found, and the vault it is in.
pub(crate) struct Found<'a> {
    pub vault: &'a str,
    pub session: &'a Session,
    pub hit: Hit,
}

impl<'a> Found<'a> {
    pub fn item(&self) -> Option<&'a Item> {
        self.session.get(&self.hit.item)
    }
}

/// Whether a search is for records in the archive or the trash.
fn elsewhere(query: &Query) -> bool {
    query.filters.iter().any(|f| matches!(f, Filter::Is(State::Archived | State::Trashed)))
}

impl App {
    /// Where records are used from here: a web page can be filled only by the browser extension.
    pub(crate) fn surface(&self) -> Surface {
        if self.can_fill { Surface::Browser } else { Surface::Palette }
    }

    pub(crate) fn context<'a>(&'a self, vault: &'a str) -> SearchContext<'a> {
        SearchContext {
            surface: self.surface(),
            now_ms: self.now_ms(),
            today: self.today(),
            vault,
            site: self.start_search.as_deref(),
            app: self.front_app(),
            directory: self.directory.as_deref(),
            project: None,
        }
    }

    /// The records of one vault that match, best first, within what the list is about.
    fn hits(&self, session: &Session, usage: &UsageLog, vault: &str, typed: &str, scope: &Scope) -> Vec<Hit> {
        // A pasted address should find its site.
        let typed: Cow<str> = if typed.contains("://") && is_site_like(typed.trim()) {
            normalize_site(typed.trim()).into()
        } else {
            typed.into()
        };
        let within: Cow<str> = match scope {
            Scope::Trash => format!("is:trashed {typed}").into(),
            Scope::Archive => format!("is:archived {typed}").into(),
            _ => Cow::Borrowed(&typed),
        };
        let mut hits = session.search(&within, &self.context(vault), usage);
        // Records for the page in front are found by their website rules, whatever its host is called.
        if let Some(page) = self.page_url().filter(|_| self.start_search.as_deref() == Some(typed.trim())) {
            let found: Vec<Hit> = session
                .items()
                .into_iter()
                .filter(|item| !item.archived && !hits.iter().any(|hit| hit.item == item.id))
                .filter(|item| self.for_page(item, &page))
                .map(|item| Hit {
                    item: item.id.clone(),
                    score: 0.0,
                    action: passcloud_core::Action::Autofill,
                    field: None,
                })
                .collect();
            hits.splice(0..0, found);
        }
        if let Scope::Folder(folder) = scope
            && !elsewhere(&Query::parse(&typed))
        {
            hits.retain(|hit| {
                let filed = session.get(&hit.item).and_then(|item| item.folder.as_ref());
                filed.is_some_and(|f| session.folder_path(f).iter().any(|f| f.id == *folder))
            });
        }
        hits
    }

    /// What the search on screen finds. With words to look for, every unlocked vault is searched.
    pub(crate) fn found(&self, query: &Query) -> Vec<Found<'_>> {
        let Some(session) = &self.session else { return Vec::new() };
        let typed = self.prompt.text();
        let of = |vault, session, hits: Vec<Hit>| hits.into_iter().map(move |hit| Found { vault, session, hit });
        let own = self.hits(session, &self.usage, &self.vault, typed, &self.scope);
        let mut all: Vec<Found> = of(self.vault.as_str(), session, own).collect();
        let asks = !query.words.is_empty() || query.filters.iter().any(|f| matches!(f, Filter::Vault(_)));
        if asks && self.scope == Scope::All && self.view.is_none() && !self.parked.is_empty() {
            for other in &self.parked {
                let hits = self.hits(&other.session, &other.usage, &other.name, typed, &Scope::All);
                all.extend(of(other.name.as_str(), &other.session, hits));
            }
            // By nothing that changes with which vault is on screen, or moving down the list would reorder it.
            all.sort_by_cached_key(|found| {
                let title = found.item().map_or_else(String::new, |item| item.title.to_lowercase());
                (std::cmp::Reverse((found.hit.score * 1000.0) as i64), title, found.hit.item.clone())
            });
        }
        all
    }
}

/// The words typed, for telling which of the records found are called like them.
pub(crate) struct Words {
    text: String,
    site: String,
}

impl Words {
    pub fn new(query: &Query) -> Self {
        let text = query.words.join(" ");
        // A pasted address should find its site.
        let site = if is_site_like(&text) { normalize_site(&text) } else { text.clone() };
        Self { text, site }
    }

    /// Whether the words are in what a record is called: its title, site, login, tags or other names.
    pub fn name(&self, item: &Item) -> bool {
        let has = |text: &str| text.to_lowercase().contains(&self.text);
        item.site.as_deref().unwrap_or_default().contains(&self.site)
            || has(&item.title)
            || has(item.login())
            || item.tags.iter().chain(&item.aliases).any(|t| has(t))
    }

    pub fn start(&self, item: &Item) -> bool {
        let starts = |text: &str| text.to_lowercase().starts_with(&self.text);
        starts(&item.title)
            || item.site.as_deref().is_some_and(|site| site.starts_with(&self.site))
            || starts(item.login())
    }
}
