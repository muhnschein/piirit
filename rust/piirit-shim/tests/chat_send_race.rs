//! Sent row lands once, even if core announces it before send reply.

use qmetaobject::*;
use serde_json::Value;

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: chat; account_id: 1; chat_id: 1 }
        Connections {
            target: core
            onCore_event: chat.handle_event(context_id, kind, payload_json)
        }
        function count() { return chat.count }
        function send(text) { chat.send(text) }
    }
";

#[test]
fn a_send_announced_before_it_is_answered_lands_once() {
    let probe = Probe::new("send-race");
    let gate = probe.temp().join("send-gate");
    // Reply held till event's row landed: event first, not by clock.
    let mut probe = probe.env("PIIRIT_FAKE_SEND_GATE", &gate).core().start();

    probe.after(1, move |qml| qml.load(PROBE_QML));
    let held = gate.clone();
    probe.after(2, move |qml| {
        std::fs::write(&held, "").expect("write the send gate");
        call!(qml, "send", "hello");
    });
    // Event's fetch put the row in; then reply let go.
    let held = gate;
    probe.until(1, 30, move |qml, last| {
        let value = qml.ask("count", &[]);
        if u32::from_qvariant(value).unwrap_or_default() < 3 && !last {
            return false;
        }
        std::fs::remove_file(&held).expect("open the send gate");
        true
    });

    probe.after(3, move |qml| {
        let count = u32::from_qvariant(qml.ask("count", &[])).unwrap_or_default();
        qml.record("count", count.to_string());
    });

    probe.run();
    let count_after_send: u32 = probe.value("count").parse().unwrap_or_default();

    let calls = probe.calls();
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();

    // Event won: model fetched new msg before send reply.
    let fetched_after_send = calls
        .iter()
        .skip_while(|(name, _)| name != "misc_send_msg")
        .any(|(name, params)| {
            name == "get_messages"
                && params
                    .pointer("/1")
                    .and_then(Value::as_array)
                    .is_some_and(|ids| !ids.is_empty())
        });
    assert!(
        fetched_after_send,
        "the send's reply won the race, so the duplicate path was never taken: {names:?}"
    );

    // Two seeded + one sent.
    assert_eq!(
        count_after_send, 3,
        "the sent message was added twice: {names:?}"
    );
}
