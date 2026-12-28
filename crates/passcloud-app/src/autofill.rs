//! Filling a web page (data architecture 11): which pages a record is for, and what goes into each kind of
//! form field. The values are named by the semantic role of the record's fields, so any collection fills.

use passcloud_core::{Factor, FieldDef, Item, Sensitivity, is_site_like};
use serde_json::{Map, Value};
use url::Url;
use zeroize::Zeroizing;

use crate::{
    App, Choice,
    dialogs::Dialog,
    present::{Ctx, copy_value, has_value, otp, stored},
    records::Pending,
    shape::{self, Shape},
};

/// Where an item keeps how its websites are matched, by website.
const MATCHES: &str = "autofillMatch";

/// Which pages a website of a record stands for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Match {
    /// The same host name, with or without `www.`.
    #[default]
    Host,
    /// Any host of the registered domain.
    Domain,
    Origin,
    Url,
    Path,
    /// Kept, but never filled into.
    Never,
}

impl Match {
    pub const ALL: [Self; 6] = [Self::Host, Self::Domain, Self::Origin, Self::Url, Self::Path, Self::Never];

    fn name(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Domain => "domain",
            Self::Origin => "origin",
            Self::Url => "url",
            Self::Path => "path",
            Self::Never => "never",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Host => "this host",
            Self::Domain => "any subdomain",
            Self::Origin => "this origin",
            Self::Url => "this exact address",
            Self::Path => "under this path",
            Self::Never => "never",
        }
    }

    pub fn labelled(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.label() == label)
    }

    /// How a website of a record is matched.
    pub fn of(item: &Item, site: &str) -> Self {
        let name = item.extra.get(MATCHES).and_then(|all| all.get(site.trim())).and_then(Value::as_str);
        Self::ALL.into_iter().find(|m| Some(m.name()) == name).unwrap_or_default()
    }

    /// Writes the choices to an item. Only those that are not the usual one.
    pub fn keep(item: &mut Item, chosen: &[(&str, Self)]) {
        let all: Map<String, Value> = chosen
            .iter()
            .filter(|(_, mode)| *mode != Self::Host)
            .map(|(site, mode)| ((*site).to_owned(), mode.name().into()))
            .collect();
        if all.is_empty() {
            item.extra.remove(MATCHES);
        } else {
            item.extra.insert(MATCHES.into(), all.into());
        }
    }
}

/// The websites a value holds.
pub(crate) fn sites_in(value: &Value) -> Vec<&str> {
    match value {
        Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
        other => other.as_str().into_iter().collect(),
    }
}

/// A typed website as an address. One without a scheme is taken as `https`.
fn address(text: &str) -> Option<Url> {
    let text = text.trim();
    let url = if text.contains("://") { Url::parse(text) } else { Url::parse(&format!("https://{text}")) };
    url.ok().filter(|url| url.host_str().is_some_and(|host| !host.is_empty()))
}

fn host(url: &Url, keep_www: bool) -> &str {
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    host.strip_prefix("www.").filter(|_| !keep_www).unwrap_or(host)
}

fn without_fragment(url: &Url) -> &str {
    &url[..url::Position::AfterQuery]
}

/// Whether a page is one a website stands for.
pub(crate) fn matches(page: &Url, website: &str, mode: Match, keep_www: bool) -> bool {
    let Some(want) = address(website) else { return false };
    // What was saved with https is not filled into a page without it.
    if website.trim().to_ascii_lowercase().starts_with("https:") && page.scheme() != "https" {
        return false;
    }
    let same_host = || host(page, keep_www) == host(&want, keep_www);
    match mode {
        Match::Host | Match::Never => same_host(),
        // Only names have registered domains, never addresses in numbers.
        Match::Domain => match (page.domain(), want.domain()) {
            (Some(have), Some(want)) => {
                let registered = |name: &str| psl::domain_str(name.trim_end_matches('.')).map(str::to_owned);
                registered(have).is_some_and(|domain| registered(want) == Some(domain)) || same_host()
            }
            _ => same_host(),
        },
        Match::Origin => page.origin() == want.origin(),
        Match::Url => without_fragment(page) == without_fragment(&want),
        Match::Path => {
            let under = want.path().trim_end_matches('/');
            page.origin() == want.origin()
                && page.path().strip_prefix(under).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        }
    }
}

/// What the websites of a record say about a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    Match,
    /// The page is one the record is never to be filled into.
    Never,
    Mismatch,
}

pub(crate) fn verdict(page: &Url, websites: &[(&str, Match)], keep_www: bool) -> Verdict {
    let found = |never: bool| {
        websites.iter().any(|&(site, mode)| (mode == Match::Never) == never && matches(page, site, mode, keep_www))
    };
    if found(false) {
        Verdict::Match
    } else if found(true) {
        Verdict::Never
    } else {
        Verdict::Mismatch
    }
}

/// The values to put into a page, by role.
enum Values {
    Ready(Map<String, Value>),
    /// One of them asks for the master password first.
    Verify,
}

