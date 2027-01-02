//! Call comes in over camera page: video being recorded is handed over once page is back, call
//! page left alone (issue #598). No way out while recording or while a picture is written.

#![allow(clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property string picked: ''
        property QtObject pageStack: QtObject {
            property int pops: 0
            property var currentPage: loader.item
            function pop() { pops += 1 }
        }
        property QtObject appWindow: QtObject {
            property bool callBusy: false
            property bool cameraFree: true
        }
        function free(yes) { appWindow.cameraFree = yes === 'yes'; return '' + camera().running }
        function calling(yes) { appWindow.callBusy = yes === 'yes'; return loader.item.errorMessage }
        Loader { id: loader }
        function takesCamera() { return '' + loader.item.takesCamera }
        function load(url) {
            loader.setSource('', {})
            picked = ''
            pageStack.pops = 0
            loader.setSource(url, { appActive: true })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.picked.connect(function (path) { picked = path })
            return 'ok'
        }
        function find(node, name) {
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = kids[i] ? find(kids[i], name) : null
                if (hit) { return hit }
            }
            return null
        }
        function camera() { return find(loader.item, 'camera') }
        function tap(name) { find(loader.item, name).clicked(); return '' + loader.item.recording }
        // Swipe back, cover quick action.
        function swipe() {
            if (loader.item.backNavigation === loader.item.pausesQuickActions) { return 'differ' }
            return loader.item.backNavigation ? 'leaves' : 'held'
        }
        function target() { return '' + camera().videoRecorder.outputLocation }
        function still() { return '' + camera().imageCapture.requested }
        function saved() { camera().imageCapture.saved(); return answer() }
        function failed() { camera().imageCapture.failed(); return answer() }
        // Capture before the last lands, as camerabin says it: under the newest one's id.
        function lateSaved(path) { camera().imageCapture.imageSaved(camera().imageCapture.asked, path); return answer() }
        function nextName() { return '' + find(loader.item, 'captures').new_path('photo', 'jpg') }
        function busy() { camera().imageCapture.busy = true; return 'ok' }
        function answer() { return 'picked=' + picked + ' pops=' + pageStack.pops }
        // Call page pushed: current before this one says it goes.
        function pushed() {
            pageStack.currentPage = null
            free('no')
            var early = state()
            loader.item.status = PageStatus.Deactivating
            var sliding = state()
            loader.item.status = PageStatus.Inactive
            return [early, sliding, state()].join(' ')
        }
        // Call page slides over.
        function covered() {
            loader.item.status = PageStatus.Deactivating
            loader.item.status = PageStatus.Inactive
            return answer()
        }
        // Recorder ends its file.
        function finish() { camera().videoRecorder.finish(); return answer() }
        // Call page slides away.
        function back() {
            loader.item.status = PageStatus.Activating
            loader.item.status = PageStatus.Active
            return answer()
        }
        // Swiped back: page slides out and is destroyed.
        function gone() {
            loader.item.status = PageStatus.Deactivating
            camera().imageCapture.saved()
            loader.setSource('', {})
            return answer()
        }
        // System takes the camera: recorder unavailable, then loading; file later.
        function taken() {
            camera().videoRecorder.recorderStatus = 0
            camera().videoRecorder.recorderState = 0
            var early = answer()
            camera().videoRecorder.recorderStatus = 2
            return early === answer() ? early : 'early ' + answer()
        }
        function quick() { camera().videoRecorder.finishesAtOnce = true; return 'ok' }
        function nameless() { camera().videoRecorder.actualLocation = ''; return 'ok' }
        function fire(name) { find(loader.item, name).triggered(); return answer() }
        function running() { return '' + camera().running }
        function front(active) { loader.item.appActive = active === 'yes'; return running() }
        // Other lens, then video: neither while a picture is written.
        function turned() {
            loader.item.useCamera('front-0')
            loader.item.setMode(1)
            return camera().deviceId === 'front-0' || loader.item.mode === 1 ? 'turned' : 'kept'
        }
        // 0 unloaded, 1 only stopped, 2 on.
        function state() { return '' + camera().cameraState }
        function sliding() { loader.item.status = PageStatus.Deactivating; return state() }
        function counts() { loader.item.countdown = 3; find(loader.item, 'selfTimer').start(); return 'ok' }
        function timer(name) { return '' + find(loader.item, name).running }
        function look() {
            return 'running=' + camera().running + ' filming=' + loader.item.filming
                   + ' said=' + find(loader.item, 'notice').shown
        }
    }
";

const MP4: &[u8] = b"\x00\x00\x00\x1cftypisom\x00\x00\x02\x00isomiso2mp41";

