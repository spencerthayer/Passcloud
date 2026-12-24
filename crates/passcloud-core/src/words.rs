use std::sync::LazyLock;

/// EFF large wordlist (7776 words), <https://www.eff.org/dice>, CC BY 3.0 US, Electronic Frontier Foundation.
/// The order is part of the v3 spec: changing it changes every diceware password and fingerprint.
pub(crate) static WORDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| include_str!("wordlist.txt").lines().collect());

#[cfg(test)]
mod tests {
    #[test]
    fn complete() {
        assert_eq!(super::WORDS.len(), 7776);
        assert_eq!((super::WORDS[0], super::WORDS[7775]), ("abacus", "zoom"));
    }
}
