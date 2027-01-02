//! No state lasts for ever; "Ringing" only once call has left the phone; hang-up said though core
//! died meanwhile.

#![allow(clippy::expect_used)]

mod common;

use common::http::{api_of, authority_of, body_of, get, post};
use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string log: ''
        property bool lingers: false
        Call {
            id: call
            onEnded: {
                log += 'ended:' + reason + ';'
                lingers = closing
            }
        }
        Connections {
            target: core
            onCore_event: call.handle_event(context_id, kind, payload_json)
        }
        function limit(ms) { call.limit_ms = ms; return '' }
        function place() { return '' + call.place(1, 1, false, false) }
        function state() { return call.state + '|' + call.end_reason + '|' + (call.sent ? 'sent' : 'unsent') }
        function message() { return '' + call.message_id }
        function url() { return call.url }
        function said() { return log }
        function lingered() { return '' + lingers }
        // Two other people's calls, during this one.
        function others() {
            for (var chat = 2; chat < 4; chat++) {
                call.handle_event(1, 'IncomingCall', JSON.stringify({
                    kind: 'IncomingCall', msg_id: 9000 + chat, chat_id: chat,
                    place_call_info: 'v=0', has_video: false
                }))
            }
            return second()
        }
        function second() { return '' + call.second_id }
        function declineSecond() {
            call.ring_limit_ms = 1000
            call.decline_second()
            return second()
        }
        function page_gone() { return '' + (!call.closing && call.url === '') }
        function coreStatus() { return core.status }
        function hangUp() { call.hang_up(); return state() }
        function ask() { core.set_stock_strings(JSON.stringify({ 1: 'word' })); return '' }
        function answer() { call.answer(); return state() }
        function ring() {
            call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: 9100, chat_id: 1,
                place_call_info: 'v=0', has_video: false
            }))
            return state()
        }
        function message_is(kind, messageId) {
            call.handle_event(1, kind, JSON.stringify({ kind: kind, chatId: 1, msgId: Number(messageId) }))
            return state()
        }
    }
";

/// Page's request `path` with `body`.
fn page(qml: &Qml, path: &str, body: &str) {
    let url = call!(qml, "url");
    post(
        &authority_of(&url),
        &format!("{}{path}", api_of(&url)),
        body,
    );
}

/// What the page is told next.
fn commands(qml: &Qml) -> String {
    let url = call!(qml, "url");
    body_of(&get(
        &authority_of(&url),
        &format!("{}/commands", api_of(&url)),
    ))
    .to_owned()
}

/// Once page is up: `step`.
fn with_page(probe: &mut Probe, step: impl Fn(&Qml) + 'static) {
    probe.until(1, 30, move |qml, last| {
        if call!(qml, "url").is_empty() && !last {
            return false;
        }
        step(qml);
        true
    });
}

/// Call placed, page up and `offer` made. `limit` ms (0: real one) from then on.
fn placed(probe: &mut Probe, offer: &'static str, limit: u32) {
    probe.until(1, 30, |qml, last| {
        if !common::ready(qml.core()) && !last {
            return false;
        }
        qml.record("place", call!(qml, "place"));
        true
    });
    with_page(probe, move |qml| {
        call!(qml, "limit", limit);
        page(qml, "/start", offer);
    });
}

/// Call in `state` once `before` is done, limits then a second: ended?
fn outlasts(name: &str, state: &str, before: impl Fn(&Qml) + 'static) -> String {
    let wanted = format!("{state}|");
    let mut probe = Probe::new(name).core().start().load(PROBE_QML);
    placed(
        &mut probe,
        if state == "calling" {
            "v=0"
        } else {
            "v=0 answer-me"
        },
        2500,
    );
    probe.after(1, move |qml| before(qml));
    probe.after(0, |qml| qml.record("state", call!(qml, "state")));
    probe.after(3, |qml| qml.record("later", call!(qml, "state")));
    probe.run();
    assert!(
        probe.value("state").starts_with(&wanted),
        "{:?}",
        probe.steps()
    );
    probe.value("later")
}

#[test]
fn a_call_that_never_starts_is_given_up() {
    let mut probe = Probe::new("limit-start").core().start().load(PROBE_QML);
    probe.after(1, |qml| {
        call!(qml, "limit", 1000_u32);
        call!(qml, "place");
        qml.record("state", call!(qml, "state"));
    });
    probe.after(3, |qml| qml.record("later", call!(qml, "state")));
    probe.run();
    assert_eq!(probe.value("state"), "starting||unsent");
    assert_eq!(probe.value("later"), "ended|failed|unsent");
}

