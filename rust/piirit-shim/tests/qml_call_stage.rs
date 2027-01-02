//! Call going on with its page not up (`CallStage.qml`): line atop pages in a voice call, their
//! picture small over them in a video call, media moved and never loaded again, ear shield.
//! Stand-in call and call center. How it feels and draws is a phone question.

#![allow(clippy::expect_used)]

use qmetaobject::*;

mod common;
use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        width: 540
        height: 960
        property QtObject core: QtObject { function prepare_web_engine() {} }
        QtObject {
            id: phoneCall
            property string state: 'connected'
            property bool sent: false
            property string end_reason: 'remote'
            property string url: 'http://127.0.0.1:1/index.html'
            property string peer_name: 'Anna'
            property real connected_at: Date.now() / 1000 - 252
            property bool muted: false
            property bool microphone_unavailable: false
            property bool camera: false
            property bool weak: false
            property bool local_video: false
            property bool remote_video: false
            property bool local_painted: true
            property bool remote_painted: true
            property string told: ''
            function set_small(small) { told += small + ';' }
            function mute(on) { muted = on }
        }
        QtObject {
            id: sound
            property bool ready: true
            property bool speaker: false
            property bool switching: false
            property bool switchable: true
            function choose(on) { speaker = on }
        }
        Item {
            id: callPage
            property bool holdsMedia: true
            property int status: PageStatus.Active
            property Item mediaSlot: Item { parent: callPage; width: 540; height: 960 }
        }
        Item {
            id: center
            property QtObject call: phoneCall
            property QtObject audio: sound
            property var page: callPage
            property bool pageUp: true
            property bool busy: phoneCall.state !== 'ended'
            property bool inCall: busy && phoneCall.state !== 'ringing'
            property bool cameraLent: false
            property bool endUnseen: false
            property bool atEar: false
            property string asked: ''
            function show() { asked += 'show;' }
            function back() { asked += 'back;' }
        }
        QtObject {
            id: stack
            property bool busy: false
            property QtObject currentPage: QtObject {
                property int orientation: Orientation.Portrait
                property bool orientationTransitionRunning: false
            }
        }
        Item { id: pages; anchors.fill: parent }
        Loader { id: stage; anchors.fill: parent }
        property var view: null
        function named(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = named(kids[i], name)
                if (hit) { return hit }
            }
            return node.item && node.item !== node ? named(node.item, name) : null
        }
        function item(name) { return named(stage.item, name) || named(callPage, name) }
        function load(url) {
            stage.setSource(url, { center: center, stack: stack, below: [pages], appActive: true, lineTime: 0 })
            if (stage.status !== Loader.Ready) { return 'load-failed' }
            view = item('callView')
            return view ? 'ok' : 'no-view'
        }
        function get(name, what) { return '' + item(name)[what] }
        // Name of property on call, center, sound or stage, and its value as JSON.
        function set(whose, name, value) {
            var all = { call: phoneCall, center: center, audio: sound, stage: stage.item,
                        page: callPage, top: stack.currentPage }
            all[whose][name] = JSON.parse(value)
            return 'ok'
        }
        // Page on its way out, then off screen; or back.
        function leave() { center.pageUp = false; return 'ok' }
        function gone() { callPage.holdsMedia = false; callPage.status = PageStatus.Inactive; return 'ok' }
        function back() {
            callPage.holdsMedia = true
            callPage.status = PageStatus.Active
            center.pageUp = true
            return 'ok'
        }
        function turned(orientation) { stack.currentPage.orientation = orientation; return margins() }
        function margins() {
            var at = pages.anchors
            return [at.topMargin, at.rightMargin, at.bottomMargin, at.leftMargin].join(',')
        }
        // Notch: line under it, pages keep clear of it themselves.
        function notch(size) {
            Screen.topCutout = Qt.rect(0, 0, 100, size)
            return item('callLineBar').height + ' ' + margins() + ' ' + stage.item.covered
        }
        // Keyboard is a phone's; words that fit beside buttons.
        function squeezed() {
            item('callLineBar').width = 260
            return '' + (item('callLineStatus').width < item('callLineStatus').implicitWidth
                         && item('callLineName').width > 0)
        }
        function lineTurn() { return '' + item('callLineBar').parent.rotation }
        function line() {
            var bar = item('callLineBar')
            return bar.visible ? item('callLineStatus').text + item('callLineName').text : 'none'
        }
        function picture() {
            var frame = item('callPicture')
            return frame.opacity > 0 && frame.visible ? item('pictureTime').text : 'none'
        }
        // Where media is, how large it is drawn; the same web view all along.
        function media() {
            var at = item('callMedia')
            return (at.parent === callPage.mediaSlot ? 'page' : at.parent === item('callPicture')
                    ? 'small' : 'lost') + ' ' + at.width + 'x' + at.height + ' x' + at.scale
                    + (item('callView') === view ? '' : ' loaded again')
        }
        // Drawn over live picture: by z, then by order.
        function overMedia(name) {
            var kids = item('callPicture').children
            var mine = -1
            var media = -1
            for (var i = 0; i < kids.length; i++) {
                if (kids[i] === item(name)) { mine = i }
                if (kids[i] === item('callMedia')) { media = i }
            }
            var gap = item(name).z - item('callMedia').z
            return '' + (gap > 0 || (gap === 0 && mine > media))
        }
        // What engine draws by, pages turned.
        function engineTurn(orientation) {
            stack.currentPage.orientation = orientation
            return '' + [Qt.PortraitOrientation, Qt.LandscapeOrientation,
                         Qt.InvertedPortraitOrientation, Qt.InvertedLandscapeOrientation]
                        .indexOf(view.orientation)
        }
        // Page fades out, turns, comes back.
        function turning(on) {
            stack.currentPage.orientationTransitionRunning = on
            var all = item('callPicture').parent
            return all.opacity + ' ' + all.enabled + ' ' + picture()
        }
        function turnedLate() {
            var wait = item('turnedLate')
            var said = [wait.interval, wait.repeat, wait.running, item('callPicture').enabled,
                        stage.item.pictureShare].join(' ')
            wait.stop()
            return said + ' ' + picture() + ' ' + item('callPicture').enabled
        }
        // Pages on the move.
        function moving(on) { stack.busy = on; return line() + ' ' + margins() }
        function tap(name) { item(name).clicked(null); return center.asked }
        function told() { var said = phoneCall.told; phoneCall.told = ''; return said }
        function drop(x, y) {
            var frame = item('callPicture')
            frame.held = true
            frame.x = x
            frame.y = y
            frame.held = false
            return 'ok'
        }
        function corner() {
            var frame = item('callPicture')
            return (frame.x > 270 ? 'right' : 'left') + (frame.y > 480 ? ' low' : ' high')
                    + (frame.x >= 0 && frame.y > 0 && frame.x + frame.width <= 540
                       && frame.y + frame.height < 960 ? '' : ' cut')
                    + (Math.min(frame.x, 540 - frame.x - frame.width) === Theme.paddingLarge
                       ? '' : ' loose')
        }
        function atEar() { return '' + center.atEar }
        function ear(near) {
            item('proximity').reading = { near: near }
            return item('proximity').active + ' ' + item('earShield').visible
        }
    }
