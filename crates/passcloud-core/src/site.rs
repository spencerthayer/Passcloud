use url::Url;

/// JavaScript's idea of whitespace, which v3 trimmed with: Rust's, minus U+0085, plus U+FEFF.
fn is_js_space(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}

/// Whether the input names a host ("github.com", a URL) rather than something like "My Bank".
pub fn is_site_like(input: &str) -> bool {
    let raw = input.trim_matches(is_js_space);
    raw.contains("://") || (!raw.contains(is_js_space) && raw.contains('.'))
}

/// `https://www.GitHub.com:443/login?x` → `github.com`.
///
/// Host-like input keeps only the host, in lowercase ASCII, without a leading `www.` or a trailing dot.
/// Anything else is trimmed and lowercased.
pub fn normalize_site(input: &str) -> String {
    let raw = input.trim_matches(is_js_space).to_lowercase();
    if !is_site_like(&raw) {
        return raw;
    }
    let parsed = if raw.contains("://") { Url::parse(&raw) } else { Url::parse(&format!("https://{raw}")) };
    match parsed.as_ref().ok().and_then(Url::host_str) {
        None | Some("") => raw,
        Some(host) => {
            let host = host.strip_suffix('.').unwrap_or(host);
            host.strip_prefix("www.").unwrap_or(host).to_owned()
        }
    }
}

/// `Spencer@Example.com ` → `spencer@example.com`.
pub fn normalize_login(input: &str) -> String {
    input.trim_matches(is_js_space).to_lowercase()
}
