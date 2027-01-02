//! Second call while one is up: both called each other, caller placed anew, someone else.
//!
//! Ours fed by hand in core's shape where the offer matters; from fake where core is asked.

#![allow(clippy::expect_used)]

mod common;

use common::http::{api_of, authority_of, body_of, get, payload_of, post};
use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string log: ''
        Call {
            id: call
            onRinging: log += 'ringing:' + message_id + ';'
            onEnded: log += 'ended:' + reason + ';'
            onMissed: log += 'missed;'
        }
        Connections {
            target: core
            onCore_event: call.handle_event(context_id, kind, payload_json)
        }
        function place(video) { return '' + call.place(1, 1, video, video) }
        function state() {
            return call.state + '|' + call.message_id + '|' + (call.incoming ? 'in' : 'out')
        }
        function url() { return call.url }
        function media() { return call.camera + '|' + call.rear_camera + '|' + call.muted + '|' + call.has_video }
        function flip() { call.flip_camera(); call.mute(true); return '' }
        function said() { return log }
        function answer() { call.answer(); return state() }
        function hangUp() { call.hang_up(); return state() }
        function ring(chatId, messageId, offer, video) {
            call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: messageId, chat_id: chatId,
                place_call_info: offer, has_video: video
            }))
            return state()
        }
        function over(messageId) {
            call.handle_event(1, 'CallEnded', JSON.stringify({
                kind: 'CallEnded', msg_id: messageId, chat_id: 1
            }))
            return state()
        }
        function answered(messageId) {
            call.handle_event(1, 'OutgoingCallAccepted', JSON.stringify({
                kind: 'OutgoingCallAccepted', msg_id: messageId, chat_id: 1,
                accept_call_info: 'v=0'
            }))
            return state()
        }
        function elsewhere(messageId) {
            call.handle_event(1, 'IncomingCallAccepted', JSON.stringify({
                kind: 'IncomingCallAccepted', msg_id: messageId, chat_id: 1,
                from_this_device: false
            }))
            return state()
        }
        function film(on) { call.set_second_camera(on); return '' + call.second_id }
        function limit(ms) { call.limit_ms = ms; return '' }
        function camera(on) { call.set_camera(on); return media() }
    }
";

/// Offer with key `key`; `marked`: from a client that settles crossing calls.
fn offer(key: &str, marked: bool) -> String {
    let mark = if marked {
        "a=x-piirit-crossing:1\r\n"
    } else {
        ""
    };
    format!("v=0\r\na=fingerprint:sha-256 {key}\r\n{mark}m=audio 9 RTP 111\r\n")
}

/// Next line for fake core: peer's doing. It takes the file away.
fn script(line: &str) {
    let path = std::env::var("PIIRIT_FAKE_SCRIPT").expect("a script");
    let beside = format!("{path}.next");
    std::fs::write(&beside, line).expect("write script");
    std::fs::rename(&beside, &path).expect("hand script over");
}

/// Page's request `path` with `body`.
fn page(qml: &Qml, path: &str, body: &str) {
    let url = call!(qml, "url");
    post(
        &authority_of(&url),
        &format!("{}{path}", api_of(&url)),
        body,
    );
}

/// Probe with a call to chat 1 placed, page up; `offer`: made already.
fn placed(name: &str, video: bool, offer: Option<String>) -> Probe {
    let path = std::env::temp_dir().join(format!("piirit-{name}-{}.script", std::process::id()));
    let mut probe = Probe::new(name)
        .env("PIIRIT_FAKE_SCRIPT", &path)
        .core()
        .start()
        .load(PROBE_QML);
    probe.until(1, 30, move |qml, last| {
        if !common::ready(qml.core()) && !last {
            return false;
        }
        qml.record("place", call!(qml, "place", video));
        true
    });
    probe.until(1, 30, move |qml, last| {
        if call!(qml, "url").is_empty() && !last {
            return false;
        }
        if let Some(offer) = &offer {
            page(qml, "/start", offer);
        }
        true
    });
    probe
}

/// Calls core was told to end.
fn ended(probe: &Probe) -> Vec<u64> {
    probe
        .calls()
        .iter()
        .filter(|(name, _)| name == "end_call")
        .filter_map(|(_, params)| params[1].as_u64())
        .collect()
}

fn number(state: &str) -> u64 {
    state
        .split('|')
        .nth(1)
        .and_then(|id| id.parse().ok())
        .expect("a call's message")
}

