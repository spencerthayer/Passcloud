//! One-use LAN transfer. The QR pins a fresh TLS certificate and carries a random claim token.
//! The archive and recovery secret are never in the QR or sent before desktop approval.

use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};

const PREFIX: &str = "passcloud-pair:1:";
const NAME: &str = "passcloud-pair.invalid";
const TTL: Duration = Duration::from_secs(120);
const MAX_BACKUP: usize = 64 * 1024 * 1024;
const TOKEN: usize = 32;

fn local_ip(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local() || cfg!(test) && ip.is_loopback()
}

// Ring is the backend rcgen already uses. This one-use LAN link pins its own certificate.
#[allow(deprecated)]
fn provider() -> std::sync::Arc<rustls::crypto::CryptoProvider> {
    std::sync::Arc::new(rustls::crypto::ring::default_provider())
}

// A peer cannot extend the lifetime by dribbling data through a series of reads.
struct Wire(TcpStream, Instant);

impl Wire {
    fn left(&self) -> std::io::Result<Duration> {
        self.1
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, "Pairing expired"))
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.set_read_timeout(Some(self.left()?))?;
        self.0.read(buf)
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.set_write_timeout(Some(self.left()?))?;
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

#[cfg(any(target_os = "ios", test))]
fn download(qr: &str) -> Result<(String, Option<passcloud_core::RecoverySecret>), String> {
    use rustls::{
        ClientConfig, ClientConnection, RootCertStore, StreamOwned,
        pki_types::{CertificateDer, ServerName},
    };
    use std::sync::Arc;
    use zeroize::Zeroizing;

    let invalid = || "Scan the pairing QR shown by Passcloud on your Mac.".to_owned();
    let failed = |_| "Pairing connection closed. Check the local network and start a new pairing.".to_owned();
    let qr = qr.strip_prefix(PREFIX).filter(|s| s.len() <= 1600).ok_or_else(invalid)?;
    let mut parts = qr.splitn(3, '/');
    let addr: std::net::SocketAddrV4 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .filter(|a: &std::net::SocketAddrV4| local_ip(*a.ip()) && a.port() != 0)
        .ok_or_else(invalid)?;
    let token =
        Zeroizing::new(parts.next().and_then(|s| B64.decode(s).ok()).filter(|s| s.len() == TOKEN).ok_or_else(invalid)?);
    let cert = CertificateDer::from(parts.next().and_then(|s| B64.decode(s).ok()).ok_or_else(invalid)?);
    let mut roots = RootCertStore::empty();
    roots.add(cert).map_err(|_| invalid())?;
    let config = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let conn = ClientConnection::new(Arc::new(config), ServerName::try_from(NAME).unwrap()).map_err(|_| invalid())?;
    let sock = TcpStream::connect_timeout(&addr.into(), Duration::from_secs(8)).map_err(failed)?;
    let mut stream = StreamOwned::new(conn, Wire(sock, Instant::now() + TTL));
    stream.write_all(&token).map_err(failed)?;
    stream.flush().map_err(failed)?;
    let mut sizes = [0u8; 5];
    stream.read_exact(&mut sizes).map_err(failed)?;
    let len = u32::from_be_bytes(sizes[..4].try_into().unwrap()) as usize;
    if len == 0 || len > MAX_BACKUP || sizes[4] > 100 {
        return Err("The Mac sent an invalid vault transfer.".into());
    }
    let mut secret = Zeroizing::new(vec![0; usize::from(sizes[4])]);
    stream.read_exact(&mut secret).map_err(failed)?;
    let secret = if secret.is_empty() {
        None
    } else {
        Some(
            passcloud_core::RecoverySecret::parse(std::str::from_utf8(&secret).map_err(|_| invalid())?)
                .map_err(|e| e.to_string())?,
        )
    };
    let mut backup = vec![0; len];
    stream.read_exact(&mut backup).map_err(failed)?;
    Ok((String::from_utf8(backup).map_err(|_| invalid())?, secret))
}

#[cfg(target_os = "ios")]
static RECEIVING: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(target_os = "ios")]
#[tauri::command]
pub(crate) fn cancel_receive_pairing(app: tauri::AppHandle) {
    let _app = crate::locked(&app);
    RECEIVING.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(target_os = "ios")]