";

/// Stage before its stand-ins, then `steps`; what they recorded.
fn run(
    name: &str,
    steps: impl FnOnce(&Qml) + 'static,
    later: impl FnOnce(&Qml) + 'static,
) -> Probe {
    let mut probe = Probe::new(name).stubs().load(PROBE_QML);
    probe.after(0, move |qml| {
        qml.record(
            "load",
            call!(qml, "load", common::component_url("CallStage.qml")),
        );
        steps(qml);
    });
    // Moves of a quarter second are over.
    probe.after(1, later);
    probe.run();
    assert_eq!(probe.value("load"), "ok", "{:?}", probe.steps());
    probe
}

/// Records each `(label, function, args)`.
fn ask(qml: &Qml, label: &str, name: &str, args: &[&str]) {
    let args: Vec<QVariant> = args.iter().map(|arg| QString::from(*arg).into()).collect();
    qml.record(label, qml.call(name, &args));
}

fn check(probe: &Probe, expected: &[(&str, &str)]) {
    for (label, value) in expected {
        assert_eq!(probe.value(label), *value, "{label}: {:?}", probe.steps());
    }
}

#[test]
fn a_voice_call_left_is_a_line_that_pages_start_under() {
    let probe = run(
        "call-line",
        |qml| {
            ask(qml, "page-up", "line", &[]);
            ask(qml, "page-up-room", "margins", &[]);
            qml.record("leaving", call!(qml, "moving", true));
            ask(qml, "", "leave", &[]);
            qml.record("on-the-way", call!(qml, "moving", true));
            qml.record("arrived", call!(qml, "moving", false));
            ask(qml, "line", "line", &[]);
            ask(qml, "height", "get", &["callLineBar", "height"]);
            ask(qml, "room", "margins", &[]);
            ask(qml, "no-picture", "picture", &[]);
            qml.record("notch", call!(qml, "notch", 60));
            qml.record("no-notch", call!(qml, "notch", 0));
            for (label, orientation) in [("right", 2), ("bottom", 4), ("left", 8), ("top", 1)] {
                qml.record(label, call!(qml, "turned", orientation));
                ask(qml, &format!("{label}-turn"), "lineTurn", &[]);
            }
            ask(qml, "gone", "gone", &[]);
            ask(qml, "muted", "tap", &["callLineMute"]);
            ask(qml, "mute", "get", &["callLineMute", "on"]);
            ask(qml, "speaker-tap", "tap", &["callLineSpeaker"]);
            ask(qml, "speaker", "get", &["callLineSpeaker", "on"]);
            ask(qml, "tapped", "tap", &["callLineTap"]);
            ask(qml, "strong", "get", &["callLineBars", "visible"]);
            ask(qml, "", "set", &["call", "weak", "true"]);
            ask(qml, "weak", "get", &["callLineBars", "visible"]);
            ask(qml, "", "set", &["call", "state", "\"reconnecting\""]);
            ask(qml, "reconnecting", "line", &[]);
            ask(qml, "narrow", "squeezed", &[]);
            ask(qml, "", "set", &["call", "state", "\"calling\""]);
            ask(qml, "unsent", "line", &[]);
            ask(qml, "", "set", &["call", "sent", "true"]);
            ask(qml, "sent", "line", &[]);
            ask(qml, "", "set", &["call", "state", "\"ringing\""]);
            ask(qml, "ringing", "line", &[]);
            ask(qml, "", "set", &["call", "state", "\"connected\""]);
            ask(qml, "ticks", "get", &["stageClock", "running"]);
            ask(qml, "", "set", &["stage", "appActive", "false"]);
            ask(qml, "ticks-away", "get", &["stageClock", "running"]);
            ask(qml, "", "back", &[]);
            ask(qml, "back", "line", &[]);
            ask(qml, "back-room", "margins", &[]);
            ask(qml, "", "leave", &[]);
            ask(qml, "", "gone", &[]);
            ask(qml, "", "set", &["call", "state", "\"ended\""]);
            ask(qml, "seen-end", "line", &[]);
            ask(qml, "", "set", &["center", "endUnseen", "true"]);
            ask(qml, "ended", "line", &[]);
            ask(qml, "", "set", &["call", "end_reason", "\"failed\""]);
            ask(qml, "failed", "line", &[]);
            ask(qml, "ended-mute", "get", &["callLineMute", "visible"]);
        },
        |_| (),
    );
    check(
        &probe,
        &[
            ("page-up", "none"),
            ("page-up-room", "0,0,0,0"),
            ("leaving", "none 0,0,0,0"),
            ("on-the-way", "none 0,0,0,0"),
            ("arrived", "04:12 · Anna 40,0,0,0"),
            ("line", "04:12 · Anna"),
            ("height", "40"),
            ("room", "40,0,0,0"),
            ("no-picture", "none"),
            ("notch", "100 40,0,0,0 60"),
            ("no-notch", "40 40,0,0,0 0"),
            ("right", "0,40,0,0"),
            ("right-turn", "90"),
            ("bottom", "0,0,40,0"),
            ("bottom-turn", "180"),
            ("left", "0,0,0,40"),
            ("left-turn", "270"),
            ("top", "40,0,0,0"),
            ("mute", "true"),
            ("speaker", "true"),
            ("tapped", "back;"),
            ("strong", "false"),
            ("weak", "true"),
            ("reconnecting", "Reconnecting… · Anna"),
            ("narrow", "true"),
            ("unsent", "Connecting… · Anna"),
            ("sent", "Ringing… · Anna"),
            ("ringing", "none"),
            ("ticks", "true"),
            ("ticks-away", "false"),
            ("back", "none"),
            ("back-room", "0,0,0,0"),
            ("seen-end", "none"),
            ("ended", "Call ended · Anna"),
            ("failed", "Call failed · Anna"),
            ("ended-mute", "false"),
        ],
    );
}