/// State's name.
fn named(state: &str) -> &str {
    state.split('|').next().unwrap_or_default()
}

/// Message of their call `nth` after ours, as fake core counts.
fn theirs(ours: &str, nth: u64) -> u64 {
    number(ours).saturating_add(nth)
}

/// Ours placed with key `ours` (empty: not offered yet), then theirs with `their` offer.
/// Recorded: `ours`.
fn crossed(name: &str, ours: &str, their: String) -> Probe {
    std::env::set_var("PIIRIT_FAKE_THEIR_OFFER", their);
    let made = (!ours.is_empty()).then(|| offer(ours, true));
    let mut probe = placed(name, true, made);
    probe.after(1, |qml| {
        call!(qml, "flip");
        qml.record("ours", call!(qml, "state"));
        script("call 1");
    });
    probe
}

/// Waited for: `done` with state; recorded as `label`.
fn until_state(probe: &mut Probe, label: &'static str, done: impl Fn(&str) -> bool + 'static) {
    probe.until(1, 30, move |qml, last| {
        let state = call!(qml, "state");
        if !done(&state) && !last {
            return false;
        }
        qml.record(label, state);
        true
    });
}

/// Theirs answered: its page up.
fn until_page(probe: &mut Probe) {
    probe.until(1, 20, |qml, last| {
        let url = call!(qml, "url");
        if !url.contains("acceptCall") && !last {
            return false;
        }
        qml.record("url", url.clone());
        qml.record("media", call!(qml, "media"));
        let commands = get(&authority_of(&url), &format!("{}/commands", api_of(&url)));
        qml.record("commands", body_of(&commands));
        true
    });
}

#[test]
fn of_two_calls_that_crossed_the_one_with_the_lower_key_stays() {
    let mut probe = crossed("call-cross-stays", "0A:01", offer("0B:01", true));
    probe.after(4, |qml| {
        let ours = call!(qml, "state");
        qml.record("after", ours.clone());
        // Peer made way: ends theirs, takes ours.
        script(&format!("giveup {}", theirs(&ours, 1)));
    });
    probe.after(1, |qml| {
        let ours = call!(qml, "state");
        qml.record("over", ours.clone());
        call!(
            qml,
            "answered",
            u32::try_from(number(&ours)).unwrap_or_default()
        );
        qml.record("taken", call!(qml, "state"));
        call!(qml, "hangUp");
    });
    probe.after(1, |qml| qml.record("said", call!(qml, "said")));
    probe.run();
    let ours = probe.value("ours");
    let steps = format!("{:?}", probe.steps());
    assert_eq!(named(&ours), "calling", "{steps}");
    assert_eq!(probe.value("after"), ours, "{steps}");
    assert_eq!(probe.value("over"), ours, "their half ended ours. {steps}");
    assert_eq!(named(&probe.value("taken")), "connecting", "{steps}");
    assert_eq!(
        probe.value("said"),
        "ended:hung-up;",
        "their half of a call that came about was announced as missed. {steps}"
    );
}

#[test]
fn a_call_that_stays_but_goes_unanswered_leaves_theirs_missed() {
    let mut probe = crossed("call-cross-missed", "0A:01", offer("0B:01", true));
    probe.after(4, |qml| {
        script(&format!("giveup {}", theirs(&call!(qml, "state"), 1)));
    });
    probe.after(1, |qml| qml.record("during", call!(qml, "said")));
    probe.after(0, |qml| qml.record("ended", call!(qml, "hangUp")));
    probe.after(1, |qml| qml.record("said", call!(qml, "said")));
    probe.run();
    assert_eq!(probe.value("during"), "", "{:?}", probe.steps());
    assert_eq!(probe.value("said"), "ended:hung-up;missed;");
}

#[test]
fn a_call_that_stays_but_that_no_one_takes_gives_way_after_all() {
    let mut probe = crossed("call-cross-deaf", "0A:01", offer("0B:01", true));
    probe.after(0, |qml| {
        call!(qml, "limit", 4000_u32);
    });
    probe.after(3, |qml| qml.record("first", call!(qml, "state")));
    until_state(&mut probe, "after", |state| state.ends_with("|in"));
    probe.run();
    let ours = probe.value("ours");
    assert_eq!(probe.value("first"), ours, "{:?}", probe.steps());
    assert_eq!(
        probe.value("after"),
        format!("starting|{}|in", theirs(&ours, 1)),
        "{:?}",
        probe.steps()
    );
    assert_eq!(ended(&probe), [number(&ours)]);
}