#[test]
fn a_call_that_leaves_but_rings_on_ends_as_unanswered() {
    let later = outlasts("limit-calling", "calling", |qml| {
        let id = call!(qml, "message");
        call!(qml, "message_is", "MsgDelivered", id);
    });
    assert_eq!(later, "ended|no-answer|sent");
}

#[test]
fn a_dropped_call_that_never_returns_is_given_up() {
    let later = outlasts("limit-reconnecting", "reconnecting", |qml| {
        page(qml, "/state", "connected");
        page(qml, "/state", "disconnected");
    });
    assert_eq!(later, "ended|lost|sent");
}

#[test]
fn a_call_under_way_is_never_given_up() {
    let later = outlasts("limit-none", "connected", |qml| {
        page(qml, "/state", "connected");
    });
    assert_eq!(later, "connected||sent");
}

/// Ours answered, or theirs by us: no route.
#[test]
fn an_answered_call_that_never_connects_is_given_up() {
    let later = outlasts("limit-no-route", "connecting", |_| {});
    assert_eq!(later, "ended|not-connected|sent");

    std::env::set_var("PIIRIT_FAKE_INCOMING_CALL_MS", "500");
    let mut probe = Probe::new("limit-connecting")
        .core()
        .start()
        .load(PROBE_QML);
    probe.until(1, 30, |qml, last| {
        if !call!(qml, "state").starts_with("ringing") && !last {
            return false;
        }
        call!(qml, "answer");
        true
    });
    with_page(&mut probe, |qml| {
        call!(qml, "limit", 2000_u32);
        page(qml, "/accept", "v=0");
    });
    probe.after(1, |qml| qml.record("state", call!(qml, "state")));
    probe.after(3, |qml| qml.record("later", call!(qml, "state")));
    probe.run();
    assert_eq!(probe.value("state"), "connecting||unsent");
    assert_eq!(probe.value("later"), "ended|not-connected|unsent");
}

/// Core sent the call, but its word got lost: no giving up on a phone that rings.
#[test]
fn a_call_that_left_unheard_rings_on() {
    for (name, left) in [("limit-left", true), ("limit-not-left", false)] {
        if left {
            std::env::set_var("PIIRIT_FAKE_CALL_LEFT", "1");
        } else {
            std::env::remove_var("PIIRIT_FAKE_CALL_LEFT");
        }
        let mut probe = Probe::new(name).core().start().load(PROBE_QML);
        placed(&mut probe, "v=0", 2500);
        probe.after(1, |_| ());
        probe.until(1, 10, |qml, last| {
            let state = call!(qml, "state");
            if state == "calling||unsent" && !last {
                return false;
            }
            qml.record("later", state);
            true
        });
        probe.run();
        let wanted = if left {
            "calling||sent"
        } else {
            "ended|not-sent|unsent"
        };
        assert_eq!(probe.value("later"), wanted, "{:?}", probe.steps());
    }
}

/// Limit counts anew once call is out: it rings there as long as core lets it.
#[test]
fn a_call_that_left_late_still_rings_its_time() {
    let mut probe = Probe::new("limit-late").core().start().load(PROBE_QML);
    placed(&mut probe, "v=0", 3000);
    probe.after(1, |qml| {
        call!(qml, "limit", 60_000_u32);
        let id = call!(qml, "message");
        call!(qml, "message_is", "MsgDelivered", id);
    });
    probe.after(4, |qml| qml.record("later", call!(qml, "state")));
    probe.run();
    assert_eq!(probe.value("later"), "calling||sent");
}

/// Other messages go out while page comes up: word that our call left stays.
#[test]
fn a_full_outbox_does_not_hide_that_the_call_left() {
    // Fake core's next message.
    const OURS: &str = "101";
    let mut probe = Probe::new("call-outbox").core().start().load(PROBE_QML);
    probe.until(1, 30, |qml, last| {
        if !common::ready(qml.core()) && !last {
            return false;
        }
        call!(qml, "place");
        for other in 200..240 {
            call!(qml, "message_is", "MsgDelivered", other.to_string());
        }
        // Ahead of page's word that it is placed.
        call!(qml, "message_is", "MsgDelivered", OURS);
        true
    });
    with_page(&mut probe, |qml| page(qml, "/start", "v=0"));
    probe.after(1, |qml| {
        qml.record("message", call!(qml, "message"));
        qml.record("state", call!(qml, "state"));
    });
    probe.run();
    assert_eq!(probe.value("message"), OURS);
    assert_eq!(probe.value("state"), "calling||sent", "{:?}", probe.steps());
}

