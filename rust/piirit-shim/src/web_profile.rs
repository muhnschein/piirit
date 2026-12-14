//! Engine profile in Piirit's data dir, kept run to run: webxdc apps' storage (#406).
//!
//! Plugins' default, `CacheLocation`, is sandbox tmpfs: wiped each start. Engine takes first
//! profile it is given, so [`prepare`] runs before any QML importing `Sailfish.WebView` or
//! `Sailfish.WebEngine` compiles. Not at app start: engine init loads Gecko (libxul) at once.

// FFI to `cpp/web_profile.cpp`.
#![allow(unsafe_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// Set once [`prepare`] ran; engine keeps first profile anyway.
static PREPARED: AtomicBool = AtomicBool::new(false);

/// `<XDG_DATA_HOME or ~/.local/share>/piirit/piirit/webview`: in sailjail grant, as accounts.
#[must_use]
pub fn profile_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
        })?;
    Some(base.join("piirit/piirit/webview"))
}

/// Point engine at [`profile_dir`]. Before first page with a web view; later calls do nothing.
/// Without engine (feature `sailfish-webengine` off: tests, desktop) nothing else.
pub fn prepare() {
    if PREPARED.swap(true, Ordering::SeqCst) {
        return;
    }
    initialize();
}

/// Whether [`prepare`] ran.
#[must_use]
pub fn prepared() -> bool {
    PREPARED.load(Ordering::SeqCst)
}

#[cfg(feature = "sailfish-webengine")]
fn initialize() {
    use std::os::unix::ffi::OsStrExt;
    extern "C" {
        fn piirit_web_profile(path: *const std::ffi::c_char);
    }
    let Some(dir) = profile_dir() else {
        eprintln!("piirit: web profile: no HOME, engine keeps its default");
        return;
    };
    if let Err(err) = std::fs::create_dir_all(&dir) {
        eprintln!("piirit: web profile: {}: {err}", dir.display());
        return;
    }
    let Ok(path) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
        return;
    };
    // SAFETY: NUL-terminated, lives across call; C++ copies it into a QString.
    unsafe { piirit_web_profile(path.as_ptr()) }
}

#[cfg(not(feature = "sailfish-webengine"))]
fn initialize() {}

/// Apps that may hold storage in profile, `<account> <message>` per line. Beside profile, not in
/// it: engine has no list of what it holds. See [`stale_hosts`].
fn apps_file() -> Option<PathBuf> {
    profile_dir().map(|dir| dir.with_file_name("webxdc-apps"))
}

/// One writer at a time: two apps opening at once.
static APPS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Host app `message_id` of `account_id` is served under; its storage's origin.
#[must_use]
pub fn host_of(account_id: u32, message_id: u32) -> String {
    format!("acc{account_id}-msg{message_id}.localhost")
}

async fn read_apps(file: &std::path::Path) -> Vec<(u32, u32)> {
    let text = tokio::fs::read_to_string(file).await.unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let (account, message) = line.split_once(' ')?;
            Some((account.parse().ok()?, message.parse().ok()?))
        })
        .collect()
}

async fn write_apps(file: &std::path::Path, apps: &[(u32, u32)]) {
    let text: String = apps
        .iter()
        .map(|(account, message)| format!("{account} {message}\n"))
        .collect();
    if let Err(err) = tokio::fs::write(file, text).await {
        eprintln!("piirit: web profile: {}: {err}", file.display());
    }
}

/// App about to run: its storage is to be swept once message goes.
pub async fn remember(account_id: u32, message_id: u32) {
    let Some(file) = apps_file() else { return };
    let _one = APPS.lock().await;
    let mut apps = read_apps(&file).await;
    if !apps.contains(&(account_id, message_id)) {
        apps.push((account_id, message_id));
        write_apps(&file, &apps).await;
    }
}

/// Host's storage cleared: off the list.
pub async fn forget(host: &str) {
    let Some(file) = apps_file() else { return };
    let _one = APPS.lock().await;
    let apps = read_apps(&file).await;
    let kept: Vec<(u32, u32)> = apps
        .iter()
        .copied()
        .filter(|(account, message)| host_of(*account, *message) != host)
        .collect();
    if kept.len() != apps.len() {
        write_apps(&file, &kept).await;
    }
}

/// Hosts of remembered apps whose message or account is gone: their storage is to be cleared,
/// as Android's and Desktop's sweeps. Core unsure (error): kept, asked again next time.
pub async fn stale_hosts(rpc: &deltachat_jsonrpc::RpcClient) -> Vec<String> {
    let Some(file) = apps_file() else {
        return Vec::new();
    };
    let apps = {
        let _one = APPS.lock().await;
        read_apps(&file).await
    };
    if apps.is_empty() {
        return Vec::new();
    }
    let Ok(accounts) = rpc.call_unit::<Vec<u32>>("get_all_account_ids").await else {
        return Vec::new();
    };
    let mut stale = Vec::new();
    let mut asked: Vec<u32> = apps.iter().map(|(account, _)| *account).collect();
    asked.sort_unstable();
    asked.dedup();
    for account in asked {
        let messages: Vec<u32> = apps
            .iter()
            .filter(|(of, _)| *of == account)
            .map(|(_, message)| *message)
            .collect();
        let existing = if accounts.contains(&account) {
            match rpc
                .call::<_, Vec<u32>>("get_existing_msg_ids", (account, &messages))
                .await
            {
                Ok(existing) => existing,
                Err(_) => continue,
            }
        } else {
            Vec::new()
        };
        stale.extend(
            messages
                .iter()
                .filter(|message| !existing.contains(message))
                .map(|message| host_of(account, *message)),
        );
    }
    stale
}
