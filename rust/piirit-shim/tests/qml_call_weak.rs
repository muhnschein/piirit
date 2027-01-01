//! Weak connection on the call screen: said under the name over pictures, under the duration in a
//! voice call, with controls away too; paused camera gets a tile where own picture was.
//!
//! Stub Silica lays nothing out as a phone does: looks are a phone question.

#![allow(clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        // The window's call, as far as its page reads it: connected for a minute.
        QtObject {
            id: phoneCall
            property string state: 'connected'
            property string end_reason: ''
            property string url: ''
            property string peer_name: 'Anna'
            property string peer_avatar: ''
            property real connected_at: Date.now() / 1000 - 60
            property bool has_video: true
            property bool muted: false
            property bool microphone_unavailable: false
            property bool camera: true
            property bool camera_unavailable: false
            property bool camera_paused: false
            property bool weak: false
            property bool rear_camera: false
            property bool local_video: true
            property bool remote_video: true
            property bool local_painted: true
            property bool remote_painted: true
            signal ended(string reason)
            signal video_changed()
        }
        Loader { id: holder; width: 540; height: 960 }
        function named(node, name) {
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = named(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function load(url, ours, theirs) {
            phoneCall.local_video = phoneCall.camera = ours
            phoneCall.remote_video = theirs
            phoneCall.weak = phoneCall.camera_paused = false
            phoneCall.state = 'connected'
            holder.setSource('', {})
            holder.setSource(url, { call: phoneCall })
            return holder.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function weak(yes) { phoneCall.weak = yes; return said() }
        // As the page reports it: camera let go, still wanted.
        function pause(yes) {
            phoneCall.camera_paused = yes
            phoneCall.local_video = phoneCall.local_painted = !yes
            return said()
        }
        function connection(state) { phoneCall.state = state; return said() }
        function said() {
            var line = named(holder.item, 'callLine')
            return line.visible ? named(holder.item, 'callLineText').text : 'nothing'
        }
        function failure() {
            var line = named(holder.item, 'deviceFailure')
            return line.visible ? line.text : 'nothing'
        }
        function theirs(yes) { phoneCall.remote_video = yes; return said() }
        function tap() { named(holder.item, 'callViewShield').clicked(null); return 'ok' }
        // Source and size asked for: own drawing has no size of its own.
        function icon(name) {
            var item = named(holder.item, name)
            var image = item.icon !== undefined ? item.icon : item
            return image.sourceSize.width + 'x' + image.sourceSize.height + ' ' + image.source
        }
        function shows(name) { return '' + named(holder.item, name).visible }
        // Five seconds without a touch.
        function idle() {
            var tuck = named(holder.item, 'tuck')
            if (tuck.running) { tuck.triggered() }
            return 'ok'
        }
        // Good-again line's time runs out.
        function later() {
            var timer = named(holder.item, 'goodAgain')
            if (!timer.running) { return 'not-running' }
            timer.stop()
            timer.triggered()
            return said()
        }
        function statusBelowPicture() {
            var picture = named(holder.item, 'ownPicture')
            return '' + (named(holder.item, 'callStatus').parent.y >= picture.y + picture.height)
        }
        // Line on screen, and clear of what is named.
        function clearOf(name) {
            var line = named(holder.item, 'callLine')
            var item = named(holder.item, name)
            var at = item.mapToItem(holder.item, 0, 0)
            var other = { x: at.x, y: at.y, width: item.width, height: item.height }
            var apart = line.x + line.width <= other.x || line.x >= other.x + other.width
                    || line.y + line.height <= other.y || line.y >= other.y + other.height
            return line.width > 0 && line.x >= 0 && line.x + line.width <= 540 && apart ? 'clear' : 'hidden: '
                    + [line.x, line.y, line.width, line.height, 'under', other.x, other.y, other.width, other.height]
        }
    }
";

const WEAK: &str = "The connection is weak.";
const GOOD: &str = "The connection is good again.";
const PAUSED: &str = "Your camera is paused.";

#[test]
fn a_weak_connection_is_said_on_the_call_screen() {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    piirit_shim::register_qml_types();
    common::register_dbus_enum();
    let engine = common::engine();
    engine.add_import_path(common::stubs_dir().to_string_lossy().into_owned().into());
    engine.load_data(QByteArray::from(PROBE_QML));
    let ask = |name: &str, args: &[QVariant]| -> String {
        let answer = engine.invoke_method(name.into(), args);
        QString::from_qvariant(answer)
            .unwrap_or_default()
            .to_string()
    };
    let word = |value: &str| QVariant::from(QString::from(value));
    let page = word(&common::page_url("CallPage.qml"));

    // Pictures both ways, controls away.
    assert_eq!(ask("load", &[page.clone(), true.into(), true.into()]), "ok");
    ask("idle", &[]);
    assert_eq!(ask("said", &[]), "nothing");
    assert_eq!(ask("shows", &[word("callWho")]), "false");
    assert_eq!(ask("weak", &[true.into()]), WEAK);
    assert_eq!(
        ["callWho", "topShade", "callSwitches", "pausedTile"]
            .map(|name| ask("shows", &[word(name)])),
        ["true", "true", "false", "false"],
        "the line stands alone, or brought the controls back"
    );
    for name in ["cameraSwitch", "pausedIcon"] {
        let icon = ask("icon", &[word(name)]);
        assert!(
            icon.starts_with("64x64 image://piirit/ink?file=")
                && icon.contains("/qml/art/video-call.svg&ink=%23ffffff&"),
            "{name} is not the outlined video call icon, white: {icon}"
        );
    }
    for other in ["callWho", "ownPicture"] {
        assert_eq!(ask("clearOf", &[word(other)]), "clear", "{other}");
    }

    // Camera let go: tile in its place, said in second line.
    assert_eq!(ask("pause", &[true.into()]), format!("{WEAK}\n{PAUSED}"));
    assert_eq!(
        ["pausedTile", "ownPicture", "pictureFlip"].map(|name| ask("shows", &[word(name)])),
        ["true", "true", "false"]
    );
    assert_eq!(ask("clearOf", &[word("ownPicture")]), "clear");
    ask("tap", &[]);
    assert_eq!(ask("shows", &[word("callSwitches")]), "true");
    assert_eq!(ask("failure", &[]), "nothing", "said twice");
    ask("idle", &[]);

    // Back, then good for a few seconds.
    assert_eq!(ask("pause", &[false.into()]), WEAK);
    assert_eq!(ask("shows", &[word("pausedTile")]), "false");
    assert_eq!(ask("weak", &[false.into()]), GOOD);
    assert_eq!(ask("shows", &[word("callWho")]), "true");
    assert_eq!(ask("later", &[]), "nothing");
    assert_eq!(ask("shows", &[word("callWho")]), "false");
    assert_eq!(ask("shows", &[word("topShade")]), "false");

    // Weak again while good is said: weak wins.
    ask("weak", &[true.into()]);
    assert_eq!(ask("weak", &[false.into()]), GOOD);
    assert_eq!(ask("weak", &[true.into()]), WEAK);

    // Lost: tile and line stay beside "Reconnecting…"; not good again.
    let paused = format!("{WEAK}\n{PAUSED}");
    ask("pause", &[true.into()]);
    assert_eq!(ask("connection", &[word("reconnecting")]), paused);
    assert_eq!(
        ["pausedTile", "callStatus"].map(|name| ask("shows", &[word(name)])),
        ["true", "true"]
    );
    assert_eq!(ask("statusBelowPicture", &[]), "true");
    ask("pause", &[false.into()]);
    assert_eq!(ask("weak", &[false.into()]), "nothing");
    assert_eq!(ask("connection", &[word("connected")]), "nothing");
    // Good again, and lost at once.
    ask("weak", &[true.into()]);
    assert_eq!(ask("weak", &[false.into()]), GOOD);
    assert_eq!(ask("connection", &[word("reconnecting")]), "nothing");
    ask("weak", &[true.into()]);
    assert_eq!(ask("connection", &[word("ended")]), "nothing");

    // Voice call: under duration, clear of switches.
    assert_eq!(
        ask("load", &[page.clone(), false.into(), false.into()]),
        "ok"
    );
    assert_eq!(ask("weak", &[true.into()]), WEAK);
    for other in ["callStatus", "callSwitches"] {
        assert_eq!(ask("clearOf", &[word(other)]), "clear", "{other}");
    }

    // Only our camera was on: no pictures left, paused said by switches.
    assert_eq!(ask("load", &[page, true.into(), false.into()]), "ok");
    ask("weak", &[true.into()]);
    assert_eq!(ask("pause", &[true.into()]), WEAK);
    assert_eq!(ask("failure", &[]), PAUSED);
    assert_eq!(ask("shows", &[word("ownPicture")]), "false");
    // Theirs comes meanwhile.
    assert_eq!(ask("theirs", &[true.into()]), format!("{WEAK}\n{PAUSED}"));
    assert_eq!(ask("shows", &[word("pausedTile")]), "true");
}
