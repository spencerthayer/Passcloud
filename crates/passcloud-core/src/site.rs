use unicode_normalization::UnicodeNormalization;
use url::Url;

/// The whitespace of JavaScript's `trim`: Unicode White_Space, minus U+0085, plus U+FEFF.
fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

/// NFC, trimmed, lowercased, and NFC again, since lowercasing can undo it.
fn fold(input: &str) -> String {
    let composed: String = input.nfc().collect();
    composed.trim_matches(is_space).to_lowercase().nfc().collect()
}

/// Applies a rule until it changes nothing, so that a normalized name stays what it is however often it is
/// normalized again. A saved recipe must make the password its input made.
fn settle(input: &str, rule: fn(&str) -> String) -> String {
    let mut out = rule(input);
    loop {
        let next = rule(&out);
        if next == out {
            return out;
        }
        out = next;
    }
}

/// Whether the input names a host ("github.com", a URL) rather than something like "My Bank".
pub fn is_site_like(input: &str) -> bool {
    let raw = input.trim_matches(is_space);
    raw.contains("://") || (!raw.contains(is_space) && raw.contains('.'))
}

/// NFC and trimmed, with capitals kept.
fn tidy(input: &str) -> String {
    let composed: String = input.nfc().collect();
    composed.trim_matches(is_space).to_owned()
}

/// `https://www.GitHub.com:443/login?x` → `github.com`.
///
/// Host-like input keeps only the host, in lowercase ASCII, without a leading `www.` or a trailing dot.
/// Anything else is trimmed and lowercased.
pub fn normalize_site(input: &str) -> String {
    site_name(input, false)
}

/// [`normalize_site`], keeping a leading `www.` for someone who tells such sites apart.
pub fn site_name(input: &str, keep_www: bool) -> String {
    settle(input, if keep_www { |input| host(input, true) } else { |input| host(input, false) })
}

fn host(input: &str, keep_www: bool) -> String {
    let raw = fold(input);
    if !is_site_like(&raw) {
        return raw;
    }
    let parsed = if raw.contains("://") { Url::parse(&raw) } else { Url::parse(&format!("https://{raw}")) };
    match parsed.as_ref().ok().and_then(Url::host_str) {
        None | Some("") => raw,
        Some(host) => {
            let host = host.strip_suffix('.').unwrap_or(host);
            host.strip_prefix("www.").filter(|_| !keep_www).unwrap_or(host).to_owned()
        }
    }
}

/// `Spencer@Example.com ` → `spencer@example.com`.
pub fn normalize_login(input: &str) -> String {
    settle(input, fold)
}

/// [`normalize_login`], keeping capitals for someone who tells such logins apart.
pub fn login_name(input: &str, exact_case: bool) -> String {
    settle(input, if exact_case { tidy } else { fold })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_of_one_account_agree() {
        for (input, want) in [
            ("https://www.GitHub.com:443/login?x=1", "github.com"),
            ("github.com/settings", "github.com"),
            ("accounts.google.com", "accounts.google.com"),
            ("example.com.", "example.com"),
            ("bücher.de", "xn--bcher-kva.de"),
            ("  My Bank ", "my bank"),
            ("\u{feff}x.com", "x.com"),
            ("", ""),
        ] {
            assert_eq!(normalize_site(input), want, "{input:?}");
        }
        for doubled in ["www.www.example.com", "example.com..", "https://www.www.example.com./x"] {
            assert_eq!(normalize_site(doubled), "example.com", "{doubled}");
        }
        // A composed and a decomposed é, as two keyboards may type it.
        assert_eq!(normalize_login("Jose\u{301}"), normalize_login(" JOSÉ "));
        assert_eq!(normalize_site("Caf\u{e9}"), normalize_site("cafe\u{301}"));
    }
}
