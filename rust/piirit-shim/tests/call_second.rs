//! Someone else calls during a call: named, sounded in its page, declined or answered instead.

#![allow(clippy::expect_used)]

mod common;

use common::http::{api_of, authority_of, body_of, get, post};
use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string log: ''
        property bool deaf: false
        Call {
            id: call
            onRinging: log += 'ringing ' + chat_id + ';'
            onEnded: log += 'ended ' + reason + ';'
            onMissed: log += 'missed ' + chat_id + ';'
        }
        Connections {
            target: core
            onCore_event: {
                if (!deaf) { call.handle_event(context_id, kind, payload_json) }
            }
        }
        function place() { return '' + call.place(1, 1, false) }
        function limit(ms) { call.ring_limit_ms = ms; return '' }
        function url() { return call.url }
        function look() { return call.state + ' ' + call.chat_id + '|' + second() }
        function second() {
            return call.second_id === 0 ? 'none'
                 : call.second_name + (call.second_video ? ' video' : '')
        }
        // Core's events come later than reader's tap.
        function late() { deaf = true; return '' }
        function decline() { call.decline_second(); return second() }
        function answer() { call.answer_second(); return look() }
        function elsewhere() {
            call.handle_event(1, 'IncomingCallAccepted', JSON.stringify({
                kind: 'IncomingCallAccepted', msg_id: call.second_id, chat_id: 2,
                from_this_device: false
            }))
            return second()
        }
        // Core knows no such call: what its event said is all there is.
        function calls(chat, video) {
            call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: 990 + chat, chat_id: chat, has_video: video,
                place_call_info: 'v=0 more'
            }))
            return second()
        }
        function said() { return log }
    }
";

/// Next line for fake core: peer's doing. It takes the file away.
fn script(line: &str) {
    let path = std::env::var("PIIRIT_FAKE_SCRIPT").expect("a script");
    let beside = format!("{path}.next");
    std::fs::write(&beside, line).expect("write script");
    std::fs::rename(&beside, &path).expect("hand script over");
}

fn commands(qml: &Qml) -> String {
    let url = call!(qml, "url");
    let asked = format!("{}/commands", api_of(&url));
    body_of(&get(&authority_of(&url), &asked)).to_owned()
}

/// In a call with chat 1, chat 2 calling: seen as `second`, page told as `told`.
fn called(name: &str) -> Probe {
    let path = std::env::temp_dir().join(format!("piirit-{name}-{}.script", std::process::id()));
    let mut probe = Probe::new(name)
        .env("PIIRIT_FAKE_SCRIPT", &path)
        .core()
        .start()
        .load(PROBE_QML);
    probe.until(1, 30, |qml, last| {
        if !common::ready(qml.core()) && !last {
            return false;
        }
        call!(qml, "place");
        true
    });
    probe.until(1, 30, |qml, last| {
        let url = call!(qml, "url");
        if url.is_empty() && !last {
            return false;
        }
        let start = format!("{}/start", api_of(&url));
        post(&authority_of(&url), &start, "v=0 answer-me");
        true
    });
    probe.after(1, |qml| {
        commands(qml);
        script("call 2");
    });
    probe.until(1, 10, |qml, last| {
        if !call!(qml, "second").starts_with("chat 2") && !last {
            return false;
        }
        qml.record("second", call!(qml, "look"));
        qml.record("told", commands(qml));
        true
    });
    probe
}

fn ended(probe: &Probe) -> usize {
    let methods = probe.methods();
    methods.iter().filter(|name| *name == "end_call").count()
}

#[test]
fn a_second_caller_is_declined_and_the_call_goes_on() {
    let mut probe = called("second-decline");
    probe.after(0, |qml| {
        qml.record("declined", call!(qml, "decline"));
        qml.record("told-gone", commands(qml));
    });
    probe.after(2, |qml| {
        qml.record("after", call!(qml, "look"));
        qml.record("said", call!(qml, "said"));
    });
    probe.run();
    assert_eq!(probe.value("second"), "connecting 1|chat 2");
    assert_eq!(probe.value("told"), "[\"second\"]");
    assert_eq!(probe.value("declined"), "none");
    assert_eq!(probe.value("told-gone"), "[\"second-gone\"]");
    assert_eq!(probe.value("after"), "connecting 1|none");
    assert_eq!(probe.value("said"), "", "announced as missed, or rung");
    assert_eq!(ended(&probe), 1);
}