#[test]
fn and_the_other_makes_way_and_is_answered_with() {
    let mut probe = crossed("call-cross-yields", "0B:01", offer("0A:01", true));
    until_state(&mut probe, "after", |state| state.ends_with("|in"));
    until_page(&mut probe);
    probe.after(1, |qml| qml.record("said", call!(qml, "said")));
    probe.run();
    let steps = format!("{:?}", probe.steps());
    let ours = probe.value("ours");
    assert_eq!(
        probe.value("after"),
        format!("starting|{}|in", theirs(&ours, 1)),
        "{steps}"
    );
    let url = probe.value("url");
    let (_, command) = url.split_once('#').expect("a command");
    assert_eq!(payload_of(command, "acceptCall"), offer("0A:01", true));
    assert_eq!(
        probe.value("media"),
        "true|true|true|true",
        "camera, its side or the microphone was not left as set for the call placed. {steps}"
    );
    let commands = probe.value("commands");
    assert!(
        commands.contains("\"mute\"") && commands.contains("facing-environment"),
        "{steps}"
    );
    assert_eq!(
        ended(&probe),
        [number(&ours)],
        "the call that made way was not ended, once. {steps}"
    );
    assert_eq!(probe.value("said"), "", "{steps}");
}

/// Theirs over, by core's look or by its event alone.
#[test]
fn either_word_that_theirs_is_over_keeps_ours() {
    for (name, core_says, heard) in [
        ("call-cross-looked", "Missed", false),
        ("call-cross-heard", "Alerting", true),
    ] {
        std::env::set_var("PIIRIT_FAKE_OLD_CALL", core_says);
        let mut probe = placed(name, false, Some(offer("0B:01", true)));
        probe.after(1, move |qml| {
            let theirs = offer("0A:01", true);
            qml.record("ours", call!(qml, "state"));
            call!(qml, "ring", 1, 9100, theirs.as_str(), false);
            if heard {
                call!(qml, "over", 9100);
            }
        });
        probe.after(4, |qml| qml.record("after", call!(qml, "state")));
        probe.run();
        assert_eq!(
            probe.value("after"),
            probe.value("ours"),
            "{name}: {:?}",
            probe.steps()
        );
        std::env::remove_var("PIIRIT_FAKE_OLD_CALL");
    }
}

/// Theirs answered, then hung up, core slow to hear it: that call is not one that waits.
#[test]
fn a_call_made_way_for_does_not_ring_once_hung_up() {
    let hold = std::env::temp_dir().join(format!("piirit-cross-hold-{}", std::process::id()));
    std::env::set_var("PIIRIT_FAKE_HOLD", &hold);
    let mut probe = crossed("call-cross-hung-up", "0B:01", offer("0A:01", true));
    until_state(&mut probe, "after", |state| state.ends_with("|in"));
    until_page(&mut probe);
    let file = hold.clone();
    probe.after(0, move |qml| {
        std::fs::write(&file, "end_call").expect("hold end_call");
        call!(qml, "hangUp");
    });
    probe.after_busy(2, move |qml| {
        qml.record("said", call!(qml, "said"));
        std::fs::remove_file(&hold).ok();
    });
    probe.run();
    assert_eq!(probe.value("said"), "ended:hung-up;", "{:?}", probe.steps());
}

#[test]
fn a_client_without_the_rule_is_made_way_for_whatever_the_keys() {
    let mut probe = crossed("call-cross-other", "0A:01", offer("0B:01", false));
    until_state(&mut probe, "after", |state| state.ends_with("|in"));
    probe.run();
    assert_eq!(named(&probe.value("after")), "starting");
    assert_eq!(ended(&probe), [number(&probe.value("ours"))]);
}

#[test]
fn a_call_not_offered_yet_makes_way() {
    let mut probe = crossed("call-cross-early", "", offer("0B:01", true));
    until_state(&mut probe, "after", |state| state.ends_with("|in"));
    probe.run();
    assert_eq!(named(&probe.value("ours")), "starting");
    assert_eq!(
        named(&probe.value("after")),
        "starting",
        "{:?}",
        probe.steps()
    );
    assert!(ended(&probe).is_empty(), "nothing was placed to end");
}

