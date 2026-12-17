//! Engine profile handed to `libsailfishwebengine` (#406), opened at first web page, not linked.
//!
//! Stand-in libraries built here: `SailfishOS::WebEngine::initialize`, and its NEEDED exporting
//! `QMozEngineSettings::instance()`; each case in own process, found by `LD_LIBRARY_PATH` (read
//! at process start). Proves path, once-only, stale prefs marker, prefs tried after profile, and
//! symbols as declared here. Child has no app name: Qt's `AppDataLocation` is bare
//! `XDG_DATA_HOME`. Real libraries' symbols, storage kept, prefs taken by Gecko: phone only.

#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Set in child: scratch dir; child runs `prepare` and returns.
const CHILD: &str = "PIIRIT_TEST_WEB_PROFILE_CHILD";

const STAND_IN: &str = r#"
    #include <QtCore/QFile>
    #include <QtCore/QStandardPaths>
    #include <QtCore/QString>
    #include <cstdio>
    #include <cstdlib>

    namespace SailfishOS { namespace WebEngine {
    void initialize(const QString &path, bool runEmbedding)
    {
        QString data = QStandardPaths::writableLocation(QStandardPaths::AppDataLocation);
        FILE *log = std::fopen(std::getenv("PIIRIT_STAND_IN_LOG"), "a");
        std::fprintf(log, "%s %d marker:%d\n", path.toUtf8().constData(), runEmbedding ? 1 : 0,
                     QFile::exists(data + QStringLiteral("/__PREFS_WRITTEN__")) ? 1 : 0);
        std::fclose(log);
    }
    } }
"#;

/// Plain `QObject`: no `setPreference`, so each pref reported not set.
const SETTINGS_STAND_IN: &str = r#"
    #include <QtCore/QObject>
    #include <cstdio>
    #include <cstdlib>

    class QMozEngineSettings { public: static QObject *instance(); };
    QObject *QMozEngineSettings::instance()
    {
        FILE *log = std::fopen(std::getenv("PIIRIT_STAND_IN_LOG"), "a");
        std::fprintf(log, "settings\n");
        std::fclose(log);
        static QObject settings;
        return &settings;
    }
"#;

/// Prefs `web_profile.rs` sets, one stderr line each from stand-in.
const PREFS: &[&str] = &[
    "network.http.speculative-parallel-limit",
    "network.predictor.enabled",
    "network.dns.disablePrefetch",
    "network.dns.echconfig.enabled",
];

/// `dir/libsailfishwebengine.so.1`, needing `dir/libqt5embedwidget.so.1`, against Qt shim was
/// built with. Plain `c++`: leak check's `CXX` adds address sanitizer, its runtime can't come in
/// by `dlopen`.
fn build_stand_in(dir: &Path) {
    compile(
        dir,
        "settings",
        SETTINGS_STAND_IN,
        "libqt5embedwidget.so.1",
        &[],
    );
    compile(
        dir,
        "engine",
        STAND_IN,
        "libsailfishwebengine.so.1",
        &[
            format!("-L{}", dir.display()),
            // Kept unused, as real library's (it subclasses `QMozEngineSettings`).
            "-Wl,--no-as-needed".into(),
            "-l:libqt5embedwidget.so.1".into(),
        ],
    );
}

fn compile(dir: &Path, name: &str, code: &str, library: &str, link: &[String]) {
    let source = dir.join(format!("{name}.cpp"));
    std::fs::write(&source, code).expect("stand-in source");
    let headers = env!("PIIRIT_QT_INCLUDE_PATH");
    let mut compile = Command::new("c++");
    compile
        .args(["-shared", "-fPIC", "-std=c++11", "-o"])
        .arg(dir.join(library))
        .arg(&source)
        .arg(format!("-I{headers}"))
        .arg(format!("-I{headers}/QtCore"))
        .args(link);
    let libs = env!("PIIRIT_QT_LIBRARY_PATH");
    if !libs.is_empty() {
        compile.arg(format!("-L{libs}"));
    }
    let output = compile
        .arg("-lQt5Core")
        .output()
        .expect("C++ compiler (shim's build needs one)");
    assert!(
        output.status.success(),
        "stand-in {library} did not build: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Run {
    data: PathBuf,
    calls: String,
    stderr: String,
    _scratch: Scratch,
}

impl Run {
    fn profile(&self) -> PathBuf {
        self.data.join("piirit/piirit/webview")
    }
}

/// Scratch dir, gone when dropped: also when a case fails.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.0));
    }
}

