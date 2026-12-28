//! The web app and the browser extension: the same [`App`] the other apps run, on the page's main thread.
//!
//! The page paints the screen the app describes and sends back what the user did (`src/host.ts`). What only
//! a browser can do, such as the clipboard and files, the app asks of the page. Keys stay in here.

mod storage;

use std::sync::{Arc, Mutex, PoisonError};

use passcloud_app::{Action, App, Did, key_name};
use passcloud_core::{GenerateError, Id, RootKey, SiteConfig, VaultStore, generate, site_name};
use serde_json::Value;
use wasm_bindgen::prelude::*;
use zeroize::{Zeroize, Zeroizing};

fn fail(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

/// An action by the name the screen gives it.
fn action(name: &str) -> Result<Action, JsError> {
    serde_json::from_value(name.into()).map_err(fail)
}

/// A password from a root key the caller already has, to hold this build to the frozen vectors.
/// It reads nothing from any vault.
#[wasm_bindgen(js_name = generateFromRoot)]
pub fn generate_from_root(root: &[u8], recipe: &str, year: f64) -> Result<String, JsError> {
    let root = RootKey::from_bytes(Id::random(), root.try_into().map_err(fail)?);
    let value: Value = serde_json::from_str(recipe).map_err(fail)?;
    // What a number field holds need not be a counter.
    if !value["counter"].is_u64() {
        return Err(fail(GenerateError::BadCounter));
    }
    let config: SiteConfig = serde_json::from_value(value).map_err(fail)?;
    // Anything not whole becomes 0, which the core refuses.
    let year = if year.fract() == 0.0 { year as i32 } else { 0 };
    generate(&root, &config, year).map(|password| password.to_string()).map_err(fail)
}

/// The app in one page. The page calls [`Passcloud::tick`] before anything else it does, and after each call
/// takes what the app asked for.
#[wasm_bindgen]
pub struct Passcloud {
    app: App,
    copied: Arc<Mutex<Option<Zeroizing<String>>>>,
}

#[wasm_bindgen]
impl Passcloud {
    /// `touch`: a phone or tablet. `can_fill`: a password can be put into the page in front, whose address
    /// is `page`.
    #[wasm_bindgen(constructor)]
    pub fn new(touch: bool, can_fill: bool, page: Option<String>) -> Passcloud {
        let copied = Arc::new(Mutex::new(None));
        let to = copied.clone();
        let copy = move |secret: &str| {
            *to.lock().unwrap_or_else(PoisonError::into_inner) = Some(Zeroizing::new(secret.to_owned()));
            Ok(())
        };
        let mut app = App::new(VaultStore::new(storage::Vault), Box::new(copy), Box::new(storage::Secrets));
        app.touch = touch;
        app.file_panels = true;
        app.no_quit = true;
        app.can_discard = true;
        app.clears_while_open = true;
        app.can_fill = can_fill;
        app.start_search = page.map(|address| site_name(&address, true));
        app.place = "this browser".into();
        Passcloud { app, copied }
    }

    /// Says whether anything on screen changed.
    pub fn tick(&mut self, now_ms: f64, year: i32) -> bool {
        self.app.tick(now_ms as u64, year)
    }

    /// What the user did, as the JSON of a [`Did`].
    pub fn handle(&mut self, mut did: String) -> Result<(), JsError> {
        let parsed: Result<Did, _> = serde_json::from_str(&did);
        // It may hold the master password.
        did.zeroize();
        self.app.apply(parsed.map_err(fail)?);
        Ok(())
    }

    /// The slow part of unlocking, once the screen says it is due.
    pub fn derive(&mut self) {
        if self.app.is_deriving() {
            self.app.derive();
        }
    }

    /// Everything to paint, as JSON.
    pub fn screen(&self) -> String {
        let keys: fn(Action) -> &'static str = if self.app.touch { |_| "" } else { key_name };
        serde_json::to_string(&self.app.screen(keys)).expect("valid JSON")
    }

    /// A secret to put on the clipboard.
    #[wasm_bindgen(js_name = takeCopy)]
    pub fn take_copy(&mut self) -> Option<String> {
        let secret = self.copied.lock().unwrap_or_else(PoisonError::into_inner).take();
        secret.map(|secret| secret.to_string())
    }

    /// A password to fill into the page in front.
    #[wasm_bindgen(js_name = takeFill)]
    pub fn take_fill(&mut self) -> Option<String> {
        self.app.wants_fill.take().map(|secret| secret.to_string())
    }

    /// The action that needs a file: `restore` or `import` to open one, `export` or `exportProfile` to
    /// download one.
    #[wasm_bindgen(js_name = takeFile)]
    pub fn take_file(&mut self) -> Option<String> {
        let action = self.app.wants_file.take()?;
        serde_json::to_value(action).ok()?.as_str().map(str::to_owned)
    }

    /// Restores or imports the text of the file the user picked.
    #[wasm_bindgen(js_name = useText)]
    pub fn use_text(&mut self, name: &str, text: String) -> Result<(), JsError> {
        self.app.use_text(action(name)?, text);
        Ok(())
    }

    /// The content of a file to download, unless there is a problem, which the screen then says.
    #[wasm_bindgen(js_name = exportText)]
    pub fn export_text(&mut self, name: &str) -> Result<Option<String>, JsError> {
        let action = action(name)?;
        Ok(self.app.export_text(action).map_err(|problem| self.app.complain(problem)).ok())
    }

    /// The download has started.
    pub fn exported(&mut self) {
        self.app.say("Downloaded the file.");
        self.app.exported();
    }

    /// Something the page was asked to do did not work.
    pub fn complain(&mut self, problem: &str) {
        self.app.complain(problem);
    }
}