#[tauri::command(async)]
pub(crate) fn receive_pairing(app: tauri::AppHandle, window: tauri::WebviewWindow, qr: String) -> Result<(), String> {
    use std::sync::atomic::Ordering::Relaxed;
    use tauri::Emitter;
    let qr = zeroize::Zeroizing::new(qr);
    let attempt = {
        let app = crate::locked(&app);
        if window.label() != crate::MAIN || !app.can_pair_from_mac() {
            return Err("Return to first-run setup to pair with a Mac.".into());
        }
        RECEIVING.fetch_add(1, Relaxed).wrapping_add(1)
    };
    let (backup, secret) = download(&qr)?;
    {
        let mut app = crate::locked(&app);
        if RECEIVING.load(Relaxed) != attempt {
            return Err("Pairing was cancelled.".into());
        }
        app.receive_pairing(backup, secret)?;
    }
    let _ = app.emit(crate::CHANGED, ());
    Ok(())
}

#[cfg(target_os = "macos")]
pub mod desktop {
    use super::*;
    use passcloud_app::Code;
    use passcloud_core::{Id, RecoverySecret};
    use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivatePkcs8KeyDer};
    use std::{
        net::{TcpListener, UdpSocket},
        sync::{Arc, Mutex, mpsc},
        thread,
    };
    use subtle::ConstantTimeEq;
    use tauri::{AppHandle, State, WebviewWindow};
    use zeroize::Zeroizing;

    type Payload = (String, Option<RecoverySecret>);

    #[derive(Default)]
    pub struct Pairing(Mutex<Option<Offer>>);

    struct Offer {
        vault: Id,
        until: Instant,
        events: mpsc::Receiver<&'static str>,
        status: &'static str,
        approval: Option<mpsc::SyncSender<Payload>>,
    }

    fn listener(
        until: Instant,
        listener: TcpListener,
        tls: Arc<ServerConfig>,
        token: Zeroizing<[u8; TOKEN]>,
        events: &mpsc::Sender<&'static str>,
        approval: mpsc::Receiver<Payload>,
    ) -> std::io::Result<()> {
        listener.set_nonblocking(true)?;
        loop {
            if Instant::now() >= until {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            // Before a client claims the offer, a disconnected UI is a cancellation.
            if matches!(approval.try_recv(), Err(mpsc::TryRecvError::Disconnected)) {
                return Ok(());
            }
            let socket = match listener.accept() {
                Ok((sock, peer)) if matches!(peer.ip(), std::net::IpAddr::V4(ip) if local_ip(ip)) => sock,
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(40));
                    continue;
                }
                Err(e) => return Err(e),
            };
            socket.set_nonblocking(false)?;
            let conn = ServerConnection::new(tls.clone()).map_err(std::io::Error::other)?;
            let mut stream = StreamOwned::new(conn, Wire(socket, until.min(Instant::now() + Duration::from_secs(3))));
            let mut claimed = Zeroizing::new([0; TOKEN]);
            if stream.read_exact(claimed.as_mut()).is_err() || !bool::from(claimed.ct_eq(token.as_ref())) {
                continue;
            }
            events.send("approve").map_err(std::io::Error::other)?;
            let (backup, secret) = approval
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .map_err(std::io::Error::other)?;
            stream.sock.1 = until;
            let secret = secret.as_ref().map(RecoverySecret::reveal).unwrap_or_default();
            stream.write_all(&(backup.len() as u32).to_be_bytes())?;
            stream.write_all(&[secret.len() as u8])?;
            stream.write_all(secret.as_bytes())?;
            stream.write_all(backup.as_bytes())?;
            stream.flush()?;
            let _ = events.send("sent");
            return Ok(());
        }
    }

    fn serve(ip: Ipv4Addr, until: Instant) -> Result<(String, OfferIo), String> {
        let error = |e: std::io::Error| e.to_string();
        let sock = TcpListener::bind((ip, 0)).map_err(error)?;
        let addr = sock.local_addr().map_err(error)?;
        let rcgen::CertifiedKey { cert, signing_key } =
            rcgen::generate_simple_self_signed(vec![NAME.into()]).map_err(|e| e.to_string())?;
        let tls = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(vec![cert.der().clone()], PrivatePkcs8KeyDer::from(signing_key.serialize_der()).into())
            .map_err(|e| e.to_string())?;
        let mut token = Zeroizing::new([0u8; TOKEN]);
        getrandom::fill(token.as_mut()).map_err(|e| e.to_string())?;
        let text = format!(
            "{PREFIX}{addr}/{}/{}",
            Zeroizing::new(B64.encode(token.as_ref())).as_str(),
            B64.encode(cert.der())
        );
        let (event_tx, events) = mpsc::channel();
        let (approve, approve_rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            if listener(until, sock, Arc::new(tls), token, &event_tx, approve_rx).is_err() {
                let _ = event_tx.send("closed");
            }
        });
        Ok((text, (events, approve)))
    }
    type OfferIo = (mpsc::Receiver<&'static str>, mpsc::SyncSender<Payload>);

    fn main(window: &WebviewWindow) -> Result<(), String> {
        if window.label() == crate::MAIN { Ok(()) } else { Err("Open Passcloud’s main window to pair.".into()) }
    }

    #[tauri::command]
    pub fn start_pairing(
        app: AppHandle,
        window: WebviewWindow,
        pairing: State<Pairing>,
    ) -> Result<(Code, bool), String> {
        main(&window)?;
        let (vault, high) = crate::locked(&app).pairing_vault().ok_or("Unlock the vault to pair.")?;
        let local = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| {
            // Select the default interface without transmitting a packet.
            s.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
            s.local_addr()
        });
        let ip = match local {
            Ok(std::net::SocketAddr::V4(addr)) if local_ip(*addr.ip()) => *addr.ip(),
            _ => return Err("Connect the Mac to the same local Wi-Fi network as your iPhone.".into()),
        };
        let until = Instant::now() + TTL;
        let (text, (events, approve)) = serve(ip, until)?;
        let text = Zeroizing::new(text);
        let code = Code::qr(&text).ok_or("Could not draw the pairing QR.")?;
        *pairing.0.lock().unwrap() = Some(Offer { vault, until, events, status: "waiting", approval: Some(approve) });
        Ok((code, high))
    }

    #[tauri::command]
    pub fn pairing_status(
        app: AppHandle,
        window: WebviewWindow,
        pairing: State<Pairing>,
    ) -> Result<&'static str, String> {
        main(&window)?;
        let active = crate::locked(&app).pairing_vault().map(|(id, _)| id);
        let mut slot = pairing.0.lock().unwrap();
        let Some(offer) = slot.as_mut() else {
            return Ok("closed");
        };
        if active.as_ref() != Some(&offer.vault) || Instant::now() >= offer.until {
            *slot = None;
            return Ok("closed");
        }
        for event in offer.events.try_iter() {
            offer.status = event;
        }
        Ok(offer.status)
    }

    #[tauri::command(async)]
    pub fn approve_pairing(
        app: AppHandle,
        window: WebviewWindow,
        pairing: State<Pairing>,
        secret: String,
    ) -> Result<(), String> {
        main(&window)?;
        let secret = Zeroizing::new(secret);
        let mut app = crate::locked(&app);
        let mut slot = pairing.0.lock().unwrap();
        let offer = slot
            .as_mut()
            .filter(|offer| offer.status == "approve" && offer.approval.is_some() && Instant::now() < offer.until)
            .ok_or("No phone is waiting for approval.")?;
        let payload = app.pairing_export(&offer.vault, &secret)?;
        if payload.0.len() > MAX_BACKUP {
            return Err("This vault is too large for QR pairing. Restore a backup file instead.".into());
        }
        offer.approval.take().unwrap().send(payload).map_err(|_| "Pairing expired. Start again.".into())
    }

    #[tauri::command]
    pub fn cancel_pairing(window: WebviewWindow, pairing: State<Pairing>) -> Result<(), String> {
        main(&window)?;
        *pairing.0.lock().unwrap() = None;
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn paired_tls_waits_for_approval_and_only_transfers_once() {
            let (qr, (events, approve)) = serve(Ipv4Addr::LOCALHOST, Instant::now() + Duration::from_secs(5)).unwrap();
            let phone = thread::spawn({
                let qr = qr.clone();
                move || download(&qr).unwrap()
            });
            assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), "approve");
            assert!(!phone.is_finished());
            let secret = RecoverySecret::generate();
            let plaintext = secret.reveal();
            assert!(!qr.contains(plaintext.as_str()));
            approve.send(("fixture backup".into(), Some(secret))).unwrap();
            let (backup, recovered) = phone.join().unwrap();
            assert_eq!(backup, "fixture backup");
            assert_eq!(recovered.unwrap().reveal(), plaintext);
            assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), "sent");
            assert!(download(&qr).is_err());
        }

        #[test]
        fn pair_is_cancelled_before_approval() {
            let (qr, (events, approve)) = serve(Ipv4Addr::LOCALHOST, Instant::now() + Duration::from_secs(5)).unwrap();
            let phone = thread::spawn(move || download(&qr).is_err());
            assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), "approve");
            drop(approve);
            assert!(phone.join().unwrap());
        }
    }
}
