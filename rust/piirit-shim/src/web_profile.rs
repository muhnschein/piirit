//! Engine profile in Piirit's data dir, kept run to run: webxdc apps' storage (#406).
//!
//! Plugins' default, `CacheLocation`, is sandbox tmpfs: wiped each start. Engine takes first
//! profile it is given, so [`prepare`] runs before any QML importing `Sailfish.WebView` or
//! `Sailfish.WebEngine` compiles. Not at app start: engine init loads Gecko (libxul) at once.
//! `libsailfishwebengine` opened there too, not linked: linked, libxul maps at start (~19 MB).
//! Engine-wide `PREFS` set there as well.

// `cpp!` is FFI: `unsafe`. Allowed here only: docs/BUILDING.md.
#![allow(unsafe_code)]

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use cpp::cpp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pref {
    Bool(bool),
    Int(i32),
}

/// Set with profile, for every web view. Speculative lookups go out before any fetch: CSP never
/// sees them, `X-DNS-Prefetch-Control` misses `about:srcdoc`/`about:blank` frames (#448).
const PREFS: &[(&str, Pref)] = &[
    // `<link rel=preconnect>`, parser's preconnects: 0 = no socket, no lookup.
    ("network.http.speculative-parallel-limit", Pref::Int(0)),
    // Predictor brings own limit (6), ignores one above.
    ("network.predictor.enabled", Pref::Bool(false)),
    // `dns-prefetch`, links' own prefetch, in every frame.
    ("network.dns.disablePrefetch", Pref::Bool(true)),
    // On, preconnect fetches name's HTTPS record before limit applies. Off in 115; pinned.
    ("network.dns.echconfig.enabled", Pref::Bool(false)),
];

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

/// Point engine at `profile_dir`. Before first page with a web view; later calls do nothing.
/// No `libsailfishwebengine` (tests, desktop): nothing, no dir made.
pub fn prepare() {
    if PREPARED.swap(true, Ordering::SeqCst) {
        return;
    }
    initialize();
}

/// Whether `prepare` ran.
#[must_use]
pub fn prepared() -> bool {
    PREPARED.load(Ordering::SeqCst)
}

cpp! {{
    #include <cstdio>
    #include <dlfcn.h>
    #include <QtCore/QFile>
    #include <QtCore/QMetaObject>
    #include <QtCore/QObject>
    #include <QtCore/QStandardPaths>
    #include <QtCore/QString>
    #include <QtCore/QVariant>

    // `SailfishOS::WebEngine::initialize(const QString &, bool)`, libsailfishwebengine 1.x.
    typedef void (*PiiritWebInit)(const QString &, bool);
    // `QMozEngineSettings::instance()`, qtmozembed (libsailfishwebengine's NEEDED).
    typedef QObject *(*PiiritWebSettings)();
}}

fn initialize() {
    // SAFETY: dlopen/dlsym with constant names; handle kept open for process's life.
    let init = cpp!(unsafe [] -> *mut std::ffi::c_void as "void*" {
        // As Qt loads QML plugins; their NEEDED then reuses this copy.
        void *lib = dlopen("libsailfishwebengine.so.1", RTLD_LAZY | RTLD_LOCAL);
        void *init = lib ? dlsym(lib, "_ZN10SailfishOS9WebEngine10initializeERK7QStringb")
                         : nullptr;
        if (!init) {
            std::fprintf(stderr, "piirit: web profile: %s, engine keeps its default\n",
                         dlerror());
        }
        return init;
    });
    if init.is_null() {
        return;
    }
    let Some(dir) = profile_dir() else {
        eprintln!("piirit: web profile: no HOME, engine keeps its default");
        return;
    };
    let Some(text) = dir.to_str() else {
        eprintln!("piirit: web profile: {}: not UTF-8", dir.display());
        return;
    };
    let path = qmetaobject::QString::from(text);
    let fresh = !dir.exists();
    if let Err(err) = std::fs::create_dir_all(&dir) {
        eprintln!("piirit: web profile: {}: {err}", dir.display());
        return;
    }
    // SAFETY: `init` is symbol above, of that signature; `path` lives across call, engine
    // copies it.
    cpp!(unsafe [init as "void*", path as "QString", fresh as "bool"] {
        // Plugin's once-only prefs (pixel ratio, ...) skipped while its marker stands; marker
        // from old tmpfs profile would keep them out of new one. Same lookup as plugin's.
        if (fresh) {
            QFile::remove(QStandardPaths::writableLocation(QStandardPaths::AppDataLocation)
                          + QStringLiteral("/__PREFS_WRITTEN__"));
        }
        // First call wins: plugins' later calls with `CacheLocation` do nothing.
        reinterpret_cast<PiiritWebInit>(init)(path, true);
    });
    set_prefs();
}

/// [`PREFS`] into engine. Before engine runs: settings queue them, apply at its start, before
/// any view loads.
fn set_prefs() {
    // SAFETY: dlopen/dlsym with constant names; library already open (`initialize`), kept open.
    let settings = cpp!(unsafe [] -> *mut std::ffi::c_void as "QObject*" {
        void *lib = dlopen("libsailfishwebengine.so.1", RTLD_LAZY | RTLD_LOCAL | RTLD_NOLOAD);
        void *instance = lib ? dlsym(lib, "_ZN18QMozEngineSettings8instanceEv") : nullptr;
        if (!instance) {
            std::fprintf(stderr, "piirit: web prefs: %s, engine keeps its defaults\n",
                         dlerror());
            return nullptr;
        }
        return reinterpret_cast<PiiritWebSettings>(instance)();
    });
    if settings.is_null() {
        return;
    }
    for (name, value) in PREFS {
        let name = qmetaobject::QString::from(*name);
        let (is_int, value) = match *value {
            Pref::Bool(value) => (false, i32::from(value)),
            Pref::Int(value) => (true, value),
        };
        // SAFETY: `settings` is live global from `instance()`; method looked up by name, as QML.
        cpp!(unsafe [settings as "QObject*", name as "QString", is_int as "bool", value as "int"] {
            QVariant typed = is_int ? QVariant(value) : QVariant(value != 0);
            if (!QMetaObject::invokeMethod(settings, "setPreference", Qt::DirectConnection,
                                           Q_ARG(QString, name), Q_ARG(QVariant, typed))) {
                std::fprintf(stderr, "piirit: web prefs: %s not set\n", qPrintable(name));
            }
        });
    }
}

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

