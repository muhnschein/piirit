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
        // Numbers ngfd has still to give out, in order; given out; of those, failed.
        property var coming: []
        property var given: []
        property var failed: []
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
            expect(id)
            holder.item.call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: message, chat_id: 1,
                place_call_info: 'v=0', has_video: false
            }))
            return holder.item.call.state
        }
        function expect(id) { ngfd.reply = id; coming.push(id) }
        // ngfd answers the oldest `Play`.
        function answer() {
            var deliver = ngfd.held[0]
            ngfd.held = ngfd.held.slice(1)
            given.push(coming.shift())
            ngfd.deferred = false
            deliver()
            ngfd.deferred = true
            return playing()
        }
        // Started, then failed; `next`: number of a ringtone asked for now.
        function fail(id, next) {
            expect(next)
            failed.push(id)
            ngfd.rcStatus(id, 0)
            return playing()
        }
        function decline() { holder.item.call.hang_up(); return playing() }
        function playing() {
            return given.filter(function (id) {
                return id !== 0 && failed.indexOf(id) < 0 && ngfd.called.indexOf(
                    'Stop ' + JSON.stringify([{ type: 'u', value: id }])) < 0
            }).join()
        }
    }
";

/// Two calls ring, ngfd to number their ringtones 41 and `second`; `left` rings on till declined.
fn rings(name: &str, second: u32, steps: impl Fn(&Qml) + 'static, left: &'static str) {
    let mut probe = Probe::new(name).core().stubs().load(PROBE_QML);
    common::register_dbus_enum();
    probe.after(0, move |qml: &Qml| {
        let center = common::component_url("CallCenter.qml");
        assert_eq!(call!(qml, "load", center), "ok");
        assert_eq!(call!(qml, "ring", 9100, 41), "ringing");
        assert_eq!(call!(qml, "ring", 9101, second), "ringing");
        assert_eq!(call!(qml, "answer"), "41");
        steps(qml);
        assert_eq!(call!(qml, "answer"), left);
        assert_eq!(call!(qml, "decline"), "", "rings on after the call");
        qml.record("done", "yes");
    });
    probe.run();
    assert_eq!(probe.value("done"), "yes");
}

#[test]
fn of_two_ringtones_one_plays() {
    rings("ringtone-two", 42, |_| {}, "42");
}

#[test]
fn a_refused_second_ringtone_leaves_the_first() {
    rings("ringtone-refused", 0, |_| {}, "41");
}

/// First fails before second is numbered: phone's own ringtone, asked for last, is kept.
#[test]
fn two_failed_ringtones_leave_the_phones_own() {
    let steps = |qml: &Qml| {
        assert_eq!(call!(qml, "fail", 41, 43), "");
        assert_eq!(call!(qml, "answer"), "42");
        assert_eq!(call!(qml, "fail", 42, 0), "");
    };
    rings("ringtone-failed", 42, steps, "43");
}