/// Run `test` with probe's functions, `call(name, arguments)`.
fn with_probe(name: &str, test: impl FnOnce(&mut dyn FnMut(&str, &[&str]) -> String)) {
    let temp = common::temp_tree(name);
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    piirit_shim::register_qml_types();
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));
    test(&mut |name, args| {
        let args: Vec<QVariant> = args.iter().map(|a| QString::from(*a).into()).collect();
        QString::from_qvariant(engine.invoke_method(name.into(), &args))
            .map(|value| value.to_string())
            .unwrap_or_default()
    });
}

const NOTHING: &str = "picked= pops=0";

#[test]
fn a_video_waits_for_the_call_page_to_go() {
    with_probe("capture-call", video);
}

#[test]
fn in_a_call_pictures_are_taken_and_videos_are_not() {
    with_probe("capture-in-call", |call| {
        let page = common::page_url("CapturePage.qml");
        assert_eq!(call("load", &[&page]), "ok");
        call("calling", &["yes"]);
        call("tap", &["modeOption1"]);
        assert_eq!(call("tap", &["shutter"]), "false", "call lost its sound");
        assert_eq!(
            call("calling", &["yes"]),
            "Videos cannot be recorded during a call."
        );
        call("tap", &["modeOption0"]);
        call("tap", &["shutter"]);
        let file = call("still", &[]);
        assert_eq!(call("saved", &[]), format!("picked={file} pops=1"));
        assert_eq!(call("takesCamera", &[]), "true", "call keeps its camera");

        // Call comes up while one is recorded: it can be stopped.
        assert_eq!(call("load", &[&page]), "ok");
        call("calling", &["no"]);
        call("tap", &["modeOption1"]);
        assert_eq!(call("tap", &["shutter"]), "true", "not recording");
        call("calling", &["yes"]);
        assert_eq!(call("tap", &["shutter"]), "false", "goes on recording");
    });
}

#[test]
fn the_camera_waits_till_a_call_has_let_it_go() {
    with_probe("capture-waits", |call| {
        call("free", &["no"]);
        let page = common::page_url("CapturePage.qml");
        assert_eq!(call("load", &[&page]), "ok");
        assert_eq!(call("running", &[]), "false", "created");
        call("back", &[]);
        assert_eq!(call("running", &[]), "false", "slid in");
        call("front", &["no"]);
        assert_eq!(call("front", &["yes"]), "false", "app left and back");
        // Quick taps load nothing.
        call("tap", &["modeOption1"]);
        assert_eq!(call("state", &[]), "0", "mode switch takes the camera");
        assert_eq!(call("timer", &["writing"]), "true", "black page, no word");
        call("tap", &["modeOption0"]);
        call("tap", &["shutter"]);
        assert_eq!(call("still", &[]), "", "picture asked of no camera");
        assert_eq!(call("free", &["yes"]), "true", "never started");
        assert_eq!(
            call("timer", &["writing"]),
            "false",
            "busy over the picture"
        );
        // Call needs it back with page up: off for good, not left on black.
        call("counts", &[]);
        call("free", &["no"]);
        assert_eq!(call("state", &[]), "0", "left on");
        assert_eq!(call("timer", &["selfTimer"]), "false", "picture of nothing");
        assert_eq!(call("free", &["yes"]), "true", "not started anew");
        // Not before picture is written.
        call("tap", &["shutter"]);
        assert_eq!(call("free", &["no"]), "true", "picture lost");
        call("failed", &[]);
        assert_eq!(call("state", &[]), "0", "left on after the picture");
        call("free", &["yes"]);
        assert_eq!(call("pushed", &[]), "2 1 0", "slide hitches");
        // Page covered meanwhile: stays off.
        call("covered", &[]);
        call("free", &["yes"]);
        assert_eq!(call("state", &[]), "0", "on under another page");
    });
}

#[test]
fn a_picture_is_not_lost_to_a_quick_way_out() {
    with_probe("capture-still", picture);
}

#[test]
fn a_picture_that_comes_late_is_told_from_the_next_one() {
    with_probe("capture-late", late_picture);
}

