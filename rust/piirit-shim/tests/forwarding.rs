//! Forwarding a message into another chat.
//!
//! Copy asked of core with destination. Picker lists only chats core accepts forwards into.

use serde_json::Value;

mod common;
use common::Probe;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: messages; account_id: 1; chat_id: 2 }
        // What the picker page builds: only chats a forward can land in.
        ChatList { id: picker; account_id: 1; for_forwarding: true }
        function forward() { messages.forward_to(11, 5) }
    }
";

#[test]
fn a_forward_names_its_destination_and_the_picker_asks_for_valid_ones() {
    let mut probe = Probe::new("forwarding").core().start();

    probe.after(1, move |qml| qml.load(PROBE_QML));

    probe.after(2, move |qml| {
        qml.ask("forward", &[]);
    });

    probe.settle(3);

    probe.run();

    let calls = probe.calls();

    let forward = calls
        .iter()
        .find(|(method, _)| method == "forward_messages")
        .map(|(_, params)| params.clone());
    let Some(params) = forward else {
        panic!(
            "forwarding asked the core nothing. calls: {:?}",
            calls.iter().map(|(name, _)| name).collect::<Vec<_>>()
        );
    };
    // (accountId, messageIds, destinationChatId).
    assert_eq!(
        params.get(0).and_then(Value::as_u64),
        Some(1),
        "the forward was sent for the wrong account: {params:?}"
    );
    assert_eq!(
        params.get(1).and_then(Value::as_array).map(Vec::len),
        Some(1),
        "the forward did not carry exactly the message asked for: {params:?}"
    );
    assert_eq!(
        params
            .get(1)
            .and_then(Value::as_array)
            .and_then(|ids| ids.first())
            .and_then(Value::as_u64),
        Some(11),
        "the forward carried the wrong message: {params:?}"
    );
    assert_eq!(
        params.get(2).and_then(Value::as_u64),
        Some(5),
        "the forward did not name the chat it was going to, so it would \
         land back where it started: {params:?}"
    );

    // `DC_GCL_FOR_FORWARDING`: picker can't offer a chat core would refuse.
    let asked_for_forwarding = calls
        .iter()
        .filter(|(method, _)| method == "get_chatlist_entries")
        .any(|(_, params)| {
            params
                .get(1)
                .and_then(Value::as_u64)
                .is_some_and(|flags| flags & 0x08 != 0)
        });
    assert!(
        asked_for_forwarding,
        "the picker asked for an ordinary chat list, so it can offer \
         destinations a forward would be refused by"
    );
}
