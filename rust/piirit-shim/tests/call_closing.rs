//! Call over: its page stays a moment to play the end's sound, core told at once.

mod common;

use common::http::{api_of, authority_of, body_of, get, post};
use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        Call { id: call }
        function place() { return '' + call.place(1, 1, false, false) }
        function placed(video, camera) {
            call.place(1, 1, video, camera)
            return call.state + ' ' + call.has_video + ' ' + call.camera
        }
        function url() { return call.url }
        function limit(ms) { call.limit_ms = ms; return '' }
        function ring() {
            call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: 9100, chat_id: 1,
                place_call_info: 'v=0', has_video: false
            }))
            call.answer()
            return look()
        }
        function hangUp() { call.hang_up(); return look() }
        function look() {
            return [call.state, call.end_reason, call.closing ? 'closing' : 'closed',
                    call.url === '' ? 'no-page' : 'page',
                    call.lasted > 0 ? 'lasted' : 'never'].join(' ')
        }
        function over() {
            call.handle_event(1, 'CallEnded', JSON.stringify({
                kind: 'CallEnded', msg_id: call.message_id, chat_id: 1
            }))
            return look()
        }
    }
";

fn commands(url: &str) -> String {
    let asked = format!("{}/commands", api_of(url));
    body_of(&get(&authority_of(url), &asked)).to_owned()
}

/// Connected, unless `answer` is off: then `step`.
fn in_call(name: &str, answer: bool, step: impl Fn(&Qml, &str) + 'static) -> Probe {
    let mut probe = Probe::new(name).core().start().load(PROBE_QML);
    probe.until(1, 30, |qml, last| {
        if !common::ready(qml.core()) && !last {
            return false;
        }
        call!(qml, "place");
        true
    });
    probe.until(1, 30, move |qml, last| {
        let url = call!(qml, "url");
        if url.is_empty() && !last {
            return false;
        }
        let offer = if answer { "v=0 answer-me" } else { "v=0" };
        let (authority, api) = (authority_of(&url), api_of(&url));
        post(&authority, &format!("{api}/start"), offer);
        true
    });
    probe.after(1, move |qml| {
        let url = call!(qml, "url");
        if answer {
            let (authority, api) = (authority_of(&url), api_of(&url));
            commands(&url);
            post(&authority, &format!("{api}/state"), "connected");
        }
    });
    probe.after(1, move |qml| step(qml, &call!(qml, "url")));
    probe
}

fn ends_told(probe: &Probe) -> usize {
    let methods = probe.methods();
    methods.iter().filter(|name| *name == "end_call").count()
}

/// Page's time is up.
fn closed(probe: &mut Probe) {
    probe.until(1, 20, |qml, last| {
        let look = call!(qml, "look");
        if look.contains("closing") && !last {
            return false;
        }
        qml.record("later", look);
        true
    });
}

#[test]
fn the_page_stays_to_sound_a_hang_up_there() {
    let mut probe = in_call("closing-remote", true, |qml, url| {
        qml.record("over", call!(qml, "over"));
        qml.record("told", commands(url));
    });
    closed(&mut probe);
    probe.run();
    assert_eq!(probe.value("over"), "ended remote closing page lasted");
    assert_eq!(probe.value("told"), "[\"over-ended\"]");
    assert_eq!(probe.value("later"), "ended remote closed no-page lasted");
    assert_eq!(ends_told(&probe), 0, "core said it itself");
}

#[test]
fn a_failed_link_ends_the_call_in_core_while_its_sound_plays() {
    let mut probe = in_call("closing-lost", true, |qml, url| {
        // Page stays: core must not wait for it to go.
        call!(qml, "limit", 60_000_u32);
        let (authority, api) = (authority_of(url), api_of(url));
        post(&authority, &format!("{api}/state"), "failed");
    });
    probe.until(1, 20, |qml, last| {
        let journal = std::env::var("PIIRIT_FAKE_JOURNAL").unwrap_or_default();
        let said = std::fs::read_to_string(journal).unwrap_or_default();
        if !said.contains("end_call") && !last {
            return false;
        }
        qml.record("core", said.contains("end_call").to_string());
        qml.record("over", call!(qml, "look"));
        qml.record("told", commands(&call!(qml, "url")));
        true
    });
    probe.run();
    assert_eq!(probe.value("core"), "true", "other end waits for the page");
    assert_eq!(probe.value("over"), "ended lost closing page lasted");
    assert_eq!(probe.value("told"), "[\"over-lost\"]");
    assert_eq!(ends_told(&probe), 1);
}

#[test]
fn a_hang_up_here_takes_the_page_at_once() {
    let mut probe = in_call("closing-here", true, |qml, _| {
        qml.record("over", call!(qml, "hangUp"));
    });
    probe.run();
    assert_eq!(probe.value("over"), "ended hung-up closed no-page lasted");
}

#[test]
fn a_page_still_coming_up_goes_at_once() {
    let mut probe = Probe::new("closing-early").core().start().load(PROBE_QML);
    probe.until(1, 30, |qml, last| common::ready(qml.core()) || last);
    probe.after(0, |qml| qml.record("answered", call!(qml, "ring")));
    probe.until(1, 30, |qml, last| {
        if call!(qml, "url").is_empty() && !last {
            return false;
        }
        qml.record("up", call!(qml, "look"));
        qml.record("over", call!(qml, "over"));
        true
    });
    probe.run();
    assert_eq!(probe.value("up"), "starting  closed page never");
    // Its mic would open after the end.
    assert_eq!(probe.value("over"), "ended remote closed no-page never");
}

#[test]
fn a_call_turned_down_there_soon_is_declined() {
    let mut probe = in_call("closing-rejected", false, |qml, _| {
        qml.record("over", call!(qml, "over"));
    });
    probe.run();
    assert_eq!(probe.value("over"), "ended rejected closing page never");
}

#[test]
fn the_next_call_does_not_wait_for_the_sound() {
    let mut probe = in_call("closing-next", true, |qml, url| {
        call!(qml, "limit", 1000_u32);
        call!(qml, "over");
        call!(qml, "limit", 0_u32);
        qml.record("placed", call!(qml, "place"));
        qml.record("old", url.to_owned());
        qml.record("next", call!(qml, "look"));
    });
    probe.until(1, 30, |qml, last| !call!(qml, "url").is_empty() || last);
    // Old page's time is up by then.
    probe.after(2, |qml| {
        qml.record("later", call!(qml, "look"));
        qml.record("url", call!(qml, "url"));
    });
    probe.run();
    assert_eq!(probe.value("placed"), "true");
    assert_eq!(probe.value("next"), "starting  closed no-page never");
    assert_eq!(probe.value("later"), "starting  closed page never");
    assert_ne!(probe.value("url"), probe.value("old"));
}

/// No core: over at once, and next "Call again" goes by what is left here.
#[test]
fn a_call_that_cannot_start_keeps_the_camera_as_asked_for() {
    let mut probe = Probe::new("closing-no-core").core().load(PROBE_QML);
    probe.after(0, |qml| {
        for (video, camera, then) in [
            (true, false, "ended true false"),
            (true, true, "ended true true"),
            (false, true, "ended false false"),
        ] {
            assert_eq!(call!(qml, "placed", video, camera), then);
        }
        qml.record("done", "yes");
    });
    probe.run();
    assert_eq!(probe.value("done"), "yes");
}