fn video(call: &mut dyn FnMut(&str, &[&str]) -> String) {
    let page = common::page_url("CapturePage.qml");

    // Video.
    assert_eq!(call("load", &[&page]), "ok");
    assert_eq!(call("swipe", &[]), "leaves");
    call("tap", &["modeOption1"]);
    assert_eq!(call("tap", &["shutter"]), "true", "not recording");
    assert_eq!(call("swipe", &[]), "held");
    let file = call("target", &[]).replace("file://", "");
    std::fs::write(&file, MP4).expect("write the video");
    assert_eq!(call("covered", &[]), NOTHING);
    assert_eq!(call("running", &[]), "true", "file cut off by camera stop");
    assert_eq!(call("finish", &[]), NOTHING, "call page popped");
    assert_eq!(call("timer", &["stopFallback"]), "false", "still waiting");
    assert_eq!(call("running", &[]), "false", "camera on under call page");
    assert_eq!(call("back", &[]), format!("picked={file} pops=1"));
    // Silica slides a page out only if swipe back is open.
    assert_eq!(call("swipe", &[]), "leaves");

    // Recorder done within `stop`.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["modeOption1"]);
    call("quick", &[]);
    call("tap", &["shutter"]);
    let file = call("target", &[]).replace("file://", "");
    std::fs::write(&file, MP4).expect("write the video");
    assert_eq!(call("covered", &[]), NOTHING);
    assert_eq!(call("timer", &["stopFallback"]), "false", "still waiting");
    assert_eq!(call("back", &[]), format!("picked={file} pops=1"));

    // Recorder answers only as the camera stops; call page stays longer than any timer.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["modeOption1"]);
    call("tap", &["shutter"]);
    let file = call("target", &[]).replace("file://", "");
    std::fs::write(&file, MP4).expect("write the video");
    call("covered", &[]);
    assert_eq!(call("fire", &["stopFallback"]), NOTHING);
    assert_eq!(call("state", &[]), "0", "call can't have the camera");
    assert_eq!(call("timer", &["giveUp"]), "false", "video forgotten later");
    assert_eq!(call("back", &[]), format!("picked={file} pops=1"));

    // Recorder never answers: as with nothing written, below.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["modeOption1"]);
    call("tap", &["shutter"]);
    call("nameless", &[]);
    call("covered", &[]);
    assert_eq!(call("fire", &["stopFallback"]), NOTHING);
    assert_eq!(call("running", &[]), "false", "camera on under call page");
    assert_eq!(call("fire", &["giveUp"]), NOTHING);
    assert_eq!(call("look", &[]), "running=false filming=true said=0");
    assert_eq!(call("back", &[]), NOTHING);
    assert_eq!(call("look", &[]), "running=true filming=false said=1");

    // Recorder wrote nothing: said once back, camera ready for another try.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["modeOption1"]);
    call("tap", &["shutter"]);
    let file = call("target", &[]).replace("file://", "");
    std::fs::write(&file, b"").expect("write an empty video");
    call("covered", &[]);
    call("finish", &[]);
    assert_eq!(call("look", &[]), "running=false filming=true said=0");
    assert_eq!(call("back", &[]), NOTHING);
    assert_eq!(call("look", &[]), "running=true filming=false said=1");

    // Same, call holds the camera as page is back.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["modeOption1"]);
    call("tap", &["shutter"]);
    let file = call("target", &[]).replace("file://", "");
    std::fs::write(&file, b"").expect("write an empty video");
    call("covered", &[]);
    call("finish", &[]);
    call("free", &["no"]);
    call("back", &[]);
    assert_eq!(call("look", &[]), "running=false filming=false said=1");
    assert_eq!(call("free", &["yes"]), "true", "not started after");

    // Recording ended by system, page still up.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["modeOption1"]);
    call("tap", &["shutter"]);
    let file = call("target", &[]).replace("file://", "");
    std::fs::write(&file, MP4).expect("write the video");
    assert_eq!(call("taken", &[]), NOTHING, "file not finished yet");
    assert_eq!(
        call("fire", &["stopFallback"]),
        format!("picked={file} pops=1")
    );
}

/// Names go by the second; retry comes five later.
fn until_named_anew(call: &mut dyn FnMut(&str, &[&str]) -> String, old: &str) {
    while call("nextName", &[]) == old {
        std::thread::yield_now();
    }
}

