//! Video call's lines come back when there is something to say: connection lost (#578), neither
//! camera opens (#328), mic doesn't.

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
            property bool sent: false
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
        function load(url, video) {
            phoneCall.local_video = phoneCall.remote_video = video
            holder.setSource('', {})
            holder.setSource(url, { call: phoneCall })
            return holder.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        // Five seconds without a touch: tuck's timer runs out if it was running.
        function idle() {
            var tuck = named(holder.item, 'tuck')
            if (tuck.running) { tuck.triggered() }
            return 'ok'
        }
        function tap() { named(holder.item, 'callViewShield').clicked(null); return 'ok' }
        function cameraFails(yes) {
            phoneCall.camera_unavailable = yes
            phoneCall.camera = !yes
            return 'ok'
        }
        // Off, not failed.
        function cameraGoes() {
            phoneCall.camera_unavailable = phoneCall.camera = false
            return 'ok'
        }
        function micFails(yes) {
            phoneCall.microphone_unavailable = phoneCall.muted = yes
            return 'ok'
        }
        // Mute, camera switches: `checked|enabled`.
        function deviceSwitches() {
            return ['muteSwitch', 'cameraSwitch'].map(function (name) {
                var one = named(holder.item, name)
                return one.checked + '|' + one.enabled
            }).join(' ')
        }
        // Said, and clear of status, switches.
        function failure() {
            var line = named(holder.item, 'deviceFailure')
            var row = named(holder.item, 'callSwitches')
            var clear = line.y + line.height <= row.y || line.y >= row.y + row.height
            return line.visible && clear ? line.text : 'nothing'
        }
        function leaves() { phoneCall.sent = true; return 'ok' }
        function connection(state) { phoneCall.state = state; return 'ok' }
        function seen() {
            var status = named(holder.item, 'callStatus')
            return status.visible ? status.text : 'nothing'
        }
    }
";

#[test]
fn a_video_call_says_what_went_wrong_over_its_pictures() {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    piirit_shim::register_qml_types();
    common::register_dbus_enum();
    let mut engine = QmlEngine::new();
    engine.add_import_path(common::stubs_dir().to_string_lossy().into_owned().into());
    engine.load_data(QByteArray::from(PROBE_QML));
    let mut ask = |name: &str, args: &[QVariant]| -> String {
        let answer = engine.invoke_method(name.into(), args);
        QString::from_qvariant(answer)
            .unwrap_or_default()
            .to_string()
    };
    let word = |value: &str| QVariant::from(QString::from(value));
    let page = word(&common::page_url("CallPage.qml"));

    for video in [false, true] {
        ask("connection", &[word("connected")]);
        assert_eq!(ask("load", &[page.clone(), video.into()]), "ok");
        ask("idle", &[]);
        ask("connection", &[word("reconnecting")]);
        assert_eq!(ask("seen", &[]), "Reconnecting…", "video: {video}");
        // Nor put away by a tap, nor by time.
        ask("tap", &[]);
        ask("idle", &[]);
        assert_eq!(ask("seen", &[]), "Reconnecting…", "video: {video}");
    }
    // Ringing there only once call is out of the phone.
    ask("connection", &[word("calling")]);
    assert_eq!(ask("seen", &[]), "Connecting…");
    ask("leaves", &[]);
    assert_eq!(ask("seen", &[]), "Ringing…");
    // Back: time puts them away again.
    ask("connection", &[word("connected")]);
    ask("idle", &[]);
    ask("connection", &[word("connected")]);
    assert_eq!(ask("failure", &[]), "nothing");
    ask("cameraFails", &[true.into()]);
    assert_eq!(ask("failure", &[]), "Camera unavailable.");
    ask("idle", &[]);
    assert_eq!(ask("failure", &[]), "nothing");
    ask("tap", &[]);
    assert_eq!(ask("failure", &[]), "Camera unavailable.");

    // Voice call: stays.
    ask("cameraFails", &[false.into()]);
    assert_eq!(ask("load", &[page.clone(), false.into()]), "ok");
    ask("cameraFails", &[true.into()]);
    ask("idle", &[]);
    assert_eq!(ask("failure", &[]), "Camera unavailable.");

    // Can be tried again.
    assert_eq!(ask("deviceSwitches", &[]), "false|true false|true");

    // Mic won't open: said whatever camera does; camera on can still go off.
    ask("cameraFails", &[false.into()]);
    assert_eq!(ask("deviceSwitches", &[]), "false|true true|true");
    ask("micFails", &[true.into()]);
    ask("idle", &[]);
    let no_mic = "Microphone unavailable. Please call again.";
    assert_eq!(ask("failure", &[]), no_mic);
    assert_eq!(ask("deviceSwitches", &[]), "true|false true|true");
    ask("cameraFails", &[true.into()]);
    assert_eq!(ask("failure", &[]), no_mic);
    // Camera off: not on again.
    ask("cameraGoes", &[]);
    assert_eq!(ask("deviceSwitches", &[]), "true|false false|false");

    // Video call, lines away: brings them back.
    ask("cameraFails", &[false.into()]);
    ask("micFails", &[false.into()]);
    assert_eq!(ask("load", &[page, true.into()]), "ok");
    ask("idle", &[]);
    assert_eq!(ask("failure", &[]), "nothing");
    ask("micFails", &[true.into()]);
    assert_eq!(ask("failure", &[]), no_mic);
}
