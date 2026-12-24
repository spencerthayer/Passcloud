use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

use arboard::Clipboard;
use zeroize::Zeroizing;

pub const HELPER: &str = "__clipboard";
pub const CLEAR_SECONDS: u64 = 30;
const READY: &str = "ready";

/// Copies a secret and clears it 30 seconds later, even if this program has quit by then.
///
/// A separate process does it: on Linux the clipboard's contents live in the program that copied them.
/// The secret goes through a pipe, because other programs can read arguments.
pub fn copy(secret: &str) -> Result<(), String> {
    start(secret).map_err(|e| format!("Could not copy: {e}")).and_then(|answer| match answer.trim_end() {
        READY => Ok(()),
        "" => Err("Could not copy: the clipboard helper stopped.".into()),
        problem => Err(problem.to_owned()),
    })
}

fn start(secret: &str) -> io::Result<String> {
    let mut command = Command::new(env::current_exe()?);
    command.arg(HELPER).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // Away from ctrl+c and from the terminal closing.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x8;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
        std::os::windows::process::CommandExt::creation_flags(
            &mut command,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
    }
    let mut helper = command.spawn()?;
    helper.stdin.take().expect("a piped stdin").write_all(secret.as_bytes())?;
    let mut answer = String::new();
    BufReader::new(helper.stdout.take().expect("a piped stdout")).read_line(&mut answer)?;
    Ok(answer)
}

/// The other side of [`copy`].
pub fn helper() -> Result<(), Box<dyn std::error::Error>> {
    let mut secret = Zeroizing::new(String::new());
    io::stdin().read_to_string(&mut secret)?;
    let mut clipboard = match Clipboard::new().and_then(|mut c| set(&mut c, &secret).map(|()| c)) {
        Ok(clipboard) => {
            println!("{READY}");
            clipboard
        }
        Err(_) => {
            println!("There is no clipboard here. Show the password instead.");
            return Ok(());
        }
    };
    thread::sleep(clear_after());
    // Leave anything copied since then alone.
    if clipboard.get_text().map(Zeroizing::new).is_ok_and(|now| *now == *secret) {
        clipboard.clear()?;
    }
    Ok(())
}

/// Copies, asking clipboard history and cloud clipboards to skip it.
fn set(clipboard: &mut Clipboard, secret: &str) -> Result<(), arboard::Error> {
    #[cfg(target_os = "macos")]
    use arboard::SetExtApple;
    #[cfg(all(unix, not(target_os = "macos")))]
    use arboard::SetExtLinux;
    #[cfg(windows)]
    use arboard::SetExtWindows;

    let set = clipboard.set().exclude_from_history();
    #[cfg(windows)]
    let set = set.exclude_from_monitoring().exclude_from_cloud();
    set.text(secret)
}

fn clear_after() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(ms) = env::var("PASSCLOUD_TEST_CLEAR_MS").ok().and_then(|ms| ms.parse().ok()) {
        return Duration::from_millis(ms);
    }
    Duration::from_secs(CLEAR_SECONDS)
}