#[test]
fn a_call_that_takes_over_early_has_a_time_limit_of_its_own() {
    let mut probe = crossed("call-cross-limit", "", offer("0B:01", true));
    // Ours has 45 s since it was placed.
    probe.after(0, |qml| {
        call!(qml, "limit", 500_u32);
    });
    probe.until(1, 20, |qml, last| {
        call!(qml, "said").contains("ended") || last
    });
    probe.after(0, |qml| {
        qml.record("after", call!(qml, "state"));
        qml.record("said", call!(qml, "said"));
    });
    probe.run();
    assert_eq!(probe.value("said"), "ended:failed;", "{:?}", probe.steps());
    assert!(probe.value("after").ends_with("|in"), "{:?}", probe.steps());
}

/// They called and gave up; both reach us as we call them.
#[test]
fn a_call_already_over_does_not_end_ours() {
    for (name, mark) in [("call-cross-over", false), ("call-cross-over-marked", true)] {
        let mut probe = crossed(name, "0B:01", offer("0A:01", mark));
        probe.after(0, |qml| {
            qml.record("still", call!(qml, "state"));
        });
        probe.until(1, 10, |qml, last| {
            let ours = call!(qml, "state");
            let path = std::env::var("PIIRIT_FAKE_SCRIPT").expect("a script");
            if std::path::Path::new(&path).exists() && !last {
                return false;
            }
            script(&format!("giveup {}", theirs(&ours, 1)));
            true
        });
        probe.after(4, |qml| {
            qml.record("after", call!(qml, "state"));
            qml.record("said", call!(qml, "said"));
        });
        probe.run();
        let ours = probe.value("ours");
        assert_eq!(probe.value("after"), ours, "{:?}", probe.steps());
        assert_eq!(probe.value("said"), "", "missed, while we call them back");
        assert!(ended(&probe).is_empty(), "{:?}", probe.steps());
    }
}

/// Our call to chat 1, up; then `dropped` and another call from there, in either order.
fn placed_anew(name: &str, first_dropped: bool) -> Probe {
    let mut probe = placed(name, false, Some("v=0 answer-me".to_owned()));
    probe.after(1, |qml| page(qml, "/state", "connected"));
    probe.after(1, move |qml| {
        qml.record("up", call!(qml, "state"));
        if first_dropped {
            page(qml, "/state", "disconnected");
        } else {
            script("call 1");
        }
    });
    probe.after(1, move |qml| {
        qml.record("between", call!(qml, "state"));
        if first_dropped {
            script("call 1");
        } else {
            page(qml, "/state", "disconnected");
        }
    });
    until_state(&mut probe, "after", |state| state.starts_with("ringing|"));
    probe.after(0, |qml| qml.record("said", call!(qml, "said")));
    probe.run();
    probe
}

#[test]
fn a_caller_who_calls_again_after_a_drop_rings() {
    for (name, first_dropped) in [("call-anew", true), ("call-anew-soon", false)] {
        let probe = placed_anew(name, first_dropped);
        let up = probe.value("up");
        assert!(up.starts_with("connected|"), "{:?}", probe.steps());
        assert_eq!(
            probe.value("between"),
            up.replace(
                "connected",
                if first_dropped {
                    "reconnecting"
                } else {
                    "connected"
                }
            ),
            "a live call was given up for a new one. {:?}",
            probe.steps()
        );
        let after = probe.value("after");
        assert!(
            after.starts_with("ringing|") && after.ends_with("|in"),
            "{:?}",
            probe.steps()
        );
        assert_eq!(
            probe.value("said"),
            format!("ended:remote;ringing:{};", number(&after)),
            "{:?}",
            probe.steps()
        );
        assert_eq!(ended(&probe), [number(&up)], "{:?}", probe.steps());
    }
}

/// Chat 2 calls during our call to chat 1; `gives_up` before that ends.
fn another_calls(name: &str, gives_up: bool) -> Probe {
    let mut probe = placed(name, false, Some("v=0 answer-me".to_owned()));
    probe.after(1, |qml| {
        page(qml, "/state", "connected");
        script("call 2");
    });
    probe.after(1, move |qml| {
        qml.record("during", call!(qml, "state"));
        if gives_up {
            let theirs = number(&call!(qml, "state")).saturating_add(1);
            script(&format!("giveup {theirs}"));
        }
    });
    probe.after(1, |qml| qml.record("ended", call!(qml, "hangUp")));
    probe.after(1, |qml| {
        qml.record("after", call!(qml, "state"));
        qml.record("said", call!(qml, "said"));
    });
    probe.run();
    probe
}

