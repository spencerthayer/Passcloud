//! An SSH agent over a Unix socket, serving the vault's SSH keys. It lists and signs, and nothing else: keys
//! are neither added, removed nor handed out.

use std::{
    ffi::OsString,
    fs,
    io::{self, BufRead, Write},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use passcloud_core::Session;
use rsa::{
    BigUint, RsaPrivateKey,
    sha2::{Sha256, Sha512},
    signature::{SignatureEncoding, Signer},
};
use ssh_agent_lib::{
    agent::{Session as Protocol, listen},
    error::AgentError,
    proto::{Identity, PublicCredential, SignRequest, signature},
};
use ssh_key::{Algorithm, HashAlg, PrivateKey, Signature, private::KeypairData, public::KeyData};
use tokio::signal::unix::{SignalKind, signal};

use crate::{Outcome, records::stored};

enum Key {
    Rsa(Box<RsaPrivateKey>),
    /// Ed25519 and the NIST curves.
    Other(Box<PrivateKey>),
}

struct Held {
    public: KeyData,
    comment: String,
    key: Key,
}

impl Held {
    fn sign(&self, data: &[u8], flags: u32) -> Result<Signature, AgentError> {
        match &self.key {
            Key::Rsa(key) => {
                let (hash, bytes) = if flags & signature::RSA_SHA2_512 != 0 {
                    let key = rsa::pkcs1v15::SigningKey::<Sha512>::new((**key).clone());
                    (HashAlg::Sha512, key.try_sign(data).map_err(AgentError::other)?.to_vec())
                } else if flags & signature::RSA_SHA2_256 != 0 {
                    let key = rsa::pkcs1v15::SigningKey::<Sha256>::new((**key).clone());
                    (HashAlg::Sha256, key.try_sign(data).map_err(AgentError::other)?.to_vec())
                } else {
                    // `ssh-rsa` signs a SHA-1 hash, which is broken.
                    return Err(AgentError::Failure);
                };
                Signature::new(Algorithm::Rsa { hash: Some(hash) }, bytes).map_err(AgentError::other)
            }
            Key::Other(key) => key.try_sign(data).map_err(AgentError::other),
        }
    }
}

/// Reads one record's key, or says why it cannot be served. No message repeats key material.
fn load(text: &str, passphrase: Option<&str>, title: &str) -> Result<Held, String> {
    let skip = |why: &str| format!("Skipped {title}: {why}");
    let text = format!("{}\n", text.replace("\r\n", "\n").trim());
    let mut key = PrivateKey::from_openssh(zeroize::Zeroizing::new(text).as_str())
        .map_err(|_| skip("its private key is not in the OpenSSH format. `ssh-keygen -p -f FILE` converts one."))?;
    if key.is_encrypted() {
        let passphrase = passphrase.ok_or_else(|| skip("its key is encrypted and it has no passphrase."))?;
        key = key.decrypt(passphrase).map_err(|_| skip("the passphrase does not open its key."))?;
    }
    let public = key.public_key().key_data().clone();
    let comment = if key.comment().is_empty() { title.to_owned() } else { key.comment().to_owned() };
    let key = match key.key_data() {
        // ssh-key 0.6 builds RSA keys with one prime twice, so they are built here.
        KeypairData::Rsa(pair) => {
            let number = |n: &ssh_key::Mpint| BigUint::try_from(n).map_err(|_| skip("its key is damaged."));
            let primes = vec![number(&pair.private.p)?, number(&pair.private.q)?];
            let rsa = RsaPrivateKey::from_components(
                number(&pair.public.n)?,
                number(&pair.public.e)?,
                number(&pair.private.d)?,
                primes,
            )
            .map_err(|_| skip("its key is damaged."))?;
            Key::Rsa(Box::new(rsa))
        }
        KeypairData::Ed25519(_) | KeypairData::Ecdsa(_) => Key::Other(Box::new(key)),
        _ => return Err(skip("only Ed25519, ECDSA and RSA keys are served.")),
    };
    Ok(Held { public, comment, key })
}

/// Every SSH key of the vault that is not in the trash or the archive.
fn keys(session: &Session) -> Vec<Held> {
    let mut held: Vec<Held> = Vec::new();
    for item in session.items().into_iter().filter(|item| !item.archived) {
        let defs = session.defs(item);
        for def in defs.iter().filter(|def| def.kind == "ssh-private-key") {
            let Some(text) = stored(item, &def.id).and_then(|v| v.as_str()).filter(|t| !t.is_empty()) else {
                continue;
            };
            let passphrase =
                defs.iter().filter(|def| def.kind == "passphrase").find_map(|def| stored(item, &def.id)?.as_str());
            match load(text, passphrase, &item.title) {
                Ok(key) if held.iter().all(|h| h.public != key.public) => held.push(key),
                Ok(_) => {}
                Err(problem) => eprintln!("{problem}"),
            }
        }
    }
    held
}

/// Who says yes to a signature.
#[derive(Clone)]
enum Confirm {
    /// The program of `$SSH_ASKPASS`, which says yes by succeeding.
    Askpass(OsString),
    Terminal,
}

impl Confirm {
    fn find() -> Outcome<Self> {
        if let Some(program) = std::env::var_os("SSH_ASKPASS").filter(|p| !p.is_empty()) {
            return Ok(Self::Askpass(program));
        }
        terminal().map_err(|_| "--confirm needs a terminal to ask at, or SSH_ASKPASS.")?;
        Ok(Self::Terminal)
    }

    fn ask(&self, question: &str) -> bool {
        match self {
            Self::Askpass(program) => Command::new(program)
                .arg(question)
                .env("SSH_ASKPASS_PROMPT", "confirm")
                .status()
                .is_ok_and(|status| status.success()),
            Self::Terminal => {
                let ask = || -> io::Result<bool> {
                    let mut tty = terminal()?;
                    write!(tty, "{question} [y/N] ")?;
                    let mut answer = String::new();
                    io::BufReader::new(tty).read_line(&mut answer)?;
                    Ok(matches!(answer.trim().to_lowercase().as_str(), "y" | "yes"))
                };
                ask().unwrap_or(false)
            }
        }
    }
}

fn terminal() -> io::Result<fs::File> {
    fs::OpenOptions::new().read(true).write(true).open("/dev/tty")
}

struct Shared {
    keys: Vec<Held>,
    confirm: Option<Confirm>,
    /// One question at a time.
    asking: Mutex<()>,
    last_used: Mutex<Instant>,
}

impl Shared {
    fn touch(&self) {
        *self.last_used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }
}

#[derive(Clone)]
struct Agent(Arc<Shared>);

#[ssh_agent_lib::async_trait]
impl Protocol for Agent {
    async fn request_identities(&mut self) -> Result<Vec<Identity>, AgentError> {
        self.0.touch();
        Ok(self
            .0
            .keys
            .iter()
            .map(|held| Identity {
                credential: PublicCredential::Key(held.public.clone()),
                comment: held.comment.clone(),
            })
            .collect())
    }

    async fn sign(&mut self, request: SignRequest) -> Result<Signature, AgentError> {
        let shared = self.0.clone();
        shared.touch();
        // Signing RSA and asking a person both block.
        tokio::task::spawn_blocking(move || {
            let held = shared
                .keys
                .iter()
                .find(|held| held.public == *request.credential.key_data())
                .ok_or(AgentError::Failure)?;
            if let Some(confirm) = &shared.confirm {
                let _one = shared.asking.lock().unwrap_or_else(|e| e.into_inner());
                let fingerprint = held.public.fingerprint(HashAlg::Sha256);
                if !confirm.ask(&format!("Allow a signature with the SSH key {} ({fingerprint})?", held.comment)) {
                    eprintln!("Refused a signature with {}.", held.comment);
                    return Err(AgentError::Failure);
                }
            }
            shared.touch();
            held.sign(&request.data, request.flags)
        })
        .await
        .map_err(AgentError::other)?
    }
}

/// The socket and the folder made for it, removed when the agent stops.
struct Socket {
    path: PathBuf,
    folder: Option<PathBuf>,
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if let Some(folder) = &self.folder {
            let _ = fs::remove_dir(folder);
        }
    }
}