#[test]
fn a_call_rings_there_only_once_it_has_left_the_phone() {
    let mut probe = Probe::new("call-sent").core().start().load(PROBE_QML);
    placed(&mut probe, "v=0", 0);
    probe.after(1, |qml| {
        qml.record("queued", call!(qml, "state"));
        qml.record("other", call!(qml, "message_is", "MsgDelivered", "1"));
        let id = call!(qml, "message");
        qml.record(
            "left",
            call!(qml, "message_is", "MsgDelivered", id.as_str()),
        );
        qml.record("told", commands(qml));
        // Said once: a resend changes nothing.
        call!(qml, "message_is", "MsgDelivered", id.as_str());
        qml.record("late-failure", call!(qml, "message_is", "MsgFailed", id));
    });
    probe.run();
    assert_eq!(probe.value("queued"), "calling||unsent");
    assert_eq!(probe.value("other"), "calling||unsent");
    assert_eq!(probe.value("left"), "calling||sent");
    assert_eq!(probe.value("told"), "[\"sent\"]");
    assert_eq!(probe.value("late-failure"), "calling||sent");
}

#[test]
fn a_call_that_cannot_be_sent_fails() {
    let mut probe = Probe::new("call-unsent").core().start().load(PROBE_QML);
    placed(&mut probe, "v=0", 0);
    probe.after(1, |qml| {
        let id = call!(qml, "message");
        qml.record("failed", call!(qml, "message_is", "MsgFailed", id));
    });
    probe.run();
    assert_eq!(probe.value("failed"), "ended|failed|unsent");
}

/// Core dies in a call, comes back counting it as `state`; then hung up. `end_call`s asked.
fn hung_up_after_core_died(name: &str, state: &str, wait_for_core: bool) -> usize {
    let mut probe = Probe::new(name)
        .env("PIIRIT_FAKE_EXIT_AFTER_MS", "5000")
        .env("PIIRIT_FAKE_OLD_CALL", state)
        .core()
        .start()
        .load(PROBE_QML);
    placed(&mut probe, "v=0 answer-me", 0);
    probe.until(1, 30, move |qml, last| {
        if call!(qml, "coreStatus") == "ready" && !last {
            return false;
        }
        if !wait_for_core {
            call!(qml, "hangUp");
        }
        true
    });
    probe.until(1, 30, move |qml, last| {
        if call!(qml, "coreStatus") != "ready" && !last {
            return false;
        }
        if wait_for_core {
            call!(qml, "hangUp");
        }
        true
    });
    probe.after(2, |qml| qml.record("said", call!(qml, "said")));
    probe.run();
    assert_eq!(probe.value("said"), "ended:hung-up;", "{:?}", probe.steps());
    probe
        .methods()
        .iter()
        .filter(|method| *method == "end_call")
        .count()
}

#[test]
fn a_hang_up_is_said_though_core_died_in_the_call() {
    assert_eq!(hung_up_after_core_died("call-core-back", "Active", true), 1);
    assert_eq!(
        hung_up_after_core_died("call-core-gone", "Active", false),
        1
    );
    // Not answered yet.
    assert_eq!(
        hung_up_after_core_died("call-core-rings", "Alerting", true),
        1
    );
}

/// Core that dies once asked, and whose successor is not ready before `back`.
fn mortal(name: &str) -> (Probe, impl Fn(&Qml), impl Fn()) {
    let file =
        |what| std::env::temp_dir().join(format!("piirit-{name}-{}.{what}", std::process::id()));
    let (death, hold) = (file("exit"), file("hold"));
    let probe = Probe::new(name)
        .env("PIIRIT_FAKE_EXIT_ONCE", &death)
        .env("PIIRIT_FAKE_HOLD", &hold);
    let holding = hold.clone();
    let die = move |qml: &Qml| {
        std::fs::write(&holding, "set_stock_strings").expect("write hold file");
        std::fs::write(&death, "").expect("write exit file");
        call!(qml, "ask");
    };
    let back = move || drop(std::fs::remove_file(&hold));
    (probe, die, back)
}

fn until_core(probe: &mut Probe, ready: bool) {
    probe.until(1, 30, move |qml, last| {
        (call!(qml, "coreStatus") == "ready") == ready || last
    });
}