#[test]
fn someone_else_still_calling_when_the_call_ends_rings_then() {
    let probe = another_calls("call-waiting", false);
    let during = probe.value("during");
    assert!(during.starts_with("connected|"), "{:?}", probe.steps());
    let theirs = number(&during) + 1;
    assert_eq!(probe.value("after"), format!("ringing|{theirs}|in"));
    assert_eq!(
        probe.value("said"),
        format!("ended:hung-up;ringing:{theirs};"),
        "{:?}",
        probe.steps()
    );
}

#[test]
fn someone_else_who_gave_up_meanwhile_is_missed_and_does_not_ring() {
    let probe = another_calls("call-waiting-gone", true);
    assert!(
        probe.value("after").starts_with("ended|"),
        "{:?}",
        probe.steps()
    );
    assert_eq!(probe.value("said"), "missed;ended:hung-up;");
}

/// Live call, same peer calls again; link gone for two seconds, back, gone for good. Only the
/// last one counts.
#[test]
fn a_blip_does_not_end_a_call_for_one_that_waits() {
    let dropped = std::rc::Rc::new(std::cell::Cell::new(None::<std::time::Instant>));
    let mut probe = placed("call-blip", false, Some("v=0 answer-me".to_owned()));
    probe.after(1, |qml| {
        page(qml, "/state", "connected");
        script("call 1");
    });
    probe.after(1, |qml| page(qml, "/state", "disconnected"));
    probe.after(2, |qml| {
        qml.record("gone", call!(qml, "state"));
        page(qml, "/state", "connected");
    });
    let at = std::rc::Rc::clone(&dropped);
    probe.after(1, move |qml| {
        qml.record("back", call!(qml, "state"));
        at.set(Some(std::time::Instant::now()));
        page(qml, "/state", "disconnected");
    });
    probe.until(1, 30, move |qml, last| {
        if call!(qml, "said").is_empty() && !last {
            return false;
        }
        let lasted = dropped.get().map_or(0, |at| at.elapsed().as_millis());
        qml.record("lasted", lasted.to_string());
        true
    });
    probe.run();
    assert_eq!(named(&probe.value("gone")), "reconnecting");
    assert_eq!(named(&probe.value("back")), "connected");
    let lasted: u128 = probe.value("lasted").parse().expect("a time");
    assert!(lasted >= 5000, "given up after {lasted} ms");
}

/// Chat 2 waits, chat 1 drops and calls anew: 1 rings, then 2, camera as switched for each.
#[test]
fn each_call_that_waits_gets_its_turn() {
    let mut probe = placed("call-turns", false, Some("v=0 answer-me".to_owned()));
    probe.after(1, |qml| {
        page(qml, "/state", "connected");
        script("video 2");
    });
    probe.until(1, 10, |qml, last| {
        let dark = call!(qml, "film", false);
        if dark == "0" && !last {
            return false;
        }
        qml.record("up", call!(qml, "state"));
        qml.record("dark", dark);
        page(qml, "/state", "disconnected");
        script("video 1");
        true
    });
    until_state(&mut probe, "first", |state| state.starts_with("ringing|"));
    probe.after(0, |qml| {
        qml.record("first-media", call!(qml, "media"));
        call!(qml, "hangUp");
    });
    until_state(&mut probe, "second", |state| state.starts_with("ringing|"));
    probe.after(0, |qml| qml.record("second-media", call!(qml, "media")));
    probe.run();
    let up = probe.value("up");
    let steps = format!("{:?}", probe.steps());
    assert_eq!(
        probe.value("first"),
        format!("ringing|{}|in", theirs(&up, 2)),
        "{steps}"
    );
    assert_eq!(
        probe.value("second"),
        format!("ringing|{}|in", theirs(&up, 1)),
        "{steps}"
    );
    assert_eq!(probe.value("dark"), theirs(&up, 1).to_string());
    assert_eq!(probe.value("first-media"), "true|false|false|true");
    assert_eq!(probe.value("second-media"), "false|false|false|true");
}

