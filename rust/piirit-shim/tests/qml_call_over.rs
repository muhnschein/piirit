//! Call over: screen says why, offers another, goes by itself or stays; window says it where app
//! is away.
//!
//! Stub Silica lays nothing out as a phone does: looks are a phone question.

#![allow(clippy::expect_used)]

use qmetaobject::QVariant;

mod common;

use common::probe::{call, Probe, Qml};

const PAGE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property string log: ''
        property QtObject pageStack: QtObject { function pop() { probe.log += 'pop;' } }
        QtObject {
            id: phoneCall
            property string state: 'connected'
            property string end_reason: ''
            property string end_detail: ''
            property real lasted: 0
            property bool closing: false
            property string url: ''
            property int account_id: 1
            property int chat_id: 7
            property string peer_name: 'Anna'
            property string peer_avatar: ''
            property real connected_at: 0
            property bool has_video: false
            property bool muted: false
            property bool microphone_unavailable: false
            property bool camera: false
            property bool camera_unavailable: false
            property bool camera_paused: false
            property bool weak: false
            property bool rear_camera: false
            property bool local_video: false
            property bool remote_video: false
            property bool local_painted: false
            property bool remote_painted: false
            signal ended(string reason)
            signal video_changed()
            function place(account, chat, video, on) {
                probe.log += 'call ' + [account, chat, video] + ';'
                camera = video && on
                state = 'starting'
                return true
            }
            function reset() { probe.log += 'reset;' }
            function set_small(small) {}
        }
        Loader { id: holder; width: 540; height: 960 }
        // Window's other part of the call: media, ear.
        Loader { id: stage; width: 540; height: 960 }
        Item {
            id: center
            property QtObject call: phoneCall
            property QtObject audio: null
            property var page: holder.item
            property bool pageUp: true
            property bool placing: false
            property bool cameraLent: false
            property bool endUnseen: false
            property bool busy: phoneCall.state !== 'ended'
            property bool inCall: busy
            property bool atEar: false
            property int unread: 0
        }
        QtObject { id: stack; property bool busy: false; property var currentPage: null }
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
            phoneCall.has_video = phoneCall.remote_video = video
            phoneCall.state = 'connected'
            phoneCall.connected_at = Date.now() / 1000 - 3661
            holder.setSource('', {})
            stage.setSource('', {})
            center.atEar = false
            holder.setSource(url, { call: phoneCall, center: center, appActive: true })
            stage.setSource(('' + url).replace('pages/CallPage', 'components/CallStage'),
                            { center: center, stack: stack, appActive: true })
            probe.log = ''
            return holder.status === Loader.Ready && stage.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function ear(near) { named(stage.item, 'proximity').report(near); return shield() }
        function front(yes) { stage.item.appActive = holder.item.appActive = yes; return said() }
        function picture() { phoneCall.remote_video = true; return 'ok' }
        function shield() { return '' + named(stage.item, 'earShield').visible }
        // As calls.rs: state, then reason, then signal.
        function end(reason, detail, lasted) {
            phoneCall.end_reason = ''
            phoneCall.end_detail = detail
            phoneCall.lasted = lasted
            phoneCall.state = 'ended'
            phoneCall.end_reason = reason
            phoneCall.ended(reason)
            return said()
        }
        function never() { phoneCall.connected_at = 0; return 'ok' }
        // Reason / more / when page goes.
        function said() {
            var panel = named(holder.item, 'callOver')
            var leave = named(holder.item, 'leave')
            var goes = leave.running ? leave.interval : 'stays'
            if (!panel.visible) { return [named(holder.item, 'callStatus').text, goes].join('/') }
            var more = named(panel, 'overMore')
            return [named(panel, 'overWhy').text, more.visible ? more.text : '', goes].join('/')
        }
        function shows(name) { return '' + named(holder.item, name).visible }
        // Page kept for its sound, app in front or not.
        function holds() {
            phoneCall.url = 'http://127.0.0.1:1/index.html'
            var view = named(holder.item, 'callViewLoader').item
            phoneCall.closing = true
            var during = view.holding
            phoneCall.closing = false
            var after = view.holding
            phoneCall.url = ''
            return [during, after].join()
        }
        // Once only.
        function twice() {
            return '' + (named(holder.item, 'callOver').visible
                         && named(holder.item, 'callStatus').parent.visible)
        }
        function read() {
            var unread = named(holder.item, 'unread')
            if (!unread.running) { return 'not-running' }
            unread.stop()
            return '' + unread.interval
        }
        function tap(name) { named(holder.item, name).clicked(null); return probe.log }
        function film(on) { phoneCall.camera = on; return '' + on }
        function films() { return '' + phoneCall.camera }
        function later() { named(holder.item, 'leave').triggered(); return probe.log }
        function status(value) { holder.item.status = value; return '' + holder.item.spent }
        function popped() { return probe.log }
        function retire() { holder.item.retire(); return probe.log }
        function again() {
            phoneCall.state = 'starting'
            return said()
        }
        function inOrder() {
            var again = named(holder.item, 'againButton'), close = named(holder.item, 'closeButton')
            return [again.parent === close.parent, again.y <= close.y].join()
        }
    }
