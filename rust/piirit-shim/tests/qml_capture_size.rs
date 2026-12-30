//! Camera page records at most 720p class (long side 1280), 480p class (640) at less data (#331):
//! largest size camera offers within, viewfinder of same shape; camera restarted once to apply.
//! Phone default can be 4K: too big to send, too heavy for small phones to play.
//!
//! Via `QtMultimedia` stubs: stub camera is no `QCamera`, so shim lists no sizes and page leaves
//! camera's own; sizes a phone offers handed to page as camera would.

// Qt harness: see qml_chat_list.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    // `qt_method!` params match dispatcher (`piirit-shim/src/lib.rs`).
    clippy::needless_pass_by_value,
    clippy::arithmetic_side_effects
)]

use qmetaobject::*;
use serde_json::{json, Value};

mod common;

/// Silica's `pageStack`, recorded not performed.
#[derive(QObject, Default)]
struct StackProbe {
    base: qt_base_class!(trait QObject),
    pops: qt_property!(i32; NOTIFY pops_changed),
    pops_changed: qt_signal!(),
    pop: qt_method!(fn(&mut self)),
}

impl StackProbe {
    fn pop(&mut self) {
        self.pops += 1;
        self.pops_changed();
    }
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import 'file://__COMPONENTS__'
    Item {
        Loader { id: loader }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function camera() { return findIn(loader.item, 'camera') }
        function text(size) { return size.width + 'x' + size.height }
        // Asked of camera now: recording, viewfinder, starts so far.
        function asked() {
            var cam = camera()
            return [text(cam.videoRecorder.resolution), text(cam.viewfinder.resolution),
                    cam.starts.split('|').length, cam.running]
        }
        function sizes(list) {
            return list.map(function(pair) { return Qt.size(pair[0], pair[1]) })
        }
        // Many sizes, as a phone with a big sensor (OnePlus 6 class).
        property var many: sizes([[4096, 1940], [3840, 2160], [1920, 1080], [1280, 960],
                                  [1280, 720], [640, 480], [320, 240]])

        function open(url) {
            Settings.mediaQualityConfig.value = 0
            loader.setSource('', {})
            loader.setSource(url, { appActive: true })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.setMode(1)
            return JSON.stringify({ unknown: asked() })
        }
        function offerMany() { loader.item.chooseVideoSize(many); return JSON.stringify(asked()) }
        function modes() {
            loader.item.setMode(0)
            var still = asked()
            loader.item.setMode(1)
            return JSON.stringify({ still: still, video: asked() })
        }
        // Less data: next start picks again, 480p class.
        function worse() {
            Settings.mediaQualityConfig.value = 1
            loader.item.chooseVideoSize(many)
            return JSON.stringify(asked())
        }
        // Lens offering only 640x480 (E4504), balanced.
        function onlyVga() {
            Settings.mediaQualityConfig.value = 0
            loader.item.useCamera('front-0')
            loader.item.chooseVideoSize(sizes([[640, 480]]))
            return JSON.stringify(asked())
        }
        function now() { return JSON.stringify(asked()) }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_video_is_recorded_at_720p_or_less_at_the_largest_size_the_camera_offers() {
    let temp = std::env::temp_dir().join(format!("piirit-capture-size-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("create temp dir");

    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("XDG_CACHE_HOME", &temp);
    }

    piirit_shim::register_qml_types();

    let stack_box = QObjectBox::new(StackProbe::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("pageStack".into(), stack_box.pinned());
    let components =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components");
    let probe = PROBE_QML.replace("__COMPONENTS__", &components.display().to_string());
    engine.load_data(QByteArray::from(probe.as_str()));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut answers: Vec<(&str, String)> = Vec::new();
    let answers_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(answers);
    let url = common::page_url("CapturePage.qml");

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
        ($label:expr, $name:expr $(, $arg:expr)*) => {
            (*answers_ptr).push(($label, call!($name $(, $arg)*)))
        };
    }

    // Restart is a zero timer: each step after the event loop ran it.
    let mut plan = common::Plan::default();
    plan.after(0, move || unsafe {
        record!("open", "open", QString::from(url.as_str()));
        record!("many", "offerMany");
    });
    plan.after(0, move || unsafe {
        record!("many-restarted", "now");
        record!("modes", "modes");
        record!("worse", "worse");
    });
    plan.after(0, move || unsafe {
        record!("worse-restarted", "now");
        record!("vga", "onlyVga");
    });
    plan.after(0, move || unsafe {
        record!("vga-restarted", "now");
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();
    std::fs::remove_dir_all(&temp).ok();

    let parse = |label: &str| -> Value {
        let text = answers
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_else(|err| panic!("{label} ({err}): {text:?}"))
    };
    let context = format!("answers: {answers:?}");

    // Stub start count: open (still), video mode.
    assert_eq!(
        parse("open")["unknown"],
        json!(["-1x-1", "-1x-1", 2, true]),
        "with no sizes known the camera is not left at its own, or restarted. {context}"
    );
    assert_eq!(
        parse("many"),
        json!(["1280x960", "1280x960", 2, true]),
        "with many sizes, the recording is not the largest within a long side of 1280, or the \
         viewfinder not of its shape. {context}"
    );
    assert_eq!(
        parse("many-restarted"),
        json!(["1280x960", "1280x960", 3, true]),
        "the camera is not started again to take the picked size. {context}"
    );
    assert_eq!(
        parse("modes"),
        json!({"still": ["-1x-1", "-1x-1", 4, true], "video": ["1280x960", "1280x960", 5, true]}),
        "photos do not get the camera's own sizes, or back in video mode the size is \
         not asked for again at once. {context}"
    );
    assert_eq!(
        parse("worse"),
        json!(["640x480", "640x480", 5, true]),
        "at less data the recording is not the largest within a long side of 640. {context}"
    );
    assert_eq!(
        parse("worse-restarted")[2],
        json!(6),
        "the camera is not started again for less data. {context}"
    );
    assert_eq!(
        parse("vga"),
        json!(["640x480", "640x480", 6, true]),
        "a camera offering only 640x480 does not record at it. {context}"
    );
    assert_eq!(
        parse("vga-restarted")[2],
        json!(7),
        "the camera is not started again for the other lens. {context}"
    );
}