/// Ours taken before we looked at theirs: theirs is no call missed, nor one to ring later,
/// ended there or not.
#[test]
fn a_crossing_call_is_moot_once_ours_is_taken() {
    for (name, ends) in [("call-cross-moot", true), ("call-cross-moot-rings", false)] {
        let mut probe = crossed(name, "0B:01", offer("0A:01", true));
        probe.until(1, 10, |_, last| {
            let path = std::env::var("PIIRIT_FAKE_SCRIPT").expect("a script");
            !std::path::Path::new(&path).exists() || last
        });
        probe.after(0, move |qml| {
            let ours = call!(qml, "state");
            qml.record("ours-taken", ours.clone());
            call!(
                qml,
                "answered",
                u32::try_from(number(&ours)).unwrap_or_default()
            );
            if ends {
                script(&format!("giveup {}", theirs(&ours, 1)));
            }
        });
        probe.after(3, |qml| {
            qml.record("after", call!(qml, "state"));
            call!(qml, "hangUp");
        });
        probe.after(1, |qml| qml.record("said", call!(qml, "said")));
        probe.run();
        let steps = format!("{:?}", probe.steps());
        assert_eq!(probe.value("ours-taken"), probe.value("ours"), "{steps}");
        assert_eq!(named(&probe.value("after")), "connecting", "{steps}");
        assert_eq!(probe.value("said"), "ended:hung-up;", "{steps}");
    }
}

/// First in line gave up unheard (core can't tell of it): next one's turn.
#[test]
fn a_waiting_call_gone_unheard_does_not_block_the_next() {
    let mut probe = placed("call-line", false, Some("v=0 answer-me".to_owned()));
    probe.after(1, |qml| {
        page(qml, "/state", "connected");
        call!(qml, "ring", 3, 9100, "v=0", false);
        script("call 2");
    });
    probe.after(1, |qml| {
        call!(qml, "hangUp");
    });
    until_state(&mut probe, "next", |state| state.starts_with("ringing|"));
    probe.run();
    assert_eq!(
        named(&probe.value("next")),
        "ringing",
        "{:?}",
        probe.steps()
    );
}

/// Waiting call answered on another device.
#[test]
fn a_waiting_call_taken_elsewhere_does_not_ring() {
    let mut probe = placed("call-taken", false, Some("v=0 answer-me".to_owned()));
    probe.after(1, |qml| {
        page(qml, "/state", "connected");
        script("call 2");
    });
    probe.after(1, |qml| {
        let theirs = theirs(&call!(qml, "state"), 1);
        call!(qml, "elsewhere", u32::try_from(theirs).unwrap_or_default());
        call!(qml, "hangUp");
    });
    probe.after(2, |qml| qml.record("said", call!(qml, "said")));
    probe.run();
    assert_eq!(probe.value("said"), "ended:hung-up;", "{:?}", probe.steps());
}

#[test]
fn a_caller_who_starts_anew_while_ringing_rings_with_the_new_call() {
    let mut probe = Probe::new("call-ring-anew")
        .env("PIIRIT_FAKE_OLD_CALL", "Missed")
        .core()
        .start()
        .load(PROBE_QML);
    probe.after(1, |qml| {
        qml.record("first", call!(qml, "ring", 1, 9100, "v=0 first", false));
        qml.record("second", call!(qml, "ring", 1, 9101, "v=0 second", true));
        // Camera of a video call, off before it is answered.
        qml.record("video", call!(qml, "media"));
        call!(qml, "camera", false);
        qml.record("third", call!(qml, "ring", 1, 9102, "v=0 third", true));
        qml.record("camera-off", call!(qml, "media"));
        qml.record("old-over", call!(qml, "over", 9101));
    });
    probe.after(1, |qml| qml.record("said", call!(qml, "said")));
    probe.run();
    assert_eq!(probe.value("first"), "ringing|9100|in");
    assert_eq!(probe.value("second"), "ringing|9101|in");
    assert_eq!(probe.value("video"), "true|false|false|true");
    assert_eq!(probe.value("third"), "ringing|9102|in");
    assert_eq!(
        probe.value("camera-off"),
        "false|false|false|true",
        "the camera came back on with the next ring"
    );
    assert_eq!(probe.value("old-over"), "ringing|9102|in");
    assert_eq!(
        probe.value("said"),
        "ringing:9100;ringing:9101;ringing:9102;"
    );
}