#[test]
fn a_video_call_left_is_a_small_picture_of_the_same_web_view() {
    let probe = run(
        "call-picture",
        |qml| {
            ask(qml, "", "set", &["call", "remote_video", "true"]);
            ask(qml, "page", "media", &[]);
            ask(qml, "page-picture", "picture", &[]);
            ask(qml, "", "told", &[]);
            ask(qml, "", "leave", &[]);
            ask(qml, "leaving", "media", &[]);
            ask(qml, "leaving-line", "line", &[]);
            ask(qml, "", "gone", &[]);
            ask(qml, "small", "media", &[]);
            ask(qml, "picture", "picture", &[]);
            ask(qml, "line", "line", &[]);
            ask(qml, "room", "margins", &[]);
            ask(qml, "told-small", "told", &[]);
            ask(qml, "width", "get", &["callPicture", "width"]);
            ask(qml, "height", "get", &["callPicture", "height"]);
            ask(qml, "shown", "get", &["callViewLoader", "opacity"]);
            ask(qml, "tap", "tap", &["pictureTap"]);
            ask(qml, "painted", "get", &["pictureSpinner", "running"]);
            ask(qml, "", "set", &["call", "remote_painted", "false"]);
            ask(qml, "black", "get", &["pictureSpinner", "running"]);
            ask(qml, "strong", "get", &["pictureBars", "visible"]);
            ask(qml, "", "set", &["call", "weak", "true"]);
            ask(qml, "weak", "get", &["pictureBars", "visible"]);
            // Camera lent to a page: nothing to draw.
            ask(qml, "", "set", &["center", "cameraLent", "true"]);
            ask(qml, "lent", "picture", &[]);
            ask(qml, "lent-tappable", "get", &["callPicture", "enabled"]);
            ask(qml, "lent-line", "line", &[]);
            ask(qml, "", "set", &["center", "cameraLent", "false"]);
            // Both cameras off: line.
            ask(qml, "", "set", &["call", "remote_video", "false"]);
            ask(qml, "off", "picture", &[]);
            ask(qml, "off-line", "line", &[]);
            ask(qml, "off-media", "media", &[]);
            ask(qml, "", "set", &["call", "remote_video", "true"]);
            ask(qml, "start", "corner", &[]);
            qml.call("drop", &[60.0.into(), 700.0.into()]);
        },
        |qml| {
            ask(qml, "dropped", "corner", &[]);
            ask(qml, "", "back", &[]);
            ask(qml, "back", "media", &[]);
            ask(qml, "back-picture", "picture", &[]);
            ask(qml, "told-whole", "told", &[]);
            // Left again: media is frame's last child now.
            ask(qml, "", "leave", &[]);
            ask(qml, "", "gone", &[]);
            for name in ["pictureTime", "pictureSpinner", "pictureBars", "pictureTap"] {
                ask(qml, name, "overMedia", &[name]);
            }
        },
    );
    check(
        &probe,
        &[
            ("page", "page 540x960 x1"),
            ("page-picture", "none"),
            ("leaving", "page 540x960 x1"),
            ("leaving-line", "none"),
            ("small", "small 540x960 x0.3"),
            ("picture", "04:12"),
            ("line", "none"),
            ("room", "0,0,0,0"),
            ("told-small", "true;"),
            ("width", "162"),
            ("height", "216"),
            ("shown", "1"),
            ("tap", "show;"),
            ("painted", "false"),
            ("black", "true"),
            ("strong", "false"),
            ("weak", "true"),
            ("lent", "none"),
            ("lent-tappable", "false"),
            ("lent-line", "04:12 · Anna"),
            ("off", "none"),
            ("off-line", "04:12 · Anna"),
            ("off-media", "small 540x960 x0.3"),
            ("start", "right high"),
            ("dropped", "left low"),
            ("back", "page 540x960 x1"),
            ("back-picture", "none"),
            ("told-whole", "false;"),
            ("pictureTime", "true"),
            ("pictureSpinner", "true"),
            ("pictureBars", "true"),
            ("pictureTap", "true"),
        ],
    );
}

