//! Same person calls again before ngfd answered the first `Play`: every ringtone is stopped.

#![allow(clippy::expect_used)]

mod common;

use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        QtObject {
            id: stack
            property bool busy: false
            function push() { return null }
        }
        Loader { id: holder }
        property var ngfd
        property var given: []
        function load(url) {
            holder.setSource(url, { stack: stack, away: false })
            if (holder.status !== Loader.Ready) { return 'load-failed' }
            for (var i = 0; i < holder.item.data.length; i++) {
                if (holder.item.data[i].objectName === 'feedback') { ngfd = holder.item.data[i] }
            }
            ngfd.deferred = true
            return 'ok'
        }
        // Call comes in; ngfd will number its ringtone so, 0 refused.
        function ring(message, id) {
            ngfd.reply = id
            given.push(id)
            holder.item.call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: message, chat_id: 1,
                place_call_info: 'v=0', has_video: false
            }))
            return holder.item.call.state
        }
        // `next`: number of the one asked for meanwhile.
        function answer(next) {
            ngfd.reply = next
            given.push(next)
            ngfd.answer()
            ngfd.answer()
            return playing()
        }
        function decline() { holder.item.call.hang_up(); return playing() }
        function plays() { return '' + ngfd.called.split('Play ').length }
        function playing() {
            return given.filter(function (id) {
                return id !== 0 && ngfd.called.indexOf(
                    'Stop ' + JSON.stringify([{ type: 'u', value: id }])) < 0
            }).join()
        }
    }
";

/// Two calls ring, ngfd numbers their ringtones `first` and `second`, and `next` one asked for
/// after a refusal (0: none is). `left` plays on till declined.
fn rings(name: &str, [first, second, next]: [u32; 3], left: &'static str) {
    let mut probe = Probe::new(name).core().stubs().load(PROBE_QML);
    common::register_dbus_enum();
    probe.after(0, move |qml: &Qml| {
        let center = common::component_url("CallCenter.qml");
        assert_eq!(call!(qml, "load", center), "ok");
        assert_eq!(call!(qml, "ring", 9100, first), "ringing");
        assert_eq!(call!(qml, "ring", 9101, second), "ringing");
        assert_eq!(call!(qml, "plays"), "3", "one ringtone asked for");
        assert_eq!(call!(qml, "answer", next), left);
        assert_eq!(call!(qml, "decline"), "", "rings on after the call");
        qml.record("done", "yes");
    });
    probe.run();
    assert_eq!(probe.value("done"), "yes");
}

#[test]
fn of_two_ringtones_one_plays() {
    rings("ringtone-two", [41, 42, 0], "41");
}

#[test]
fn a_refused_second_ringtone_leaves_the_first() {
    rings("ringtone-second-refused", [41, 0, 0], "41");
}

#[test]
fn a_refused_first_ringtone_leaves_the_second() {
    rings("ringtone-first-refused", [0, 42, 43], "42");
}
