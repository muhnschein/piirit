//! Camera page: still reported once written, video once recorder done; page pops after either.
//!
//! Via `QtMultimedia` stubs recording asks and answering as backend does: still lands where asked,
//! video finalised after stop and only then has a location. Recorder ignoring stop (a phone's did)
//! is finished by stopping camera.

// Qt harness: see qml_chat_list.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    // `qt_method!` params match dispatcher (`piirit-shim/src/lib.rs`).
    clippy::needless_pass_by_value
)]

use qmetaobject::*;

mod common;

/// Silica's `pageStack`, recorded not performed: page pops itself once it has answered.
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
    Item {
        property string picked: ''
        Loader { id: loader }
        function load(url) {
            loader.setSource('', {})
            picked = ''
            // In front, as the app is when the reader is taking a picture.
            loader.setSource(url, { appActive: true })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.picked.connect(function(path) { picked = path })
            return 'ok'
        }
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
        function running() { return '' + camera().running }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        // A tap on a MouseArea: its clicked() carries the event, and
        // QML refuses to emit it without one.
        function click(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked(null)
            return 'ok'
        }
        // A tap on an IconButton, whose clicked() carries nothing.
        function tap(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return '' + loader.item.mode
        }
        // What the page asked the camera for.
        function requestedStill() { return camera().imageCapture.requested }
        function requestedVideo() { return '' + camera().videoRecorder.outputLocation }
        // The backend's answers.
        function stillsAsked() { return '' + camera().imageCapture.asked }
        function stillWritten() { camera().imageCapture.saved(); return 'ok' }
        function stillFailed() { camera().imageCapture.failed(); return 'ok' }
        function videoFinished() { camera().videoRecorder.finish(); return 'ok' }
        function ignoreStops() { camera().videoRecorder.stopsOnRequest = false; return 'ok' }
        function recorderState() { return '' + camera().videoRecorder.recorderState }
        // What the recorder is told to write, and its refusal in the backend's words.
        function recorderAsks() {
            var recorder = camera().videoRecorder
            return recorder.mediaContainer + '|' + recorder.videoCodec + '|' + recorder.audioCodec
        }
        function recorderError(text) { camera().videoRecorder.error(2, text); return 'ok' }
        // The camera's own error: camerabin reports a missing encoder there, not on the recorder.
        function cameraError(text) { camera().error(1, text); return 'ok' }
        function clearError() { loader.item.errorMessage = ''; return 'ok' }
        function pickedPath() { return picked }
        function shutterIcon() { return loader.item.shutterIcon }
        function leave() { loader.item.status = PageStatus.Deactivating; return 'ok' }
        // The app sent to the background, or the screen turned off, and
        // brought back: Silica leaves the page's status as it was.
        function background(away) { loader.item.appActive = !away; return 'ok' }
        // The phone is turned: the sensor reports it, and the page writes
        // the turn into the next capture.
        function turn(orientation) {
            findIn(loader.item, 'orientationSensor').report(orientation)
            return '' + camera().metaData.orientation
        }
    }
";

/// First bytes of a Matroska file and of an MP4 file, as `GStreamer`'s muxers write them.
const MATROSKA: &[u8] = b"\x1a\x45\xdf\xa3\x01\x00\x00\x00\x00\x00\x00\x23\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\x42\xf3\x81\x08\x42\x82\x88matroska";
const MP4: &[u8] = b"\x00\x00\x00\x1cftypisom\x00\x00\x02\x00isomiso2mp41";