";

/// Steps with the page up; answers kept by label.
fn on_page(name: &str, steps: impl FnOnce(&Qml, QVariant) + 'static) {
    let mut probe = Probe::new(name).core().stubs().load(PAGE_QML);
    common::register_dbus_enum();
    probe.after(0, move |qml| {
        let page = QVariant::from(qmetaobject::QString::from(common::page_url("CallPage.qml")));
        steps(qml, page);
        qml.record("done", "yes");
    });
    probe.run();
    assert_eq!(probe.value("done"), "yes");
}

const SERVER: &str = "The server could not be reached. Please check your internet connection.";

#[test]
fn the_screen_says_why_and_stays_or_goes() {
    on_page("call-over-says", |qml, page| {
        for (reason, detail, lasted, said) in [
            // News: stays till closed.
            ("rejected", "", 0.0, "Declined call//stays".to_owned()),
            ("no-answer", "", 0.0, "No answer//stays".to_owned()),
            (
                "lost",
                "",
                3725.4,
                "Connection lost/01:02:05/stays".to_owned(),
            ),
            ("not-sent", "", 0.0, format!("Call failed/{SERVER}/stays")),
            (
                "not-connected",
                "",
                0.0,
                "Call failed/No connection could be made. Another network may help./stays"
                    .to_owned(),
            ),
            (
                "failed",
                "not started",
                0.0,
                "Call failed/Piirit is not ready. Please try again, or restart Piirit./stays"
                    .to_owned(),
            ),
            ("failed", "", 0.0, "Call failed//stays".to_owned()),
            // They hung up.
            ("remote", "", 62.0, "Call ended/00:01:02/10000".to_owned()),
            // Reader knows: old line, soon gone.
            ("hung-up", "", 62.0, "Call ended/1500".to_owned()),
            ("declined", "", 0.0, "Declined call/1500".to_owned()),
            ("missed", "", 0.0, "Missed call/1500".to_owned()),
            (
                "answered-elsewhere",
                "",
                0.0,
                "Call answered on another device/1500".to_owned(),
            ),
        ] {
            assert_eq!(call!(qml, "load", page.clone(), false), "ok");
            if lasted == 0.0 {
                call!(qml, "never");
            }
            assert_eq!(call!(qml, "end", reason, detail, lasted), said, "{reason}");
            assert_eq!(
                ["hangUpButton", "muteSwitch"].map(|name| call!(qml, "shows", name)),
                ["false", "false"],
                "{reason}"
            );
            assert_eq!(call!(qml, "twice"), "false", "{reason}");
            assert_eq!(call!(qml, "holds"), "true,false", "{reason}");
        }
    });
}

