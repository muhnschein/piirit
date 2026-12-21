//! Gallery tile asks platform thumbnailer for a video's frame as video (#495).
//!
//! Platform keeps a request's first type: a tile made while its row was a placeholder, given the
//! file before the type, had the video read as picture and stayed grey for the run. Fake core holds
//! `get_messages` so tiles are made as placeholders, then lets the rows in. Stub `Thumbnail`
//! records the type its request was made with (`requestedMime`). Not proved: that a frame shows.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader }
        property QtObject pageStack: QtObject {
            function push(url, properties) { return null }
        }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 2, kind: 'gallery' })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            return null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            return item ? '' + item[property] : 'missing:' + name
        }
        /// Type a tile's thumbnail request was made with; '' none made.
        function readAs(tile) {
            var thumb = findIn(findIn(loader.item, tile), 'tileThumbnail')
            return thumb ? thumb.requestedMime : ''
        }
    }
";

#[test]
fn a_video_tile_filled_in_late_is_still_read_as_a_video() {
    let temp = std::env::temp_dir().join(format!("piirit-tile-type-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let hold = temp.join("hold");
    std::fs::write(&hold, "\"get_messages\"").expect("hold the rows");

    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_FAKE_HOLD", &hold);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut steps: Vec<(&'static str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&'static str, String)> = std::ptr::addr_of_mut!(steps);
    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }

    let page = common::page_url("ChatMediaPage.qml");
    let mut plan = common::Plan::default();
    plan.after_busy(1, move || unsafe {
        record!("load", call!("load", QString::from(page)));
    });
    // Tiles made, rows still placeholders.
    plan.until(1, 30, move |last| unsafe {
        let tile = call!(
            "get",
            QString::from("mediaTile15"),
            QString::from("objectName")
        );
        let done = tile == "mediaTile15";
        if done || last {
            record!("placeholder-tile", tile);
            record!(
                "placeholder-file",
                call!(
                    "get",
                    QString::from("mediaTile15"),
                    QString::from("fileUrl")
                )
            );
        }
        done
    });
    plan.after_busy(1, move || {
        std::fs::remove_file(&hold).expect("let the rows in");
    });
    plan.until(1, 30, move |last| unsafe {
        let read_as = call!("readAs", QString::from("mediaTile15"));
        let done = !read_as.is_empty();
        if done || last {
            record!("video-read-as", read_as);
            record!(
                "video-file",
                call!(
                    "get",
                    QString::from("mediaTile15"),
                    QString::from("fileUrl")
                )
            );
        }
        done
    });
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();

    assert_steps(&steps);
    let _ = std::fs::remove_dir_all(&temp);
}

/// Tile made before its row filled in, then asked for a video frame.
fn assert_steps(steps: &[(&str, String)]) {
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");
    assert_eq!(value("load"), "ok", "the gallery did not load. {context}");
    assert_eq!(
        value("placeholder-tile"),
        "mediaTile15",
        "no tile while the rows were held. {context}"
    );
    assert_eq!(
        value("placeholder-file"),
        "",
        "the tile had its file before the rows were let in: nothing filled in late. {context}"
    );
    assert!(
        value("video-file").ends_with("clip.mp4"),
        "the video's tile never got its file. {context}"
    );
    assert_eq!(
        value("video-read-as"),
        "video/mp4",
        "the thumbnailer was asked to read the video as something else, so it stays grey. \
         {context}"
    );
}
