//! Someone else calls during a call: green band; its tap gives them the screen, and back.
//!
//! Stub Silica lays nothing out as a phone does: looks are a phone question.

#![allow(clippy::expect_used)]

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
            property int second_id: 0
            property string second_name: ''
            property bool second_video: false
            signal ended(string reason)
            signal video_changed()
            function place(account, chat, video) {
                probe.log += 'call ' + [account, chat, video] + ';'
                state = 'starting'
                return true
            }
            function reset() {}
            function decline_second() { probe.log += 'decline;'; second_id = 0 }
            function answer_second(camera) { probe.log += 'answer ' + camera + ';'; second_id = 0 }
            function hang_up() { probe.log += 'hang up;' }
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
            phoneCall.has_video = phoneCall.remote_video = video
            phoneCall.state = 'connected'
            phoneCall.connected_at = Date.now() / 1000 - 3661
            holder.setSource('', {})
            holder.setSource(url, { call: phoneCall, appActive: true })
            probe.log = ''
            return holder.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function second(id, name, video) {
            phoneCall.second_name = name
            phoneCall.second_video = video
            phoneCall.second_id = id
            return band()
        }
        function band() {
            var it = named(holder.item, 'callBand')
            return it.visible ? it.name + '/' + it.what : 'none'
        }
        function logged() { return probe.log }
        function swapped() {
            var timer = named(holder.item, 'swapped')
            timer.stop()
            return '' + timer.interval
        }
        function ring() { phoneCall.state = 'ringing'; return band() }
        function shows(name) { return '' + named(holder.item, name).visible }
        function all(names) { return names.split(' ').map(shows).join(' ') }
        // First below second, both on page.
        function below(upper, lower) {
            var a = named(holder.item, upper), b = named(holder.item, lower)
            return '' + (b.mapToItem(holder.item, 0, 0).y
                         >= a.mapToItem(holder.item, 0, 0).y + a.height)
        }
        function lit(name) { return '' + named(holder.item, name).checked }
        function tap(name) { named(holder.item, name).clicked(null); return probe.log }
    }
";

/// Steps with the page up, call going on, pictures or not.
fn on_page(name: &str, steps: impl Fn(&Qml, bool) + 'static) {
    let mut probe = Probe::new(name).core().stubs().load(PAGE_QML);
    common::register_dbus_enum();
    probe.after(0, move |qml| {
        for video in [false, true] {
            call!(qml, "second", 0, "", false);
            let page = common::page_url("CallPage.qml");
            assert_eq!(call!(qml, "load", page, video), "ok");
            steps(qml, video);
        }
        qml.record("done", "yes");
    });
    probe.run();
    assert_eq!(probe.value("done"), "yes");
}

#[test]
fn the_band_says_who_calls_and_opens_their_screen() {
    on_page("call-second-band", |qml, video| {
        assert_eq!(call!(qml, "band"), "none");
        assert_eq!(
            call!(qml, "second", 9, "Jonas", false),
            "Jonas/Incoming call"
        );
        assert_eq!(
            call!(qml, "second", 9, "Jonas", true),
            "Jonas/Incoming video call"
        );
        // Over pictures in name's place, else above it.
        assert_eq!(call!(qml, "shows", "callWho"), (!video).to_string());
        if !video {
            assert_eq!(call!(qml, "below", "callBand", "callWho"), "true");
        }
        assert_eq!(call!(qml, "all", "secondCaller hangUpButton"), "false true");

        call!(qml, "tap", "callBand");
        assert_eq!(call!(qml, "band"), "Anna/Call in progress");
        assert_eq!(call!(qml, "all", "secondCaller callWho"), "true false");
        assert!(!call!(qml, "all", "callStatus callSwitches hangUpButton").contains("true"));
        assert_eq!(call!(qml, "shows", "secondGround"), video.to_string());
        assert_eq!(call!(qml, "below", "callBand", "secondName"), "true");

        // Back, nothing ended.
        assert_eq!(call!(qml, "tap", "callBand"), "");
        assert_eq!(call!(qml, "band"), "Jonas/Incoming video call");
        assert_eq!(call!(qml, "shows", "hangUpButton"), "true");
    });
}

#[test]
fn a_video_caller_is_answered_with_the_camera_as_switched() {
    on_page("call-second-camera", |qml, _| {
        call!(qml, "second", 9, "Jonas", false);
        call!(qml, "tap", "callBand");
        assert_eq!(call!(qml, "shows", "secondCamera"), "false", "voice call");

        call!(qml, "second", 10, "Mia", true);
        call!(qml, "tap", "callBand");
        assert_eq!(call!(qml, "shows", "secondCamera"), "true");
        assert_eq!(call!(qml, "lit", "secondCamera"), "true", "starts off");
        call!(qml, "tap", "secondCamera");
        assert_eq!(call!(qml, "lit", "secondCamera"), "false");
        // Back to own call and over again: as left.
        call!(qml, "tap", "callBand");
        call!(qml, "tap", "callBand");
        assert_eq!(call!(qml, "lit", "secondCamera"), "false");

        // Next caller: on again.
        call!(qml, "second", 11, "Bo", true);
        call!(qml, "tap", "callBand");
        assert_eq!(call!(qml, "lit", "secondCamera"), "true");
        call!(qml, "tap", "secondCamera");
        assert_eq!(call!(qml, "tap", "answerSecond"), "answer false;");
    });
}

#[test]
fn their_screen_declines_or_answers_and_goes_with_them() {
    on_page("call-second-screen", |qml, video| {
        for (button, done) in [
            ("declineSecond", "decline;"),
            ("answerSecond", "answer true;"),
        ] {
            call!(qml, "load", common::page_url("CallPage.qml"), video);
            call!(qml, "second", 9, "Jonas", false);
            call!(qml, "tap", "callBand");
            assert_eq!(call!(qml, "tap", button), done);
            assert_eq!(call!(qml, "all", "secondCaller callBand"), "false false");
            assert_eq!(call!(qml, "shows", "hangUpButton"), "true");
        }
        // Gives up while looked at; next one starts with the band.
        call!(qml, "second", 9, "Jonas", false);
        call!(qml, "tap", "callBand");
        call!(qml, "second", 0, "", false);
        assert_eq!(call!(qml, "shows", "secondCaller"), "false");
        call!(qml, "second", 10, "Mia", false);
        assert_eq!(call!(qml, "shows", "secondCaller"), "false");
        // Next one in line straight after: another person, not under the finger.
        call!(qml, "tap", "callBand");
        call!(qml, "second", 11, "Bo", false);
        assert_eq!(call!(qml, "shows", "secondCaller"), "false");
        // Tap meant for their buttons, on "End call" by now.
        assert_eq!(call!(qml, "logged"), "answer true;");
        assert_eq!(call!(qml, "tap", "hangUpButton"), "answer true;");
        assert_eq!(call!(qml, "swapped"), "1000");
        assert_eq!(call!(qml, "tap", "hangUpButton"), "answer true;hang up;");
        // Own call not answered yet: one question at a time.
        assert_eq!(call!(qml, "ring"), "none");
    });
}