fn private_folder(path: &Path) -> Result<(), String> {
    fs::DirBuilder::new().mode(0o700).create(path).map_err(|e| format!("Could not make {}: {e}", path.display()))
}

/// Binds the socket so that no one else can ever connect: inside a folder only this user can enter, set to
/// 0600, and only then moved where it is wanted.
fn bind(path: Option<&Path>) -> Outcome<(UnixListener, Socket)> {
    let (path, folder) = match path {
        Some(path) => (std::path::absolute(path)?, None),
        None => {
            let base = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
            let folder = base.join(format!("passcloud-{}", std::process::id()));
            private_folder(&folder)?;
            (folder.join("agent.sock"), Some(folder))
        }
    };
    if let Ok(found) = fs::symlink_metadata(&path) {
        if !found.file_type().is_socket() {
            return Err(format!("{} exists and is not a socket.", path.display()).into());
        }
        if UnixStream::connect(&path).is_ok() {
            return Err(format!("An agent is already listening on {}.", path.display()).into());
        }
    }
    let staging = path.parent().ok_or("Name a file for the socket.")?.join(format!(".pc{}", std::process::id()));
    private_folder(&staging)?;
    let bound = (|| -> io::Result<UnixListener> {
        let first = staging.join("s");
        let listener = UnixListener::bind(&first)?;
        fs::set_permissions(&first, fs::Permissions::from_mode(0o600))?;
        fs::rename(&first, &path)?;
        Ok(listener)
    })();
    let _ = fs::remove_file(staging.join("s"));
    let _ = fs::remove_dir(&staging);
    let listener = bound.map_err(|e| {
        if let Some(folder) = &folder {
            let _ = fs::remove_dir(folder);
        }
        format!("Could not listen on {}: {e}", path.display())
    })?;
    listener.set_nonblocking(true)?;
    Ok((listener, Socket { path, folder }))
}