#[test]
fn the_small_picture_waits_for_the_engine_when_pages_turn() {
    let probe = run(
        "call-turn",
        |qml| {
            ask(qml, "", "set", &["call", "remote_video", "true"]);
            ask(qml, "", "leave", &[]);
            ask(qml, "", "gone", &[]);
            for (label, orientation) in [("right", 2), ("bottom", 4), ("left", 8), ("top", 1)] {
                qml.record(label, call!(qml, "engineTurn", orientation));
            }
            ask(qml, "", "turnedLate", &[]);
            qml.record("turning", call!(qml, "turning", true));
            qml.record("turned", call!(qml, "turning", false));
            ask(qml, "turned-late", "turnedLate", &[]);
            qml.record("sideways", call!(qml, "engineTurn", 2));
            // Page came up turned: no transition.
            ask(qml, "sideways-late", "turnedLate", &[]);
            ask(qml, "", "back", &[]);
            qml.record("sideways-page", call!(qml, "engineTurn", 2));
        },
        |_| (),
    );
    check(
        &probe,
        &[
            ("turning", "0 false none"),
            ("turned", "1 true none"),
            ("turned-late", "500 false true false 0 04:12 true"),
            ("sideways-late", "500 false true false 0 04:12 true"),
            ("right", "1"),
            ("bottom", "2"),
            ("left", "3"),
            ("top", "0"),
            ("sideways-page", "0"),
        ],
    );
}

