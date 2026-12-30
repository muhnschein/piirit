//! Reacting to a message: tap sends; row shows core's answer.
//! Same emoji removes; other replaces (one per person). Fake seeds other end's reaction.

use serde_json::{json, Value};

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string lastError: ''
        ChatMessages { id: chat; account_id: 1; chat_id: 1
                       onError: lastError = message }
        Connections {
            target: core
            onCore_event: chat.handle_event(context_id, kind, payload_json)
        }
        // The rows, read the way a delegate reads them.
        Repeater {
            id: rows
            model: chat.rows
            Item {
                property int mid: model.message_id
                property string chips: model.reactions
                property string mine: model.my_reaction
            }
        }
        function count() { return '' + chat.count }
        function chipsOf(index) {
            var row = rows.itemAt(index)
            return row ? row.chips : 'no-row'
        }
        function mineOn(index) {
            var row = rows.itemAt(index)
            return row ? row.mine : 'no-row'
        }
        function thumbsUp() { chat.react(1, '👍') }
        function heart() { chat.react(1, '❤️') }
        // Nothing to send: neither an empty reaction nor one on no message.
        function nothing() { chat.react(1, '  '); chat.react(0, '👍') }
        function error() { return lastError }
    }
";

#[test]
fn a_tap_reacts_a_second_takes_it_off_and_another_emoji_replaces_it() {
    let mut probe = Probe::new("reactions")
        // Ada already reacted to first message.
        .env("PIIRIT_FAKE_REACTED", "1")
        .core()
        .start();

    probe.after(1, move |qml| qml.load(PROBE_QML));
    probe.after(2, move |qml| {
        qml.record("loaded", call!(qml, "count"));
        qml.record("theirs", call!(qml, "chipsOf", 0));
        qml.record("mine-before", call!(qml, "mineOn", 0));
        qml.record("untouched", call!(qml, "chipsOf", 1));
        call!(qml, "nothing");
        call!(qml, "thumbsUp");
    });
    probe.after(2, move |qml| {
        qml.record("joined", call!(qml, "chipsOf", 0));
        qml.record("mine-after", call!(qml, "mineOn", 0));
        // Same emoji again.
        call!(qml, "thumbsUp");
    });
    probe.after(2, move |qml| {
        qml.record("taken-off", call!(qml, "chipsOf", 0));
        qml.record("mine-gone", call!(qml, "mineOn", 0));
        call!(qml, "heart");
    });
    probe.after(2, move |qml| {
        qml.record("replaced", call!(qml, "chipsOf", 0));
        qml.record("mine-heart", call!(qml, "mineOn", 0));
        qml.record("error", call!(qml, "error"));
    });

    probe.run();

    assert_outcome(&probe);
}

fn assert_outcome(probe: &Probe) {
    let calls = probe.calls();
    let steps = probe.steps();
    let value = |label: &str| probe.value(label);
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
    let context = format!("steps: {steps:?}, calls: {names:?}");
    let chips =
        |label: &str| -> Vec<Value> { serde_json::from_str(&value(label)).unwrap_or_default() };

    assert_eq!(value("loaded"), "2", "the chat did not load. {context}");
    assert_eq!(
        chips("theirs"),
        vec![json!({"emoji": "👍", "count": 1, "self": false})],
        "the other end's reaction is not on the row, or is marked as ours. {context}"
    );
    assert_eq!(
        value("mine-before"),
        "",
        "a row nobody here reacted to claims a reaction of ours. {context}"
    );
    assert_eq!(
        value("untouched"),
        "",
        "a message nobody reacted to shows reactions. {context}"
    );

    let sent: Vec<Value> = calls
        .iter()
        .filter(|(name, _)| name == "send_reaction")
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(
        sent,
        vec![
            json!([1, 1, ["👍"]]),
            json!([1, 1, []]),
            json!([1, 1, ["❤️"]]),
        ],
        "the taps did not send what they meant: a reaction, then none, then \
         another -- and nothing for an empty emoji or no message. {context}"
    );

    assert_eq!(
        chips("joined"),
        vec![json!({"emoji": "👍", "count": 2, "self": true})],
        "our reaction did not join the other end's on the same chip. {context}"
    );
    assert_eq!(
        value("mine-after"),
        "👍",
        "the row does not know the reaction is ours. {context}"
    );
    assert_eq!(
        chips("taken-off"),
        vec![json!({"emoji": "👍", "count": 1, "self": false})],
        "a second tap on the same emoji did not take ours off. {context}"
    );
    assert_eq!(value("mine-gone"), "", "{context}");
    // Most frequent first, ties by emoji: core's order, fake keeps it; heart before thumb.
    assert_eq!(
        chips("replaced"),
        vec![
            json!({"emoji": "❤️", "count": 1, "self": true}),
            json!({"emoji": "👍", "count": 1, "self": false}),
        ],
        "a different emoji did not go on beside the other end's. {context}"
    );
    assert_eq!(value("mine-heart"), "❤️", "{context}");

    // Re-read after answer: instant tap feedback.
    let refetches = calls
        .iter()
        .filter(|(name, params)| {
            name == "get_messages" && params.pointer("/1") == Some(&json!([1]))
        })
        .count();
    assert!(
        refetches >= 3,
        "message 1 was re-read {refetches} times after three reactions, so a \
         tap does not show until the core's event arrives. {context}"
    );
    assert_eq!(value("error"), "", "{context}");
}