/// Recorder told MP4, H.264, AAC (#331); file that holds something else goes out under that
/// container's name. Recorder's refusal said in app's words, under the settings row (#329).
#[test]
#[allow(clippy::too_many_lines)]
fn a_video_is_asked_for_as_mp4_named_for_what_it_holds_and_a_refusal_is_said_plainly() {
    let temp = std::env::temp_dir().join(format!("piirit-capture-video-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("create temp dir");

    // SAFETY: single thread. Captures under this test's cache dir.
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
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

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
    macro_rules! probe {
        ($label:expr, $name:expr, $property:expr) => {
            record!(
                $label,
                call!("get", QString::from($name), QString::from($property))
            )
        };
    }
    // One recording whose file holds `bytes`: asked path, path reported, then whether the asked
    // name is still there and the reported file is the recording (next one may reuse the name).
    macro_rules! film {
        ($asked:expr, $picked:expr, $left:expr, $held:expr, $bytes:expr) => {
            call!("load", QString::from(common::page_url("CapturePage.qml")));
            call!("tap", QString::from("modeOption1"));
            call!("tap", QString::from("shutter"));
            let asked = call!("requestedVideo");
            let file = asked.trim_start_matches("file://").to_string();
            let written = std::fs::write(&file, $bytes);
            record!(
                $asked,
                written.map_or_else(|err| err.to_string(), |()| asked)
            );
            call!("tap", QString::from("shutter"));
            call!("videoFinished");
            let picked = call!("pickedPath");
            record!($left, std::path::Path::new(&file).exists().to_string());
            record!(
                $held,
                (std::fs::read(&picked).unwrap_or_default() == $bytes).to_string()
            );
            record!($picked, picked);
        };
    }

    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        record!(
            "load",
            call!("load", QString::from(common::page_url("CapturePage.qml")))
        );
        record!("asks", call!("recorderAsks"));
        // Refused record: backend's English is not shown.
        call!("tap", QString::from("modeOption1"));
        call!("tap", QString::from("shutter"));
        probe!("banner-before", "errorBanner", "visible");
        record!(
            "refused",
            call!(
                "recorderError",
                QString::from("Service has not been started")
            )
        );
        probe!("banner", "errorBanner", "visible");
        probe!("banner-text", "errorBanner", "text");
        probe!("banner-y", "errorBanner", "y");
        probe!("row-height", "settingsRow", "height");
        film!(
            "matroska-asked",
            "matroska-picked",
            "matroska-left",
            "matroska-held",
            MATROSKA
        );
        film!("mp4-asked", "mp4-picked", "mp4-left", "mp4-held", MP4);
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");
    let (matroska_asked, matroska_picked) = (value("matroska-asked"), value("matroska-picked"));
    let (mp4_asked, mp4_picked) = (value("mp4-asked"), value("mp4-picked"));
    let matroska_asked = matroska_asked.trim_start_matches("file://").to_string();
    let mp4_asked = mp4_asked.trim_start_matches("file://").to_string();
    let _ = std::fs::remove_dir_all(&temp);

    assert_eq!(
        value("load"),
        "ok",
        "the camera page did not load. {context}"
    );
    assert_eq!(
        value("asks"),
        "video/quicktime, variant=(string)iso|video/x-h264|audio/mpeg, mpegversion=(int)4",
        "the recorder is not told to write MP4 with H.264 and AAC. {context}"
    );
    assert_eq!(
        [value("banner-before"), value("refused"), value("banner")],
        ["false", "ok", "true"],
        "a refused recording is not said. {context}"
    );
    assert_eq!(
        value("banner-text"),
        "The video could not be saved",
        "a refused recording is said in the backend's words. {context}"
    );
    let (banner_y, row_height): (f64, f64) = (
        value("banner-y").parse().unwrap_or(-1.0),
        value("row-height").parse().unwrap_or(0.0),
    );
    assert!(
        row_height > 0.0 && banner_y >= row_height,
        "the banner lies over the settings row at the top. {context}"
    );
    assert!(
        std::path::Path::new(&matroska_asked)
            .extension()
            .is_some_and(|extension| extension == "mp4"),
        "the recording is not asked for under an MP4 name. {context}"
    );
    assert_eq!(
        matroska_picked,
        std::path::Path::new(&matroska_asked)
            .with_extension("mkv")
            .to_string_lossy(),
        "a Matroska recording is reported under a name that is not Matroska's. {context}"
    );
    assert_eq!(
        [value("matroska-left"), value("matroska-held")],
        ["false", "true"],
        "the renamed recording is not the recorded file, or a copy of it. {context}"
    );
    assert_eq!(
        [mp4_picked, value("mp4-left"), value("mp4-held")],
        [mp4_asked, "true".to_string(), "true".to_string()],
        "an MP4 recording does not keep its name. {context}"
    );
}

/// Camera's error while recording (camerabin: asked encoder missing; recorder runs on and writes an
/// empty file): said, recorder stopped, file neither handed on nor kept; next recording goes out.
#[test]
#[allow(clippy::too_many_lines)]
fn a_recording_the_camera_reports_failed_is_said_and_not_handed_on() {
    let temp = std::env::temp_dir().join(format!("piirit-capture-failed-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("create temp dir");

    // SAFETY: single thread. Captures under this test's cache dir.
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
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let stack_ptr = std::ptr::addr_of!(stack_box);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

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
    macro_rules! probe {
        ($label:expr, $name:expr, $property:expr) => {
            record!(
                $label,
                call!("get", QString::from($name), QString::from($property))
            )
        };
    }

    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        record!(
            "load",
            call!("load", QString::from(common::page_url("CapturePage.qml")))
        );
        call!("tap", QString::from("modeOption1"));
        call!("tap", QString::from("shutter"));
        let asked = call!("requestedVideo");
        let file = asked.trim_start_matches("file://").to_string();
        // What the recorder leaves when its encoder is missing.
        let written = std::fs::write(&file, b"");
        record!(
            "failed-asked",
            written.map_or_else(|err| err.to_string(), |()| file.clone())
        );
        probe!("banner-before", "errorBanner", "visible");
        record!(
            "error",
            call!("cameraError", QString::from("x264enc is missing"))
        );
        probe!("banner", "errorBanner", "visible");
        probe!("banner-text", "errorBanner", "text");
        record!("state-after-error", call!("recorderState"));
        call!("videoFinished");
        record!("failed-picked", call!("pickedPath"));
        record!(
            "failed-kept",
            std::path::Path::new(&file).exists().to_string()
        );
        record!(
            "failed-pops",
            (*stack_ptr).pinned().borrow().pops.to_string()
        );
        // Camera error with no recording running: no failed video to tell of.
        call!("clearError");
        call!("cameraError", QString::from("Disconnected"));
        probe!("idle-banner", "errorBanner", "visible");
        // Next recording on the same page: handed on as ever.
        call!("tap", QString::from("shutter"));
        let asked = call!("requestedVideo");
        let file = asked.trim_start_matches("file://").to_string();
        let written = std::fs::write(&file, MP4);
        record!(
            "next-asked",
            written.map_or_else(|err| err.to_string(), |()| file.clone())
        );
        call!("tap", QString::from("shutter"));
        call!("videoFinished");
        record!("next-picked", call!("pickedPath"));
        record!("next-pops", (*stack_ptr).pinned().borrow().pops.to_string());
    });
    plan.after(1, move || unsafe {
        // A still after a failed recording: handed on as ever.
        call!("load", QString::from(common::page_url("CapturePage.qml")));
        call!("tap", QString::from("modeOption1"));
        call!("tap", QString::from("shutter"));
        call!("cameraError", QString::from("x264enc is missing"));
        call!("videoFinished");
        call!("tap", QString::from("modeOption0"));
        call!("tap", QString::from("shutter"));
        record!("still-asked", call!("requestedStill"));
        call!("stillWritten");
        record!("still-picked", call!("pickedPath"));
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");
    let _ = std::fs::remove_dir_all(&temp);

    assert_eq!(
        value("load"),
        "ok",
        "the camera page did not load. {context}"
    );
    assert_eq!(
        [value("banner-before"), value("error"), value("banner")],
        ["false", "ok", "true"],
        "a recording the camera reports failed is not said. {context}"
    );
    assert_eq!(
        value("banner-text"),
        "The video could not be saved",
        "a failed recording is said in other words. {context}"
    );
    assert_eq!(
        value("state-after-error"),
        "0",
        "the recorder runs on after the camera reported it failed. {context}"
    );
    assert_eq!(
        [
            value("failed-picked"),
            value("failed-kept"),
            value("failed-pops")
        ],
        [String::new(), "false".to_string(), "0".to_string()],
        "a failed recording's file is handed on, kept, or the page left. {context}"
    );
    assert_eq!(
        value("idle-banner"),
        "false",
        "a camera error with no recording running is said as a failed video. {context}"
    );
    assert_eq!(
        [value("next-picked"), value("next-pops")],
        [value("next-asked"), "1".to_string()],
        "after a failed recording the next one is not handed on. {context}"
    );
    assert!(
        !value("still-asked").is_empty() && value("still-picked") == value("still-asked"),
        "after a failed recording a still is not handed on. {context}"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_still_and_a_video_are_reported_once_written_and_the_page_leaves() {
    let temp = std::env::temp_dir().join(format!("piirit-capture-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("create temp dir");

    // SAFETY: single thread. Captures under this test's cache dir.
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
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let stack_ptr = std::ptr::addr_of!(stack_box);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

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
    macro_rules! probe {
        ($label:expr, $name:expr, $property:expr) => {
            record!(
                $label,
                call!("get", QString::from($name), QString::from($property))
            )
        };
    }

    let mut plan = common::Plan::default();

    plan.after(1, move || unsafe {
        record!(
            "load",
            call!("load", QString::from(common::page_url("CapturePage.qml")))
        );
        // Page alone on screen: camera runs.
        record!("running", call!("running"));
        probe!("mode", "modeColumn", "enabled");
        record!("still-face", call!("shutterIcon"));
        // Sensor's landscape frame: quarter turn held upright; none on left side, half on right.
        // Stub sensor mounted at 90 degrees, as a phone's back camera.
        record!("turn-upright", call!("turn", 1));
        record!("turn-left", call!("turn", 3));
        record!("turn-right", call!("turn", 4));
        record!("turn-upside-down", call!("turn", 2));
        // Face down: turn unchanged.
        record!("turn-face-down", call!("turn", 6));
        probe!("still-idle", "writing", "running");
        record!("shutter", call!("tap", QString::from("shutter")));
        record!("still-asked", call!("requestedStill"));
        // Spins while still written: Qt 5.6 says so only by signals.
        probe!("still-busy", "writing", "running");
        // Second tap while written: no second still.
        probe!("still-shutter", "shutter", "enabled");
        record!("shutter-again", call!("tap", QString::from("shutter")));
        record!("stills-asked", call!("stillsAsked"));
        // Nothing reported until file on disk.
        record!("still-early", call!("pickedPath"));
        record!("still-written", call!("stillWritten"));
        record!("still-picked", call!("pickedPath"));
        record!(
            "still-pops",
            (*stack_ptr).pinned().borrow().pops.to_string()
        );
        record!("still-stopped", call!("running"));
    });

    plan.after(1, move || unsafe {
        record!(
            "reload",
            call!("load", QString::from(common::page_url("CapturePage.qml")))
        );
        // Failed still: spinner off, shutter takes again.
        record!("fail-shutter", call!("tap", QString::from("shutter")));
        record!("still-failed", call!("stillFailed"));
        probe!("failed-busy", "writing", "running");
        probe!("failed-shutter", "shutter", "enabled");
        // Mode switched from stacked buttons; camera runs after.
        record!("video-mode", call!("tap", QString::from("modeOption1")));
        record!("running-in-video-mode", call!("running"));
        record!("record", call!("tap", QString::from("shutter")));
        // Page shows recorder's state.
        record!("recording", call!("shutterIcon"));
        probe!("time-shown", "recordingIndicator", "visible");
        record!("video-asked", call!("requestedVideo"));
        // No mode switch under recording.
        probe!("mode-locked", "modeColumn", "enabled");
        record!("stop", call!("tap", QString::from("shutter")));
        record!("stopped-state", call!("recorderState"));
        // Stopped is not finished.
        record!("video-early", call!("pickedPath"));
        record!("video-finished", call!("videoFinished"));
        record!("video-picked", call!("pickedPath"));
        record!(
            "video-pops",
            (*stack_ptr).pinned().borrow().pops.to_string()
        );
    });

    plan.after(1, move || unsafe {
        // Recorder ignoring stop: camera stop finishes file.
        record!(
            "reload-stubborn",
            call!("load", QString::from(common::page_url("CapturePage.qml")))
        );
        record!("ignore-stops", call!("ignoreStops"));
        record!("stubborn-mode", call!("tap", QString::from("modeOption1")));
        record!("stubborn-record", call!("tap", QString::from("shutter")));
        record!("stubborn-stop", call!("tap", QString::from("shutter")));
        record!("stubborn-state", call!("recorderState"));
        probe!("stubborn-busy", "writing", "running");
        record!("stubborn-early", call!("pickedPath"));
    });

    plan.after(3, move || unsafe {
        record!("stubborn-picked", call!("pickedPath"));
        record!(
            "stubborn-pops",
            (*stack_ptr).pinned().borrow().pops.to_string()
        );
        // Leaving page stops camera.
        record!(
            "reload-again",
            call!("load", QString::from(common::page_url("CapturePage.qml")))
        );
        record!("before-leaving", call!("running"));
        // Background: camera, sensor stop; back with app.
        record!("away", call!("background", true));
        record!("away-running", call!("running"));
        probe!("away-sensor", "orientationSensor", "active");
        record!("back", call!("background", false));
        record!("back-running", call!("running"));
        probe!("back-sensor", "orientationSensor", "active");
        // Recording goes on in background.
        record!(
            "away-video-mode",
            call!("tap", QString::from("modeOption1"))
        );
        record!("away-record", call!("tap", QString::from("shutter")));
        call!("background", true);
        record!("away-recording", call!("recorderState"));
        record!("away-recording-running", call!("running"));
        call!("background", false);
        record!("back-recording", call!("recorderState"));
        call!("leave");
        record!("after-leaving", call!("running"));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(
        value("load"),
        "ok",
        "the camera page did not load. {context}"
    );
    assert_eq!(
        value("running"),
        "true",
        "the camera is not running on the page that shows it. {context}"
    );
    assert_eq!(
        value("mode"),
        "true",
        "the mode switch is locked. {context}"
    );
    assert_eq!(
        [
            value("turn-upright"),
            value("turn-left"),
            value("turn-right"),
            value("turn-upside-down"),
            value("turn-face-down"),
        ],
        ["90", "0", "180", "270", "270"],
        "the turn written into a capture does not follow the phone. {context}"
    );
    // Asked name exact, extension included: it's what the other end sees the file called.
    let still = value("still-asked");
    assert!(
        still.contains("/captures/photo-") && still.rsplit('.').next() == Some("jpg"),
        "the still was not asked for in the captures directory as a photo: {still:?}. {context}"
    );
    assert_eq!(
        [value("still-idle"), value("still-busy")],
        ["false", "true"],
        "the busy indicator does not show while the still is written. {context}"
    );
    assert_eq!(
        [value("still-shutter"), value("stills-asked")],
        ["false", "1"],
        "a second tap while the still is written asks for another. {context}"
    );
    assert_eq!(
        [value("failed-busy"), value("failed-shutter")],
        ["false", "true"],
        "a failed still leaves the busy indicator on or the shutter off. {context}"
    );
    assert_eq!(
        value("still-early"),
        "",
        "the still was reported before it was written. {context}"
    );
    assert_eq!(
        value("still-picked"),
        still,
        "the still written was not the one reported. {context}"
    );
    assert_eq!(
        value("still-pops"),
        "1",
        "the page did not leave once it had a picture to report. {context}"
    );
    assert_eq!(
        value("still-stopped"),
        "false",
        "the camera kept running after the picture was taken. {context}"
    );

    assert_eq!(
        value("video-mode"),
        "1",
        "the video button did not switch the mode. {context}"
    );
    assert_eq!(
        value("running-in-video-mode"),
        "true",
        "the camera was left stopped after the switch to video. {context}"
    );
    let video = value("video-asked");
    assert!(
        video.starts_with("file://")
            && video.contains("/captures/video-")
            && video.rsplit('.').next() == Some("mp4"),
        "the video was not asked for in the captures directory as a video: {video:?}. {context}"
    );
    assert!(
        value("still-face").ends_with("icon-camera-shutter"),
        "the shutter does not wear the platform's own face for a picture. {context}"
    );
    assert!(
        value("recording").ends_with("icon-camera-video-shutter-off"),
        "the shutter does not show a stop while a video records. {context}"
    );
    assert_eq!(
        value("time-shown"),
        "true",
        "the time does not run while a video records. {context}"
    );
    assert_eq!(
        value("mode-locked"),
        "false",
        "the mode can be switched under a running recording. {context}"
    );
    assert_eq!(
        value("stopped-state"),
        "0",
        "a second tap did not stop the recording. {context}"
    );
    assert_eq!(
        value("video-early"),
        "",
        "the video was reported while the recorder was still finishing it. {context}"
    );
    assert_eq!(
        value("video-picked"),
        video.trim_start_matches("file://"),
        "the video reported is not where the recorder put it. {context}"
    );
    assert_eq!(
        value("video-pops"),
        "2",
        "the page did not leave once it had a video to report. {context}"
    );

    assert_eq!(
        value("stubborn-state"),
        "1",
        "the stub acted on the stop it was told to ignore. {context}"
    );
    assert_eq!(
        value("stubborn-busy"),
        "true",
        "nothing shows that the stop is being waited on. {context}"
    );
    assert_eq!(
        value("stubborn-early"),
        "",
        "a recording the recorder had not finished was reported. {context}"
    );
    assert!(
        value("stubborn-picked").contains("/captures/video-"),
        "a stop the recorder ignored was not made good by stopping the camera. {context}"
    );
    assert_eq!(
        value("stubborn-pops"),
        "3",
        "the page did not leave with the video the camera's stop finished. {context}"
    );
    assert_eq!(value("before-leaving"), "true", "{context}");
    assert_eq!(value("away"), "ok", "{context}");
    assert_eq!(
        value("away-running"),
        "false",
        "the camera kept running with the app in the background. {context}"
    );
    assert_eq!(
        value("away-sensor"),
        "false",
        "the orientation sensor kept running with the app in the background. {context}"
    );
    assert_eq!(
        value("back-running"),
        "true",
        "the camera did not come back with the app. {context}"
    );
    assert_eq!(
        value("back-sensor"),
        "true",
        "the orientation sensor did not come back with the app. {context}"
    );
    assert_eq!(value("away-video-mode"), "1", "{context}");
    assert_eq!(
        [value("away-recording"), value("away-recording-running")],
        ["1", "true"],
        "a video being recorded was stopped when the app went to the background. {context}"
    );
    assert_eq!(
        value("back-recording"),
        "1",
        "a video being recorded did not carry on once the app was back. {context}"
    );
    assert_eq!(
        value("after-leaving"),
        "false",
        "the camera kept running after the page was left. {context}"
    );
}
