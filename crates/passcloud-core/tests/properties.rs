//! What must hold for any input: parsers of untrusted files never panic, and every password obeys its
//! settings.

use passcloud_core::{
    GenerateError, Header, Id, Keys, Memory, PassType, ProfileFile, RecoverySecret, RootKey, SecurityMode, Session,
    SiteConfig, Source, generate, normalize_login, normalize_site,
};
use proptest::prelude::*;

const SPECIAL: &str = "!@#$%^&*_-=+`~()[]{};:'\",.<>?/\\|";
const EXTENDED: &str = "¡¢£¤¥¦§¨™©®ª°±µ¿×÷";
const LOOKALIKES: &str = "_iIlL1|oO0";

fn session() -> Session {
    let setup = ProfileFile::new(SecurityMode::Standard, Memory::Mib64);
    let keys = Keys::from_bytes(setup.profile.profile_id.clone(), [7; 64], [7; 32]);
    Session::create_with(keys, &setup).unwrap()
}

/// Checks one password against the settings it was made with.
fn obeys(config: &SiteConfig, text: &str) -> Result<(), TestCaseError> {
    let chars: Vec<char> = text.chars().collect();
    prop_assert_eq!(chars.len(), config.length as usize);
    let sets: [(bool, &dyn Fn(char) -> bool); 5] = [
        (config.alpha, &|c| c.is_ascii_lowercase()),
        (config.alpha, &|c| c.is_ascii_uppercase()),
        (config.numeric, &|c| c.is_ascii_digit()),
        (config.special, &|c| SPECIAL.contains(c)),
        (config.extended, &|c| EXTENDED.contains(c)),
    ];
    for (on, is) in sets {
        prop_assert_eq!(chars.iter().any(|c| is(*c)), on, "{}", text);
    }
    if config.unique {
        let mut distinct = chars.clone();
        distinct.sort_unstable();
        distinct.dedup();
        prop_assert_eq!(distinct.len(), chars.len());
    }
    if config.separate_lookalikes {
        prop_assert!(!chars.windows(2).any(|w| LOOKALIKES.contains(w[0]) && LOOKALIKES.contains(w[1])), "{}", text);
    }
    Ok(())
}

/// Every combination of the six options at every offered length. That this ends at all shows no
/// combination has an empty set of passwords.
#[test]
fn every_offered_password_setting_ends() {
    let root = RootKey::from_bytes(Id::random(), [7; 64]);
    for bits in 0..64u32 {
        for &length in PassType::Password.lengths() {
            let on = |i: u32| bits & (1 << i) != 0;
            let config = SiteConfig {
                length,
                unique: on(0),
                alpha: on(1),
                numeric: on(2),
                separate_lookalikes: on(3),
                special: on(4),
                extended: on(5),
                ..SiteConfig::new("x.com", "me")
            };
            for counter in 1..20 {
                let config = SiteConfig { counter, ..config.clone() };
                match generate(&root, &config, 2026) {
                    Ok(text) => obeys(&config, &text).unwrap(),
                    Err(e) => assert!(
                        matches!(e, GenerateError::NoCharacters | GenerateError::TooFewCharacters { .. }),
                        "{e:?} {config:?}"
                    ),
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    #[test]
    fn any_recipe_is_answered(
        site in ".{0,40}", login in ".{0,40}", counter in any::<u64>(), kind in 0..6usize, length in any::<u32>(),
        year in any::<i32>(), flags in any::<[bool; 9]>(),
    ) {
        let [yearly, unique, alpha, numeric, separate_lookalikes, special, extended, keep_www, exact_login] = flags;
        let kind = PassType::ALL[kind];
        let config = SiteConfig {
            site, login, counter, kind, length, yearly, unique, alpha, numeric, separate_lookalikes, special, extended,
            keep_www, exact_login,
        };
        let root = RootKey::from_bytes(Id::random(), [1; 64]);
        let first = generate(&root, &config, year);
        prop_assert_eq!(&first, &generate(&root, &config, year));
        let (site, login) = (normalize_site(&config.site), normalize_login(&config.login));
        prop_assert_eq!(normalize_site(&site), site);
        prop_assert_eq!(normalize_login(&login), login);
    }

    /// The shapes that once normalized differently the second time.
    #[test]
    fn normalizing_twice_changes_nothing(site in "(https://)?(www\\.){0,3}[a-zA-Z0-9éİ\u{feff}]{0,6}(\\.[a-z0-9]{0,4}){0,3}\\.{0,3}(/x)? ?") {
        let once = normalize_site(&site);
        prop_assert_eq!(normalize_site(&once), once);
    }

    #[test]
    fn untrusted_text_never_panics(text in ".{0,300}", json in "\\{(\"(format|version|header|items|profile|kdf|key|check)\":(4|3|\"passcloud-(vault|archive|profile)\"|\\{\\}|\"[a-z]{0,8}\"),?){0,8}\\}") {
        for input in [&text, &json] {
            let _ = Header::parse(input);
            let _ = ProfileFile::parse(input);
            let _ = Source::parse(input);
            let _ = RecoverySecret::parse(input);
            let mut session = session();
            prop_assert!(session.import(input, 0, None).is_err());
            prop_assert!(session.absorb(Id::random(), input).is_err());
        }
    }

    /// Any one byte changed in a header leaves it refused: none of it goes unchecked.
    #[test]
    fn a_changed_header_is_refused(at in any::<prop::sample::Index>(), with in 0x20u8..0x7f) {
        let text = session().header_file().text.trim_end().to_owned();
        let at = at.index(text.len());
        let mut bytes = text.clone().into_bytes();
        prop_assume!(bytes[at] != with);
        bytes[at] = with;
        let changed = String::from_utf8(bytes).unwrap();
        // A change that JSON reads as the same value, such as another spelling of an escape, is no change.
        if let Ok(header) = Header::parse(&changed) {
            prop_assert_eq!(header, Header::parse(&text).unwrap());
        }
    }

    #[test]
    fn a_changed_backup_is_refused_or_changes_nothing(at in any::<prop::sample::Index>(), with in 0x20u8..0x7f) {
        let mut session = session();
        let item = passcloud_core::Item::kept("Wi-Fi", "", passcloud_core::Secret::new("hunter2"));
        session.put(item, 1).unwrap();
        let before: Vec<_> = session.items().into_iter().cloned().collect();
        let text = session.export();
        let at = at.index(text.trim_end().len());
        let mut bytes = text.into_bytes();
        bytes[at] = with;
        let _ = session.import(&String::from_utf8(bytes).unwrap(), 2, None);
        let after: Vec<_> = session.items().into_iter().cloned().collect();
        prop_assert_eq!(after, before);
    }
}
