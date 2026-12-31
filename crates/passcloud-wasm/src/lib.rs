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
    copied: Arc<Mutex<Option<Copied>>>,
    /// The seconds after which what was last taken off `copied` is cleared.
    seconds: u32,
}

/// A secret waiting for the page to put it on the clipboard, and for how long.
type Copied = (Zeroizing<String>, u64);

#[wasm_bindgen]
impl Passcloud {
    /// `touch`: a phone or tablet. `can_fill`: a password can be put into the page in front, whose address
    /// is `page`.
    #[wasm_bindgen(constructor)]
    pub fn new(touch: bool, can_fill: bool, page: Option<String>) -> Passcloud {
        let copied = Arc::new(Mutex::new(None));
        let to = copied.clone();
        let copy = move |secret: &str, seconds| {
            *to.lock().unwrap_or_else(PoisonError::into_inner) = Some((Zeroizing::new(secret.to_owned()), seconds));
            Ok(())
        };
        let first = VaultStore::new(storage::Vault::named("default"));
        let mut app = App::new(first, Box::new(copy), Box::new(storage::Secrets));
        app.set_device(Box::new(storage::Browser));
        app.touch = touch;
        app.file_panels = true;
        app.has_icon = true;
        app.no_quit = true;
        app.can_discard = true;
        app.clears_while_open = true;
        app.can_fill = can_fill;
        app.start_search = page.as_deref().map(|address| site_name(address, true));
        app.page = page;
        app.place = "this browser".into();
        Passcloud { app, copied, seconds: 0 }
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
        let (secret, seconds) = self.copied.lock().unwrap_or_else(PoisonError::into_inner).take()?;
        self.seconds = seconds as u32;
        Some(secret.to_string())
    }

    /// After how many seconds the secret last taken is cleared.
    #[wasm_bindgen(js_name = copySeconds)]
    pub fn copy_seconds(&self) -> u32 {
        self.seconds
    }

    /// An address to open.
    #[wasm_bindgen(js_name = takeOpen)]
    pub fn take_open(&mut self) -> Option<String> {
        self.app.wants_open.take()
    }

    /// What to fill into the page in front, as JSON: `{origin, values}`, by autofill role.
    #[wasm_bindgen(js_name = takeFill)]
    pub fn take_fill(&mut self) -> Option<String> {
        self.app.wants_fill.take().map(|values| values.to_string())
    }

    /// An image file on show, as a `data:` address.
    pub fn preview(&self, id: &str) -> Option<String> {
        self.app.preview(id)
    }

    /// Whether the file being chosen is for a field of pictures.
    #[wasm_bindgen(js_name = choosingImage)]
    pub fn choosing_image(&mut self) -> bool {
        self.app.choosing_image()
    }

    /// The action that needs a file: `restore`, `import`, `importKeyfile`, `importSchema` or `attach` to open one, any
    /// other to download one.
    #[wasm_bindgen(js_name = takeFile)]
    pub fn take_file(&mut self) -> Option<String> {
        let action = self.app.wants_file.take()?;
        serde_json::to_value(action).ok()?.as_str().map(str::to_owned)
    }

    /// Restores from, or takes the collection definition in, the text of the file the user picked.
    #[wasm_bindgen(js_name = useText)]
    pub fn use_text(&mut self, name: &str, text: String) -> Result<(), JsError> {
        self.app.use_text(action(name)?, text);
        Ok(())
    }

    /// Takes in the bytes of a file to import, its key file, or a file to attach.
    #[wasm_bindgen(js_name = useBytes)]
    pub fn use_bytes(&mut self, name: &str, file: &str, bytes: Vec<u8>) -> Result<(), JsError> {
        self.app.use_bytes(action(name)?, file, bytes);
        Ok(())
    }

    /// The content of the file to download, unless there is a problem, which the screen then says.
    #[wasm_bindgen(js_name = exportFile)]
    pub fn export_file(&mut self) -> Option<Vec<u8>> {
        match self.app.export_file() {
            Ok(bytes) => Some(bytes.to_vec()),
            Err(problem) => {
                self.app.complain(problem);
                None
            }
        }
    }

    /// The name to give the file of [`Passcloud::export_file`].
    #[wasm_bindgen(js_name = exportName)]
    pub fn export_name(&self) -> String {
        self.app.export_name()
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