#[test]
fn a_second_video_call_is_one_from_the_start() {
    let mut probe = called("second-video");
    probe.after(0, |qml| {
        // Behind chat 2's voice call: another one, then a video call.
        call!(qml, "calls", 3_u32, false);
        call!(qml, "calls", 4_u32, true);
        qml.record("voice", call!(qml, "decline"));
        qml.record("at-once", call!(qml, "decline"));
    });
    probe.until(1, 10, |qml, last| {
        let second = call!(qml, "second");
        if !second.starts_with("chat 4") && !last {
            return false;
        }
        qml.record("named", second);
        true
    });
    probe.run();
    assert_eq!(probe.value("voice"), "");
    assert_eq!(probe.value("at-once"), " video");
    assert_eq!(probe.value("named"), "chat 4 video");
}

#[test]
fn a_second_caller_is_answered_without_ringing_first() {
    let mut probe = called("second-answer");
    probe.after(0, |qml| {
        qml.record("old", call!(qml, "url"));
        call!(qml, "answer");
    });
    probe.after(2, |qml| {
        qml.record("after", call!(qml, "look"));
        qml.record("said", call!(qml, "said"));
        qml.record("url", call!(qml, "url"));
    });
    probe.run();
    assert_eq!(probe.value("after"), "starting 2|none");
    assert_eq!(probe.value("said"), "ended hung-up;");
    assert_ne!(probe.value("url"), probe.value("old"));
    assert!(probe.value("url").contains("#acceptCall="));
    assert_eq!(ended(&probe), 1, "the first call is not ended");
}

#[test]
fn one_who_gave_up_as_they_were_answered_costs_no_call() {
    let mut probe = called("second-gone");
    probe.after(0, |qml| {
        call!(qml, "late");
        script("giveup 102");
    });
    probe.until(1, 10, |_, last| {
        let path = std::env::var("PIIRIT_FAKE_SCRIPT").unwrap_or_default();
        !std::path::Path::new(&path).exists() || last
    });
    probe.after(1, |qml| {
        call!(qml, "answer");
    });
    probe.until(1, 10, |qml, last| {
        let look = call!(qml, "look");
        if !look.ends_with("|none") && !last {
            return false;
        }
        qml.record("after", look);
        true
    });
    probe.run();
    assert_eq!(probe.value("after"), "connecting 1|none");
    assert_eq!(ended(&probe), 0);
}

#[test]
fn a_second_caller_who_gives_up_is_missed() {
    let mut probe = called("second-late");
    probe.after(0, |_| script("giveup 102"));
    probe.after(2, |qml| qml.record("after", call!(qml, "look")));
    probe.after(0, |qml| qml.record("said", call!(qml, "said")));
    probe.run();
    assert_eq!(probe.value("after"), "connecting 1|none");
    assert_eq!(probe.value("said"), "missed 2;");
}

#[test]
fn a_second_caller_taken_elsewhere_or_forgotten_by_core_goes() {
    let mut probe = called("second-elsewhere");
    probe.after(0, |qml| {
        qml.record("elsewhere", call!(qml, "elsewhere"));
        call!(qml, "limit", 1000_u32);
        script("call 4");
    });
    probe.until(1, 10, |qml, last| {
        let second = call!(qml, "second");
        if !second.starts_with("chat 4") && !last {
            return false;
        }
        qml.record("next", second);
        true
    });
    probe.after(4, |qml| qml.record("later", call!(qml, "look")));
    probe.run();
    assert_eq!(probe.value("elsewhere"), "none");
    assert_eq!(probe.value("next"), "chat 4");
    assert_eq!(probe.value("later"), "connecting 1|none");
}

#[test]
fn the_person_in_the_call_is_no_second_caller() {
    let mut probe = called("second-same");
    probe.after(0, |qml| {
        call!(qml, "decline");
        commands(qml);
        script("call 1");
    });
    probe.until(1, 10, |_, last| {
        let path = std::env::var("PIIRIT_FAKE_SCRIPT").unwrap_or_default();
        !std::path::Path::new(&path).exists() || last
    });
    // Waiting ones are looked at anew as the call moves on.
    probe.after(1, |qml| {
        let url = call!(qml, "url");
        let state = format!("{}/state", api_of(&url));
        post(&authority_of(&url), &state, "connected");
    });
    probe.until(1, 10, |qml, last| {
        let look = call!(qml, "look");
        if !look.starts_with("connected") && !last {
            return false;
        }
        qml.record("after", look);
        true
    });
    probe.run();
    assert_eq!(probe.value("after"), "connected 1|none");
}