#[test]
fn a_tap_counts_once_the_screen_can_have_been_read() {
    on_page("call-over-taps", |qml, page| {
        for video in [false, true] {
            assert_eq!(call!(qml, "load", page.clone(), video), "ok");
            call!(qml, "end", "lost", "", 5.0);
            assert_eq!(call!(qml, "inOrder"), "true,true");
            // Meant for what was there before.
            assert_eq!(call!(qml, "tap", "againButton"), "");
            assert_eq!(call!(qml, "tap", "closeButton"), "");
            assert_eq!(call!(qml, "read"), "1000");
            let placed = format!("call 1,7,{video};");
            assert_eq!(call!(qml, "tap", "againButton"), placed);
            assert_eq!(
                call!(qml, "shows", "callOver"),
                "false",
                "over, in a new call"
            );
        }
        call!(qml, "load", page, false);
        call!(qml, "end", "lost", "", 5.0);
        call!(qml, "read");
        assert_eq!(call!(qml, "tap", "closeButton"), "reset;pop;");
    });
}

#[test]
fn at_the_ear_the_screen_waits() {
    on_page("call-over-ear", |qml, page| {
        call!(qml, "load", page.clone(), false);
        assert_eq!(call!(qml, "ear", true), "true");
        assert_eq!(
            call!(qml, "end", "remote", "", 62.0),
            "Call ended/00:01:02/stays"
        );
        assert_eq!(call!(qml, "shield"), "true", "cheek on the buttons");
        call!(qml, "read");
        assert_eq!(call!(qml, "tap", "againButton"), "", "called by a cheek");
        assert_eq!(call!(qml, "ear", false), "false");
        assert_eq!(call!(qml, "said"), "Call ended/00:01:02/10000");
        // Hand over it again: sensor is done.
        assert_eq!(call!(qml, "ear", true), "false");
        assert_eq!(call!(qml, "later"), "reset;pop;");

        // Screen dark as it ends, phone at ear or not: waits for reader, buttons work then.
        call!(qml, "load", page.clone(), false);
        call!(qml, "ear", true);
        call!(qml, "front", false);
        call!(qml, "end", "remote", "", 62.0);
        assert!(call!(qml, "said").ends_with("/stays"), "gone unseen");
        call!(qml, "read");
        assert!(call!(qml, "front", true).ends_with("/10000"));
        assert_eq!(call!(qml, "tap", "againButton"), "", "no time to read it");
        // Dark again before it was up.
        assert!(
            call!(qml, "front", false).ends_with("/stays"),
            "gone unseen"
        );
        call!(qml, "front", true);
        call!(qml, "read");
        assert_ne!(call!(qml, "tap", "againButton"), "");

        // Taken from the ear for their picture, sensor off since.
        call!(qml, "load", page.clone(), false);
        call!(qml, "ear", true);
        call!(qml, "picture");
        assert!(call!(qml, "end", "remote", "", 62.0).ends_with("/10000"));
        assert_eq!(call!(qml, "shield"), "false");

        // Called again before it went: new call is not taken.
        call!(qml, "load", page, false);
        call!(qml, "end", "remote", "", 62.0);
        assert!(!call!(qml, "again").ends_with("10000"));
        assert_eq!(call!(qml, "later"), "");
    });
}

#[test]
fn an_ended_calls_page_under_another_makes_way_for_the_next() {
    on_page("call-over-covered", |qml, page| {
        // PageStatus: 0 inactive, 2 active.
        call!(qml, "load", page, false);
        assert_eq!(call!(qml, "status", 0), "false", "call still up");
        call!(qml, "end", "lost", "", 5.0);
        assert_eq!(call!(qml, "status", 0), "true");
        assert_eq!(call!(qml, "retire"), "");
        assert_eq!(call!(qml, "status", 2), "false");
        assert_eq!(call!(qml, "popped"), "pop;", "took the next call's reason");
    });
}

#[test]
fn called_again_the_camera_is_as_it_was_left() {
    on_page("call-over-camera", |qml, page| {
        for camera in [true, false] {
            call!(qml, "load", page.clone(), true);
            call!(qml, "film", camera);
            call!(qml, "end", "lost", "", 5.0);
            call!(qml, "read");
            assert_eq!(call!(qml, "tap", "againButton"), "call 1,7,true;");
            assert_eq!(call!(qml, "films"), camera.to_string());
        }
    });
}