fn picture(call: &mut dyn FnMut(&str, &[&str]) -> String) {
    let page = common::page_url("CapturePage.qml");

    // Picture written after call page came.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    let file = call("still", &[]);
    call("covered", &[]);
    assert_eq!(call("saved", &[]), NOTHING, "call page popped");
    assert_eq!(call("back", &[]), format!("picked={file} pops=1"));

    // Picture being written: page gone now takes it along (camera shut down with it).
    assert_eq!(call("load", &[&page]), "ok");
    assert_eq!(call("timer", &["takingLimit"]), "false");
    call("tap", &["shutter"]);
    assert_eq!(call("swipe", &[]), "held");
    let file = call("still", &[]);
    assert_eq!(call("saved", &[]), format!("picked={file} pops=1"));
    assert_eq!(call("swipe", &[]), "leaves");
    assert_eq!(call("timer", &["takingLimit"]), "false");

    // Camera stopped or turned while writing drops the picture.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    assert_eq!(call("front", &["no"]), "true", "stopped in background");
    assert_eq!(call("front", &["yes"]), "true");
    assert_eq!(call("turned", &[]), "kept");
    let file = call("still", &[]);
    assert_eq!(call("saved", &[]), format!("picked={file} pops=1"));
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    call("covered", &[]);
    assert_eq!(call("running", &[]), "true", "stopped under call page");

    // Stopped only and started again, it breaks memory on a phone: unloaded out of sight.
    assert_eq!(call("load", &[&page]), "ok");
    call("front", &["no"]);
    assert_eq!(call("state", &[]), "0", "only stopped in background");
    call("front", &["yes"]);
    assert_eq!(call("state", &[]), "2");
    call("covered", &[]);
    assert_eq!(call("state", &[]), "0", "only stopped under call page");
    call("back", &[]);
    assert_eq!(call("state", &[]), "2");
    // Minimised, then call page: stop() on the way would load it.
    call("front", &["no"]);
    assert_eq!(call("sliding", &[]), "0", "loaded in background");
    // Minimised halfway through a swipe back.
    assert_eq!(call("load", &[&page]), "ok");
    assert_eq!(call("sliding", &[]), "1");
    call("front", &["no"]);
    assert_eq!(call("state", &[]), "0", "only stopped halfway");
    call("front", &["yes"]);
    assert_eq!(call("state", &[]), "0", "started while sliding out");
    call("back", &[]);
    assert_eq!(call("state", &[]), "2");
    call("tap", &["shutter"]);
    call("covered", &[]);

    // Camera out of sight goes once nothing is being written.
    call("fire", &["takingLimit"]);
    assert_eq!(call("state", &[]), "0", "runs under call page");
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    call("front", &["no"]);
    call("failed", &[]);
    assert_eq!(call("running", &[]), "false", "runs in background");
    assert_eq!(call("front", &["yes"]), "true");
    assert_eq!(call("turned", &[]), "turned");

    // Not written: free to leave at once.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    assert_eq!(call("failed", &[]), NOTHING);
    assert_eq!(call("swipe", &[]), "leaves");
}

fn late_picture(call: &mut dyn FnMut(&str, &[&str]) -> String) {
    let page = common::page_url("CapturePage.qml");

    // Camera never answers: free after a while; late picture still counts.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    assert_eq!(call("timer", &["takingLimit"]), "true", "reader trapped");
    assert_eq!(call("fire", &["takingLimit"]), NOTHING);
    assert_eq!(call("swipe", &[]), "leaves");
    let file = call("still", &[]);
    assert_eq!(call("saved", &[]), format!("picked={file} pops=1"));

    // Tried again: picture given up is not the new one.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    let old = call("still", &[]);
    call("fire", &["takingLimit"]);
    until_named_anew(call, &old);
    call("tap", &["shutter"]);
    let late = call("lateSaved", &[&old]);
    assert_eq!(late, NOTHING, "old picture taken for new");
    assert_eq!(call("swipe", &[]), "held", "new picture given up");
    let file = call("still", &[]);
    assert_eq!(call("saved", &[]), format!("picked={file} pops=1"));

    // Video instead: late picture neither ends it nor is taken.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    let old = call("still", &[]);
    call("fire", &["takingLimit"]);
    call("tap", &["modeOption1"]);
    call("tap", &["shutter"]);
    assert_eq!(
        call("lateSaved", &[&old]),
        NOTHING,
        "picture ends the video"
    );
    assert_eq!(call("look", &[]), "running=true filming=true said=0");
    assert_eq!(call("timer", &["stopFallback"]), "false", "video ended");

    // Tried again at once after a failure: same name, new picture.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    call("failed", &[]);
    call("tap", &["shutter"]);
    let file = call("still", &[]);
    assert_eq!(call("saved", &[]), format!("picked={file} pops=1"));

    // Second try refused, first still being written: first counts.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    let file = call("still", &[]);
    call("fire", &["takingLimit"]);
    until_named_anew(call, &file);
    call("busy", &[]);
    call("tap", &["shutter"]);
    assert_eq!(call("swipe", &[]), "leaves");
    assert_eq!(call("lateSaved", &[&file]), format!("picked={file} pops=1"));

    // Picture written while page slides out: still theirs, nothing more popped.
    assert_eq!(call("load", &[&page]), "ok");
    call("tap", &["shutter"]);
    let file = call("still", &[]);
    assert_eq!(call("gone", &[]), format!("picked={file} pops=0"));
}
