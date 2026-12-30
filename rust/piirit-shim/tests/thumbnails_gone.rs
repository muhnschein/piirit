//! Platform's thumbnail of a chat file goes when core removes the file, with its message, and with its profile
//! (issue #568).

// Qt harness: see qml_share.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::fs::FileTimes;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use piirit_shim::{Captures, DeltaChatCore};
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        function remove(id) { core.remove_account(parseInt(id, 10)); return 'ok' }
    }
";

/// Thumbnail as platform names it, written under `cache`.
fn thumbnail(cache: &Path, file: &str) -> PathBuf {
    let mut sum = Command::new("sha1sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("sha1sum");
    sum.stdin
        .take()
        .expect("stdin")
        .write_all(file.as_bytes())
        .expect("path written");
    let out = sum.wait_with_output().expect("sum");
    let said = String::from_utf8(out.stdout).expect("sha1sum's line");
    let (sum, _) = said.split_at(40);
    let path = cache
        .join("org.nemomobile/thumbnails")
        .join(sum.split_at(2).0)
        .join(format!("{sum}-480"));
    std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    std::fs::write(&path, "x").expect("thumbnail");
    path
}

#[test]
fn a_thumbnail_goes_with_its_file_and_with_its_profile() {
    let temp = common::temp_tree("thumbnails-gone");
    let cache = temp.join("cache");
    let blobs = temp.join("blobs");
    std::fs::create_dir_all(temp.join("accounts")).expect("accounts dir");
    std::fs::create_dir_all(&blobs).expect("blob dir");
    let kept = blobs.join("kept.pdf");
    let file = std::fs::File::create(&kept).expect("blob");
    let old = SystemTime::now() - Duration::from_secs(2 * 3600);
    file.set_times(FileTimes::new().set_modified(old).set_accessed(old))
        .expect("old file");
    let recent = blobs.join("recent.mp4");
    std::fs::write(&recent, "x").expect("blob");
    let capture = temp.join("cache/piirit/piirit/captures/video.mp4");
    std::fs::create_dir_all(capture.parent().expect("folder")).expect("captures dir");
    std::fs::write(&capture, "x").expect("capture");

    let gone = thumbnail(&cache, "/blobs/gone.mp4");
    let of_recent = thumbnail(&cache, &recent.to_string_lossy());
    let of_capture = thumbnail(&cache, &capture.to_string_lossy());
    let of_profile = thumbnail(&cache, &kept.to_string_lossy());
    let foreign = thumbnail(&cache, "/home/user/Pictures/mine.jpg");

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("XDG_CACHE_HOME", &cache);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1,2");
        std::env::set_var("PIIRIT_FAKE_DELETED_BLOB", "/blobs/gone.mp4");
        std::env::set_var("PIIRIT_FAKE_BLOB_DIR", &blobs);
        // Core still keeps the file it was sent with: new.
        std::env::set_var("PIIRIT_FAKE_SEED_EVENTS", "MsgDeleted");
    }
    Captures::default().discard(QString::from(capture.to_string_lossy().as_ref()));
    assert!(!capture.exists(), "capture not discarded");
    assert!(
        !of_capture.exists(),
        "recording discarded, its thumbnail stayed"
    );

    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut plan = common::Plan::default();
    let (file, new, still) = (gone.clone(), of_recent, of_profile.clone());
    plan.until(1, 20, move |last| {
        if (file.exists() || new.exists()) && !last {
            return false;
        }
        assert!(still.exists(), "a file still there lost its thumbnail");
        // Before profile goes and takes all along.
        assert!(
            !new.exists(),
            "message went, core keeps its new file: thumbnail stayed"
        );
        // SAFETY: engine lives till `exec` returns; Qt thread.
        unsafe {
            (*engine_ptr).invoke_method("remove".into(), &[QVariant::from(QString::from("2"))]);
        }
        true
    });
    let profile = of_profile.clone();
    plan.until(1, 20, move |last| {
        let over = last || !profile.exists();
        if over {
            // SAFETY: as above.
            unsafe { (*engine_ptr).quit() };
        }
        over
    });
    plan.run();
    engine.exec();

    assert!(!gone.exists(), "file went, its thumbnail stayed");
    assert!(!of_profile.exists(), "profile went, its thumbnails stayed");
    assert!(foreign.exists(), "another app's picture lost its thumbnail");
}