#[test]
fn a_voice_call_at_the_ear_is_shielded_on_any_page() {
    let probe = run(
        "call-ear",
        |qml| {
            qml.record("page", call!(qml, "ear", true));
            ask(qml, "", "leave", &[]);
            ask(qml, "", "gone", &[]);
            qml.record("chat", call!(qml, "ear", true));
            qml.record("far", call!(qml, "ear", false));
            ask(qml, "", "set", &["audio", "speaker", "true"]);
            qml.record("loud", call!(qml, "ear", true));
            ask(qml, "", "set", &["center", "pageUp", "true"]);
            qml.record("loud-page", call!(qml, "ear", true));
            ask(qml, "", "set", &["center", "pageUp", "false"]);
            ask(qml, "", "set", &["audio", "speaker", "false"]);
            ask(qml, "", "set", &["call", "remote_video", "true"]);
            qml.record("video", call!(qml, "ear", true));
            ask(qml, "", "set", &["call", "remote_video", "false"]);
            ask(qml, "", "set", &["call", "camera", "true"]);
            qml.record("camera", call!(qml, "ear", true));
            ask(qml, "", "set", &["call", "camera", "false"]);
            ask(qml, "", "set", &["call", "state", "\"ringing\""]);
            qml.record("ringing", call!(qml, "ear", true));
            // Over at ear: till phone has left it, or app is gone.
            ask(qml, "", "set", &["call", "state", "\"connected\""]);
            qml.record("again", call!(qml, "ear", true));
            ask(qml, "", "set", &["call", "state", "\"ended\""]);
            qml.record("over", call!(qml, "get", "earShield", "visible"));
            qml.record("over-known", call!(qml, "atEar"));
            qml.record("over-left", call!(qml, "ear", false));
            qml.record("over-hand", call!(qml, "ear", true));
            qml.record("over-left-known", call!(qml, "atEar"));
        },
        |_| (),
    );
    check(
        &probe,
        &[
            ("page", "true true"),
            ("chat", "true true"),
            ("far", "true false"),
            ("loud", "false false"),
            ("loud-page", "true true"),
            ("video", "false false"),
            ("camera", "false false"),
            ("ringing", "false false"),
            ("again", "true true"),
            ("over", "true"),
            ("over-known", "true"),
            ("over-left", "false false"),
            ("over-hand", "false false"),
            ("over-left-known", "false"),
        ],
    );
}
