//! Compile C++ of `cpp!` in `src/recorder.rs`, `src/pictures.rs`, `src/mic_watch.rs`,
//! `src/transcripts/download.rs`, `src/video_sizes.rs`, `src/web_profile.rs`, `src/webp.rs`,
//! `src/notification_hints.rs`; link `QtMultimedia`, libpulse, `QtNetwork` they call.
//!
//! As `piirit-app/build.rs`: against Qt qttypes found. Sailfish: target's Qt via
//! `QT_INCLUDE_PATH`, `QT_LIBRARY_PATH`.

fn main() -> Result<(), &'static str> {
    // C++ compiler crate names env it watches, which turns off cargo's rerun-on-any-change. So
    // `cpp!` files listed, else a new block waits for clean build.
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/lib.rs");
    println!("cargo:rerun-if-changed=src/recorder.rs");
    println!("cargo:rerun-if-changed=src/pictures.rs");
    println!("cargo:rerun-if-changed=src/mic_watch.rs");
    println!("cargo:rerun-if-changed=src/notification_hints.rs");
    println!("cargo:rerun-if-changed=src/transcripts.rs");
    println!("cargo:rerun-if-changed=src/transcripts/download.rs");
    println!("cargo:rerun-if-changed=src/video_sizes.rs");
    println!("cargo:rerun-if-changed=src/web_profile.rs");
    println!("cargo:rerun-if-changed=src/webp.rs");
    println!("cargo:rerun-if-env-changed=PIIRIT_WERROR");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_SYSROOT_DIR");
    let Ok(include) = std::env::var("DEP_QT_INCLUDE_PATH") else {
        return Err("qttypes found no Qt; its build script says why above");
    };
    let mut config = cpp_build::Config::new();
    for flag in std::env::var("DEP_QT_COMPILE_FLAGS")
        .unwrap_or_default()
        .split_terminator(';')
    {
        config.flag(flag);
    }
    for dir in pulse_include_dirs() {
        config.include(dir);
    }
    for flag in ["-Wall", "-Wextra"].into_iter().chain(strict()) {
        config.flag(flag);
    }
    config.include(&include).build("src/lib.rs");
    // Same Qt for `tests/web_engine_profile.rs`'s stand-in engine library.
    println!("cargo:rustc-env=PIIRIT_QT_INCLUDE_PATH={include}");

    // QtMultimedia for recorder, video sizes. qttypes doesn't link it; it sits beside Qt libs qttypes found.
    let library_path = std::env::var("DEP_QT_LIBRARY_PATH").unwrap_or_default();
    if !library_path.is_empty() {
        println!("cargo:rustc-link-search=native={library_path}");
    }
    println!("cargo:rustc-env=PIIRIT_QT_LIBRARY_PATH={library_path}");
    println!("cargo:rustc-link-lib=Qt5Multimedia");

    // libpulse (`libpulse.so.0`, Harbour-allowed) for mic watch; by name.
    println!("cargo:rustc-link-lib=pulse");

    // QtNetwork (Harbour-allowed) for speech model download.
    println!("cargo:rustc-link-lib=Qt5Network");
    Ok(())
}

/// `-Werror` where CI and `make` ask for it; SDK's old GCC warns of other things.
fn strict() -> Option<&'static str> {
    (std::env::var("PIIRIT_WERROR").as_deref() == Ok("1")).then_some("-Werror")
}

/// Include dirs for `<pulse/pulseaudio.h>` from pkg-config.
///
/// Empty if none or no pkg-config: compiler's default dirs (`/usr/include`, SDK target) cover it.
fn pulse_include_dirs() -> Vec<String> {
    let pkg_config = std::env::var("PKG_CONFIG").unwrap_or_else(|_| "pkg-config".into());
    let Ok(output) = std::process::Command::new(pkg_config)
        .args(["--cflags-only-I", "libpulse"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .filter_map(|flag| flag.strip_prefix("-I"))
        .map(str::to_owned)
        .collect()
}
