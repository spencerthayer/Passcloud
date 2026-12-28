//! Where the recovery secret is kept on this device, so that it is typed once rather than at every unlock.
//! It is never in the vault, a backup or a profile file.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use passcloud_core::{Id, RecoverySecret};

pub trait Keeper: Send {
    /// What was kept for the vault with this profile.
    fn load(&self, profile: &Id) -> Option<RecoverySecret>;
    fn save(&self, profile: &Id, secret: &RecoverySecret) -> Result<(), String>;
    fn forget(&self, profile: &Id);
    /// Forgets every secret kept in this place, where it holds no more than the one vault. A store shared
    /// by many vaults, such as the system's, keeps them.
    fn forget_all(&self) {}
}

/// Keeps it until the program ends. For tests.
#[derive(Clone, Default)]
pub struct Memory(Arc<Mutex<HashMap<Id, String>>>);

impl Keeper for Memory {
    fn load(&self, profile: &Id) -> Option<RecoverySecret> {
        RecoverySecret::parse(self.0.lock().ok()?.get(profile)?).ok()
    }

    fn save(&self, profile: &Id, secret: &RecoverySecret) -> Result<(), String> {
        self.0.lock().map_err(|e| e.to_string())?.insert(profile.clone(), secret.reveal().to_string());
        Ok(())
    }

    fn forget(&self, profile: &Id) {
        if let Ok(mut all) = self.0.lock() {
            all.remove(profile);
        }
    }

    fn forget_all(&self) {
        if let Ok(mut all) = self.0.lock() {
            all.clear();
        }
    }
}

/// Keeps nothing: the secret is asked for every time.
pub struct Nowhere;

impl Keeper for Nowhere {
    fn load(&self, _: &Id) -> Option<RecoverySecret> {
        None
    }

    fn save(&self, _: &Id, _: &RecoverySecret) -> Result<(), String> {
        Err("There is nowhere safe to keep the recovery secret here.".into())
    }

    fn forget(&self, _: &Id) {}
}

/// The system's own secret store: the Keychain, Windows Credential Manager, or the Secret Service.
/// Setting `PASSCLOUD_NO_KEYCHAIN` turns it off, for scripts and tests.
#[cfg(not(target_arch = "wasm32"))]
pub fn system() -> Box<dyn Keeper> {
    if std::env::var_os("PASSCLOUD_NO_KEYCHAIN").is_some() || !native::ready() {
        return Box::new(Nowhere);
    }
    Box::new(native::System)
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::sync::OnceLock;

    use keyring_core::Entry;
    use passcloud_core::{Id, RecoverySecret};
    use zeroize::Zeroizing;

    const SERVICE: &str = "Passcloud recovery secret";

    /// Whether there is a store to use. Set up once.
    pub fn ready() -> bool {
        static READY: OnceLock<bool> = OnceLock::new();
        *READY.get_or_init(|| {
            #[cfg(target_os = "macos")]
            let store = apple_native_keyring_store::keychain::Store::new();
            #[cfg(target_os = "ios")]
            let store = apple_native_keyring_store::protected::Store::new();
            #[cfg(windows)]
            let store = windows_native_keyring_store::Store::new();
            #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
            let store = zbus_secret_service_keyring_store::Store::new();
            store.map(|store| keyring_core::set_default_store(store)).is_ok()
        })
    }

    pub struct System;

    fn entry(profile: &Id) -> Result<Entry, String> {
        Entry::new(SERVICE, profile.as_str()).map_err(|e| e.to_string())
    }

    impl super::Keeper for System {
        fn load(&self, profile: &Id) -> Option<RecoverySecret> {
            let text = Zeroizing::new(entry(profile).ok()?.get_password().ok()?);
            RecoverySecret::parse(&text).ok()
        }

        fn save(&self, profile: &Id, secret: &RecoverySecret) -> Result<(), String> {
            entry(profile)?
                .set_password(&secret.reveal())
                .map_err(|e| format!("Could not keep the recovery secret on this device: {e}"))
        }

        fn forget(&self, profile: &Id) {
            if let Ok(entry) = entry(profile) {
                let _ = entry.delete_credential();
            }
        }
    }
}
