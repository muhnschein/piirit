//! Whether a later build can keep whisper.cpp as this one built it (`build_reuse.rs`).

#![allow(clippy::expect_used, clippy::unwrap_used)]

#[path = "../../piirit-video/build_reuse.rs"]
#[allow(dead_code)] // Rest is build.rs's own.
mod reuse;

use std::path::Path;

/// This build's own stamps. `cc`'s environment copy in a command (build.rs, `command`) would
/// show here: every build compiles whisper.cpp again, and phone builds can hang doing it.
#[test]
fn whisper_is_compiled_without_a_copy_of_the_environment() {
    let out = Path::new(env!("OUT_DIR"));
    let mut stamps = 0;
    for entry in std::fs::read_dir(out).unwrap() {
        let Ok(stamp) = std::fs::read_to_string(entry.unwrap().path().join(reuse::STAMP)) else {
            continue;
        };
        stamps += 1;
        let copied: Vec<&str> = stamp.lines().filter(|l| l.starts_with("  env ")).collect();
        assert!(copied.is_empty(), "{copied:?}");
    }
    // Submodule's commit unreadable (tarball): no stamp, built every time.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/whisper.cpp");
    assert_eq!(stamps > 0, reuse::commit(&src).is_some());
}