#[test]
fn a_limit_counts_while_core_restarts_too() {
    let (probe, die, back) = mortal("limit-away");
    let mut probe = probe.core().start().load(PROBE_QML);
    placed(&mut probe, "v=0 answer-me", 0);
    probe.after(1, move |qml| {
        page(qml, "/state", "connected");
        call!(qml, "limit", 500_u32);
        die(qml);
    });
    until_core(&mut probe, false);
    probe.after_busy(0, |qml| {
        qml.record("core", call!(qml, "coreStatus"));
        page(qml, "/state", "disconnected");
    });
    probe.until(1, 10, |qml, last| !call!(qml, "said").is_empty() || last);
    probe.after_busy(0, move |qml| {
        qml.record("said", call!(qml, "said"));
        qml.record("lingered", call!(qml, "lingered"));
    });
    // Limit of 500 ms holds for that stay too.
    probe.until(1, 10, |qml, last| call!(qml, "page_gone") == "true" || last);
    probe.after_busy(0, move |qml| {
        qml.record("gone", call!(qml, "page_gone"));
        back();
    });
    probe.run();
    assert_eq!(probe.value("core"), "reconnecting");
    assert_eq!(probe.value("said"), "ended:lost;", "{:?}", probe.steps());
    assert_eq!(probe.value("lingered"), "true", "no sound of the end");
    assert_eq!(probe.value("gone"), "true", "microphone stays open");
}

#[test]
fn a_second_caller_declined_while_core_restarts_is_told_once_it_is_back() {
    let (probe, die, back) = mortal("second-away");
    let mut probe = (probe.env("PIIRIT_FAKE_OLD_CALL", "Alerting").core().start()).load(PROBE_QML);
    placed(&mut probe, "v=0 answer-me", 0);
    probe.after(1, move |qml| {
        qml.record("second", call!(qml, "others"));
        die(qml);
    });
    until_core(&mut probe, false);
    probe.after_busy(0, move |qml| {
        qml.record("core", call!(qml, "coreStatus"));
        qml.record("declined", call!(qml, "declineSecond"));
        back();
    });
    until_core(&mut probe, true);
    // Long poll's look or two.
    probe.after_busy(2, |qml| {
        qml.record("state", call!(qml, "state"));
        qml.record("later", call!(qml, "second"));
    });
    probe.run();
    assert_eq!(probe.value("second"), "9002");
    assert_eq!(probe.value("core"), "reconnecting");
    assert_eq!(probe.value("declined"), "9003");
    assert_eq!(probe.value("later"), "0", "next one stays for good");
    let mut told = probe.calls();
    told.retain(|(name, _)| name == "end_call");
    assert_eq!(
        told,
        [("end_call".to_owned(), serde_json::json!([1, 9002]))]
    );
    assert!(probe.value("state").starts_with("connecting|"), "own call");
}

/// Decline lost with core, or `late`: made while core restarts. Back, core counts call as `state`
/// (none: can't say). `end_call`s asked.
fn declined_as_core_dies(name: &str, state: Option<&str>, late: bool) -> usize {
    let (mut probe, die, back) = mortal(name);
    if let Some(state) = state {
        probe = probe.env("PIIRIT_FAKE_OLD_CALL", state);
    }
    let mut probe = probe.core().start().load(PROBE_QML);
    until_core(&mut probe, true);
    probe.after(0, |qml| {
        call!(qml, "ring");
    });
    probe.after(1, move |qml| {
        die(qml);
        if !late {
            call!(qml, "hangUp");
        }
    });
    until_core(&mut probe, false);
    probe.after_busy(0, move |qml| {
        qml.record("core", call!(qml, "coreStatus"));
        if late {
            call!(qml, "hangUp");
        }
        back();
    });
    until_core(&mut probe, true);
    // Long poll's look or two.
    probe.after_busy(2, |_| ());
    probe.run();
    assert_eq!(probe.value("core"), "reconnecting");
    probe
        .methods()
        .iter()
        .filter(|method| *method == "end_call")
        .count()
}

#[test]
fn a_declined_call_taken_on_another_device_meanwhile_goes_on() {
    let first = declined_as_core_dies("decline-unknown", None, false);
    assert_eq!(
        declined_as_core_dies("decline-taken", Some("Active"), false),
        first
    );
    assert_eq!(
        declined_as_core_dies("decline-rings", Some("Alerting"), false),
        first + 1
    );
}

#[test]
fn a_call_declined_while_core_restarts_is_ended_once_it_is_back() {
    assert_eq!(
        declined_as_core_dies("decline-away", Some("Alerting"), true),
        1
    );
    assert_eq!(
        declined_as_core_dies("decline-away-taken", Some("Active"), true),
        0
    );
}

#[test]
fn a_call_over_by_itself_meanwhile_is_not_ended_again() {
    assert_eq!(
        hung_up_after_core_died("call-core-over", "Completed", true),
        0
    );
}