/// Child with `XDG_DATA_HOME` in scratch; `setup` gets that dir first.
fn run(name: &str, with_library: bool, setup: impl FnOnce(&Path)) -> Run {
    let scratch = Scratch(
        std::env::temp_dir().join(format!("piirit-web-profile-{name}-{}", std::process::id())),
    );
    drop(std::fs::remove_dir_all(&scratch.0));
    let data = scratch.0.join("data");
    let libs = scratch.0.join("lib");
    std::fs::create_dir_all(&data).expect("data dir");
    std::fs::create_dir_all(&libs).expect("lib dir");
    if with_library {
        build_stand_in(&libs);
    }
    setup(&data);
    let mut search = vec![libs];
    if let Some(kept) = std::env::var_os("LD_LIBRARY_PATH") {
        search.extend(std::env::split_paths(&kept));
    }
    let log = scratch.0.join("calls");
    let output = Command::new(std::env::current_exe().expect("test binary"))
        .args(["child", "--exact", "--ignored", "--nocapture"])
        .env(CHILD, &scratch.0)
        .env(
            "LD_LIBRARY_PATH",
            std::env::join_paths(search).expect("library path"),
        )
        .env("XDG_DATA_HOME", &data)
        .env("HOME", scratch.0.join("home"))
        .env("PIIRIT_STAND_IN_LOG", &log)
        .output()
        .expect("child would not run");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "child failed: {stderr}");
    Run {
        calls: std::fs::read_to_string(&log).unwrap_or_default(),
        data,
        stderr,
        _scratch: scratch,
    }
}

/// Run by [`run`] only.
#[test]
#[ignore = "child of the other tests"]
fn child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    piirit_shim::prepare_web_engine();
    piirit_shim::prepare_web_engine();
    assert!(piirit_shim::web_engine_prepared());
}

#[test]
fn a_new_profile_is_made_and_handed_over_once_with_the_old_prefs_marker_gone() {
    let run = run("fresh", true, |data| {
        std::fs::write(data.join("__PREFS_WRITTEN__"), "").expect("marker");
    });
    assert_eq!(
        run.calls,
        format!("{} 1 marker:0\nsettings\n", run.profile().display()),
        "engine was not given the data-dir profile exactly once, started, with the tmpfs \
         profile's prefs marker removed first, then its settings. stderr: {}",
        run.stderr
    );
    assert!(run.profile().is_dir(), "profile dir was not made");
    for pref in PREFS {
        assert_eq!(
            run.stderr
                .matches(&format!("piirit: web prefs: {pref} not set\n"))
                .count(),
            1,
            "{pref} not handed to engine settings exactly once: {}",
            run.stderr
        );
    }
}

#[test]
fn a_kept_profile_keeps_its_prefs_marker() {
    let run = run("kept", true, |data| {
        std::fs::create_dir_all(data.join("piirit/piirit/webview")).expect("profile");
        std::fs::write(data.join("__PREFS_WRITTEN__"), "").expect("marker");
    });
    assert_eq!(
        run.calls,
        format!("{} 1 marker:1\nsettings\n", run.profile().display()),
        "a profile kept from last run lost its prefs marker, or was not handed over once. \
         stderr: {}",
        run.stderr
    );
}

#[test]
fn without_the_library_nothing_is_made() {
    let run = run("absent", false, |_| {});
    assert!(
        run.calls.is_empty() && !run.data.join("piirit").exists(),
        "with no libsailfishwebengine a profile was still made or handed over: {}",
        run.calls
    );
    assert!(
        run.stderr
            .contains("web profile: libsailfishwebengine.so.1"),
        "absent library not said: {}",
        run.stderr
    );
    assert!(
        !run.stderr.contains("web prefs"),
        "prefs tried with no engine: {}",
        run.stderr
    );
}