/// None: unreadable. Not taken for empty: next write would drop every app on it. Garbled
/// lines skipped, rest kept.
async fn read_apps(file: &std::path::Path) -> Option<Vec<(u32, u32)>> {
    let bytes = match tokio::fs::read(file).await {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(err) => {
            eprintln!("piirit: web profile: {}: {err}", file.display());
            return None;
        }
    };
    Some(
        String::from_utf8_lossy(&bytes)
            .lines()
            .filter_map(|line| {
                let (account, message) = line.split_once(' ')?;
                Some((account.parse().ok()?, message.parse().ok()?))
            })
            .collect(),
    )
}

/// Whole or not at all: written aside, renamed over.
async fn write_apps(file: &std::path::Path, apps: &[(u32, u32)]) {
    let mut text = String::new();
    for (account, message) in apps {
        // Into a String: can't fail.
        writeln!(text, "{account} {message}").ok();
    }
    let aside = file.with_extension("new");
    let written = async {
        if let Some(dir) = file.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        tokio::fs::write(&aside, text).await?;
        tokio::fs::rename(&aside, file).await
    };
    if let Err(err) = written.await {
        eprintln!("piirit: web profile: {}: {err}", file.display());
    }
}

/// App about to run: its storage is to be swept once message goes.
pub async fn remember(account_id: u32, message_id: u32) {
    let Some(file) = apps_file() else { return };
    let _one = APPS.lock().await;
    let Some(mut apps) = read_apps(&file).await else {
        return;
    };
    if !apps.contains(&(account_id, message_id)) {
        apps.push((account_id, message_id));
        write_apps(&file, &apps).await;
    }
}

/// Host's storage cleared: off the list.
pub async fn forget(host: &str) {
    let Some(file) = apps_file() else { return };
    let _one = APPS.lock().await;
    let Some(apps) = read_apps(&file).await else {
        return;
    };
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
        read_apps(&file).await.unwrap_or_default()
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
        let mut existing = Vec::new();
        if accounts.contains(&account) {
            let mut answered = true;
            // Per call, as transcripts sweep (`transcripts/hub.rs`).
            for some in messages.chunks(500) {
                match rpc
                    .call::<_, Vec<u32>>("get_existing_msg_ids", (account, some))
                    .await
                {
                    Ok(found) => existing.extend(found),
                    Err(_) => answered = false,
                }
            }
            if !answered {
                continue;
            }
        }
        stale.extend(
            messages
                .iter()
                .filter(|message| !existing.contains(message))
                .map(|message| host_of(account, *message)),
        );
    }
    stale
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime")
    }

    #[test]
    fn speculative_lookups_are_off() {
        let pref = |name: &str| {
            PREFS
                .iter()
                .find(|(of, _)| *of == name)
                .map(|(_, value)| *value)
        };
        // No `network.preconnect` in Gecko 115: limit is what stops preconnect's lookup.
        assert_eq!(
            pref("network.http.speculative-parallel-limit"),
            Some(Pref::Int(0))
        );
        assert_eq!(pref("network.predictor.enabled"), Some(Pref::Bool(false)));
        assert_eq!(pref("network.dns.disablePrefetch"), Some(Pref::Bool(true)));
        assert_eq!(
            pref("network.dns.echconfig.enabled"),
            Some(Pref::Bool(false))
        );
    }

    #[test]
    fn the_app_list_survives_a_garbled_line_and_an_unreadable_one_is_left_alone() {
        let data = std::env::temp_dir().join(format!("piirit-web-profile-{}", std::process::id()));
        std::fs::remove_dir_all(&data).ok();
        // SAFETY: only test reading it; nextest gives it own process.
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("XDG_DATA_HOME", &data);
        }
        let file = apps_file().expect("apps file");
        let read = || std::fs::read(&file).unwrap_or_default();
        runtime().block_on(async {
            // No list, no dir: both made.
            remember(1, 5).await;
            remember(2, 7).await;
            remember(1, 5).await;
            assert_eq!(read(), b"1 5\n2 7\n");
            forget("acc1-msg5.localhost").await;
            assert_eq!(read(), b"2 7\n");
            // Garbled line (not UTF-8): skipped, not every app with it.
            std::fs::write(&file, b"2 7\n\xff\n").expect("garble list");
            remember(3, 9).await;
            assert_eq!(read(), b"2 7\n3 9\n");
            // Unreadable (a dir here): left alone, not taken for empty.
            std::fs::remove_file(&file).expect("drop list");
            std::fs::create_dir(&file).expect("dir in its place");
            remember(4, 1).await;
            assert!(file.is_dir(), "an unreadable list was replaced");
        });
        assert!(
            !file.with_extension("new").exists(),
            "write left its aside copy"
        );
        std::fs::remove_dir_all(&data).ok();
    }
}
