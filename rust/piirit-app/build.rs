//! Export `main()` as dynamic symbol; compile C++ of `cpp!` in src/translations.rs.
//!
//! `main` in `.symtab` only, stripped by rpmbuild. `silica-qt5` booster reads `.dynsym`;
//! Harbour checks it (`ci/harbour-check.sh` 1.7.3).
//!
//! `--dynamic-list`, not `--export-dynamic-symbol` (needs binutils 2.35) or `--export-dynamic`
//! (exports every symbol).

fn main() -> Result<(), &'static str> {
    let list = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("main.dynlist");
    println!("cargo:rerun-if-changed={}", list.display());
    // Files with `cpp!`, all of them: else a new block waits for a clean build.
    println!("cargo:rerun-if-changed=src/main.rs");
    println!("cargo:rerun-if-changed=src/translations.rs");
    println!("cargo:rerun-if-env-changed=PIIRIT_WERROR");
    println!(
        "cargo:rustc-link-arg-bins=-Wl,--dynamic-list={}",
        list.display()
    );

    // qttypes links Qt5Widgets always. Unused once qmetaobject drops QApplication.
    // --as-needed drops its DT_NEEDED, else Harbour allowed-libraries check fails. Prunes only
    // libraries no symbol needs, so safe for the rest.
    println!("cargo:rustc-link-arg-bins=-Wl,--as-needed");

    // C++ built against Qt qttypes found (same Qt as all links). Sailfish SDK scratchbox: target's,
    // via spec's QT_INCLUDE_PATH; here: qmake's. As vendored qmetaobject's build.rs.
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
    for flag in ["-Wall", "-Wextra"].into_iter().chain(strict()) {
        config.flag(flag);
    }
    config.include(include).build("src/main.rs");
    Ok(())
}

/// `-Werror` where CI and `make` ask for it; SDK's old GCC warns of other things.
fn strict() -> Option<&'static str> {
    (std::env::var("PIIRIT_WERROR").as_deref() == Ok("1")).then_some("-Werror")
}