/// Resolves once nothing has asked for anything for that long.
async fn idle_for(shared: &Shared, limit: Option<Duration>) {
    let Some(limit) = limit else { return std::future::pending().await };
    loop {
        let quiet = shared.last_used.lock().unwrap_or_else(|e| e.into_inner()).elapsed();
        // A question still waiting for its answer is not idleness.
        if quiet >= limit && shared.asking.try_lock().is_ok() {
            return;
        }
        tokio::time::sleep(limit.saturating_sub(quiet).max(Duration::from_millis(200))).await;
    }
}

/// Serves until interrupted or idle. The vault is locked as soon as its keys are out.
pub fn run(session: Session, path: Option<&Path>, confirm: bool, idle: Option<Duration>) -> Outcome {
    let confirm = confirm.then(Confirm::find).transpose()?;
    let keys = keys(&session);
    drop(session);
    if keys.is_empty() {
        return Err("The vault has no SSH key to serve.".into());
    }
    let count = keys.len();
    let shared = Arc::new(Shared { keys, confirm, asking: Mutex::new(()), last_used: Mutex::new(Instant::now()) });
    let runtime = tokio::runtime::Builder::new_current_thread().enable_io().enable_time().build()?;
    let served = runtime.block_on(async {
        // Listened for before the socket exists, so that nothing stops the agent without removing it.
        let mut interrupt = signal(SignalKind::interrupt())?;
        let mut terminate = signal(SignalKind::terminate())?;
        let mut hangup = signal(SignalKind::hangup())?;
        let (listener, socket) = bind(path)?;
        let listener = tokio::net::UnixListener::from_std(listener)?;
        let quoted = socket.path.to_string_lossy().replace('\'', r"'\''");
        crate::commands::print(&format!("SSH_AUTH_SOCK='{quoted}'; export SSH_AUTH_SOCK;\n"))?;
        eprintln!("Serving {count} SSH keys. Press Ctrl-C to lock and stop.");
        tokio::select! {
            result = listen(listener, Agent(shared.clone())) => result?,
            () = idle_for(&shared, idle) => eprintln!("Locked after being idle."),
            _ = interrupt.recv() => eprintln!("Locked."),
            _ = terminate.recv() => eprintln!("Locked."),
            _ = hangup.recv() => eprintln!("Locked."),
        }
        Outcome::Ok(())
    });
    // A question still on screen must not keep the agent alive.
    runtime.shutdown_background();
    served
}
