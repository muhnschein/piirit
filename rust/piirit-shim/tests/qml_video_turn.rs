//! Video viewer turns picture as file's display matrix says (phone records upright video stored
//! sideways, #363), unless platform's player does it itself (hybris: Nemo's video backend).
//! Stub `VideoOutput` draws nothing: checks turn and box, not picture (phone only).

// Qt harness: see qml_components.rs.
#![allow(unsafe_code, unused_unsafe, clippy::expect_used)]

use std::path::Path;

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        width: 480
        height: 854
        Loader { id: loader; anchors.fill: parent }
        function load(url, file, playerTurns) {
            loader.setSource('', {})
            loader.setSource(url, { fileUrl: file, playerTurns: playerTurns })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function loadPlain(url, file) {
            loader.setSource('', {})
            loader.setSource(url, { fileUrl: file })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function act(name) { loader.item[name](); return 'ok' }
        function flag(name) { return '' + loader.item[name] }
        /// Turn, then box: x, y, width, height before turn.
        function output() {
            var kids = loader.item.data
            for (var i = 0; i < kids.length; i++) {
                var o = kids[i]
                if (o.objectName === 'videoOutput') {
                    return [o.rotation, o.x, o.y, o.width, o.height].join(',')
                }
            }
            return 'missing:videoOutput'
        }
    }
";

/// `gst-droid`'s plugin: Nemo's backend turns by itself where it exists.
const DROID_SINK_PLUGIN: &str = "/usr/lib64/gstreamer-1.0/libgstdroid.so";

#[test]
fn a_video_plays_the_way_its_file_says_up_is() {
    let dir = std::env::temp_dir().join(format!("piirit-video-turn-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    // Space in name: viewer gets encoded file URL, as attachment row hands it on.
    let mut urls = Vec::new();
    for degrees in [0, 90, 180, 270] {
        let clip = dir.join(format!("turn {degrees}.mp4"));
        piirit_video::synth(&clip, (64, 36), 1, 100_000, degrees, false).expect("make a clip");
        urls.push(format!(
            "file://{}",
            clip.to_string_lossy().replace(' ', "%20")
        ));
    }

    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    piirit_shim::register_qml_types();
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));
    let mut call = |name: &str, args: &[QVariant]| -> String {
        QString::from_qvariant(engine.invoke_method(name.into(), args))
            .map(|value| value.to_string())
            .unwrap_or_default()
    };
    let view = || QVariant::from(QString::from(common::component_url("VideoView.qml")));
    let file = |at: usize| QVariant::from(QString::from(urls[at].clone()));

    // Mainline (Qt's own renderer): picture as stored; output turned clockwise, box across
    // screen so turned picture fills it upright.
    let expected = [
        "0,0,0,480,854",
        "90,-187,187,854,480",
        "180,0,0,480,854",
        "270,-187,187,854,480",
    ];
    for (at, expected) in expected.iter().enumerate() {
        assert_eq!(call("load", &[view(), file(at), false.into()]), "ok");
        assert_eq!(
            call("output", &[]),
            "0,0,0,480,854",
            "{}: the platform's poster shows until the player has the file; nothing to turn yet",
            urls[at]
        );
        assert_eq!(call("act", &[QString::from("toggle").into()]), "ok");
        assert_eq!(call("flag", &[QString::from("playing").into()]), "true");
        assert_eq!(
            call("output", &[]),
            *expected,
            "{}: the picture does not stand the way the file says",
            urls[at]
        );
        assert_eq!(call("act", &[QString::from("reset").into()]), "ok");
        assert_eq!(
            call("output", &[]),
            "0,0,0,480,854",
            "{}: file out, the turn stays",
            urls[at]
        );
    }

    // Hybris: platform's player turns by file itself; turning here too would turn it twice.
    for (at, url) in urls.iter().enumerate() {
        assert_eq!(call("load", &[view(), file(at), true.into()]), "ok");
        assert_eq!(call("act", &[QString::from("toggle").into()]), "ok");
        assert_eq!(
            call("output", &[]),
            "0,0,0,480,854",
            "{url}: turned on top of the platform's own turn"
        );
    }

    // Unset: which platform is the phone's own.
    assert_eq!(call("loadPlain", &[view(), file(1)]), "ok");
    assert_eq!(
        call("flag", &[QString::from("playerTurns").into()]),
        Path::new(DROID_SINK_PLUGIN).exists().to_string(),
        "the player's own turn is not told by the platform's droid sink"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