/// The role a field fills, if any.
fn role(def: &FieldDef) -> Option<&str> {
    match def.autofill() {
        Some("off") => None,
        Some(role) => Some(role),
        // Templates that have no type of its own for it.
        None => (def.id == "organization").then_some("organization"),
    }
}

/// The parts of an address, by role.
const ADDRESS: [(&str, &str); 5] = [
    ("street", "street-address"),
    ("city", "address-level2"),
    ("region", "address-level1"),
    ("postalCode", "postal-code"),
    ("country", "country"),
];

impl App {
    /// The page in front, where a browser extension has one.
    pub(crate) fn page_url(&self) -> Option<Url> {
        self.page.as_deref().or(self.start_search.as_deref()).and_then(address)
    }

    fn keeps_www(&self) -> bool {
        self.session.as_ref().is_some_and(|s| !s.settings().ignore_www)
    }

    /// The websites of a record: those in its fields, and what it is filed or made under.
    fn websites<'a>(&'a self, item: &'a Item) -> Vec<(&'a str, Match)> {
        let Some(session) = &self.session else { return Vec::new() };
        let mut all: Vec<(&str, Match)> = session
            .defs(item)
            .iter()
            .filter(|def| !def.hidden && matches!(def.kind.as_str(), "url" | "uri" | "domain"))
            .flat_map(|def| stored(item, &def.id).map(sites_in).unwrap_or_default())
            .map(|site| (site, Match::of(item, site)))
            .collect();
        let filed = item.recipe().map(|recipe| recipe.config.site.as_str()).or(item.site.as_deref());
        if let Some(filed) = filed.filter(|site| is_site_like(site)) {
            let listed = address(filed).is_some_and(|filed| {
                let keep = self.keeps_www();
                all.iter().any(|(site, _)| address(site).is_some_and(|site| host(&site, keep) == host(&filed, keep)))
            });
            if !listed {
                all.push((filed, Match::of(item, filed)));
            }
        }
        all
    }

    /// Whether a record is for the page in front.
    pub(crate) fn for_page(&self, item: &Item, page: &Url) -> bool {
        verdict(page, &self.websites(item), self.keeps_www()) == Verdict::Match
    }

    /// Whether the open record has anything a form could take.
    pub(crate) fn fillable(&self) -> bool {
        match self.item() {
            Some(item) => {
                self.password().is_some()
                    || self.listed(item).iter().any(|(_, def)| role(def).is_some() && has_value(item, def))
            }
            None => self.password().is_some(),
        }
    }

    /// Fills the page with the open record, asking first where it is not for that page.
    pub(crate) fn request_fill(&mut self) {
        let Some(page) = self.page_url() else { return self.complain("There is no page to fill.") };
        let keep_www = self.keeps_www();
        let verdict = match (self.item(), self.recipe()) {
            (Some(item), _) => verdict(&page, &self.websites(item), keep_www),
            (None, Some(recipe)) => verdict(&page, &[(&recipe.config.site, Match::Host)], keep_www),
            (None, None) => return,
        };
        match verdict {
            Verdict::Match => self.fill(),
            Verdict::Never => self.complain("This record is set never to be filled into this website."),
            Verdict::Mismatch => {
                let at = page.host_str().unwrap_or_default();
                self.dialog = Some(Dialog::fill_elsewhere(at, &self.title()));
            }
        }
    }

    /// Hands the values of the open record to the host to put into the page.
    pub(crate) fn fill(&mut self) {
        let Some(page) = self.page_url() else { return };
        match self.fill_values() {
            Values::Verify => self.ask_again(Pending::Fill),
            Values::Ready(values) if values.is_empty() => self.complain("There is nothing here to fill in."),
            Values::Ready(values) => {
                let mut out = Map::new();
                // The page checks that it is still the one that was looked at.
                out.insert("origin".into(), page.origin().ascii_serialization().into());
                out.insert("values".into(), values.into());
                let mut out = Value::Object(out);
                self.wants_fill = Some(Zeroizing::new(out.to_string()));
                crate::record::wipe(&mut out);
                if let Some(Choice::Saved(id)) = self.selected.clone() {
                    self.used(&id, None, passcloud_core::Action::Autofill);
                }
            }
        }
    }

    fn fill_values(&self) -> Values {
        let mut out = Map::new();
        let put = |out: &mut Map<String, Value>, role: &str, value: &str| {
            if !value.is_empty() && !out.contains_key(role) {
                out.insert(role.to_owned(), value.into());
            }
        };
        // The password block: with a change not saved yet, the form that changes a password gets both.
        let saved = self.item().and_then(Item::recipe).filter(|_| self.draft().is_some());
        match (saved, self.password()) {
            (Some(saved), Some(Ok(new))) => {
                if let Some(Ok(old)) = self.make(saved) {
                    put(&mut out, "current-password", &old);
                }
                put(&mut out, "new-password", &new);
            }
            (None, Some(Ok(secret))) => put(&mut out, "current-password", &secret),
            _ => {}
        }
        if let Some(login) = self.recipe().map(|recipe| recipe.config.login.as_str()) {
            put(&mut out, "username", login);
        }
        let (Some(session), Some(item)) = (&self.session, self.item()) else { return Values::Ready(out) };
        let ctx = Ctx { session, item, today: self.today(), now_ms: self.now_ms(), this_year: self.this_year };
        for (_, def) in self.listed(item) {
            let Some(role) = role(&def) else { continue };
            // The password block has given its own.
            if def.hidden || !def.copyable() || !has_value(item, &def) || out.contains_key(role) {
                continue;
            }
            if role == "one-time-code" && otp(item, &def).is_some_and(|o| matches!(o.factor(), Factor::Hotp { .. })) {
                // A counter moves on when its code is used, and the page may not have asked for one.
                continue;
            }
            if def.sensitivity() >= Sensitivity::Restricted && !self.is_verified() {
                return Values::Verify;
            }
            match shape::shape(&def) {
                Shape::Parts(_) | Shape::Entries(_) if role == "street-address" => {
                    let value = stored(item, &def.id);
                    let first = value.and_then(|v| v.as_array().map_or(Some(v), |all| all.first()));
                    for (part, role) in ADDRESS {
                        if let Some(text) = first.and_then(|v| v.get(part)).and_then(Value::as_str) {
                            put(&mut out, role, text);
                        }
                    }
                }
                Shape::Parts(_) | Shape::Entries(_) => {}
                _ => {
                    let Ok(text) = copy_value(&ctx, &def) else { continue };
                    let text = match role {
                        // Several lines are several values, and a form takes one.
                        "street-address" => text.as_str(),
                        _ => text.lines().next().unwrap_or_default(),
                    };
                    put(&mut out, role, text);
                }
            }
        }
        // Forms ask for what a record holds in other shapes.
        let text = |out: &Map<String, Value>, role: &str| out.get(role).and_then(Value::as_str).map(str::to_owned);
        if let Some(email) = text(&out, "email") {
            put(&mut out, "username", &email);
        }
        let names: Vec<String> = ["given-name", "family-name"].iter().filter_map(|role| text(&out, role)).collect();
        put(&mut out, "name", &names.join(" "));
        if let Some(expiry) = text(&out, "cc-exp")
            && let Some((year, month)) = expiry.split_once('-')
            && year.len() == 4
        {
            out.remove("cc-exp");
            put(&mut out, "cc-exp-month", month);
            put(&mut out, "cc-exp-year", year);
            put(&mut out, "cc-exp", &format!("{month}/{}", &year[2..]));
        }
        Values::Ready(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fits(page: &str, site: &str, mode: Match) -> bool {
        matches(&Url::parse(page).unwrap(), site, mode, false)
    }

    #[test]
    fn a_website_matches_as_its_mode_says() {
        use Match as M;
        let page = "https://accounts.example.co.uk:443/sign/in?x=1#top";
        assert!(fits(page, "accounts.example.co.uk", M::Host));
        assert!(fits("https://www.github.com/login", "github.com", M::Host));
        assert!(!fits(page, "example.co.uk", M::Host));
        assert!(fits(page, "example.co.uk", M::Domain) && fits(page, "https://shop.example.co.uk", M::Domain));
        assert!(!fits(page, "other.co.uk", M::Domain), "co.uk is a public suffix");
        assert!(!fits("https://evil.github.io", "victim.github.io", M::Domain), "so is github.io");
        assert!(!fits("https://10.0.0.1", "10.0.1.1", M::Domain) && !fits("https://192.168.1.1", "1.1", M::Domain));
        assert!(fits(page, "https://accounts.example.co.uk", M::Origin));
        assert!(!fits(page, "https://accounts.example.co.uk:8443", M::Origin));
        assert!(fits(page, "https://accounts.example.co.uk/sign/in?x=1", M::Url));
        assert!(!fits(page, "https://accounts.example.co.uk/sign/in", M::Url));
        assert!(fits(page, "https://accounts.example.co.uk/sign", M::Path));
        assert!(!fits(page, "https://accounts.example.co.uk/si", M::Path), "whole path segments only");
        assert!(!fits("http://github.com/", "https://github.com", M::Host), "no downgrade");
        assert!(!fits("https://github.com.evil.test/", "github.com", M::Domain));
    }

    #[test]
    fn never_refuses_only_what_nothing_else_allows() {
        let page = Url::parse("https://a.example.com/").unwrap();
        let never = ("a.example.com", Match::Never);
        assert_eq!(verdict(&page, &[never], false), Verdict::Never);
        assert_eq!(verdict(&page, &[never, ("example.com", Match::Domain)], false), Verdict::Match);
        assert_eq!(verdict(&page, &[("b.com", Match::Never)], false), Verdict::Mismatch);
    }
}
