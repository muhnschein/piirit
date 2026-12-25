//! Chat-list model: cost of a message arriving in one chat. One row moves, or rebuild?

use serde_json::Value;

mod common;
use common::{call, Probe};

/// `Repeater` reads row order: `QAbstractListModel` gives JS nothing; a real view proves it.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatList { id: chats; account_id: 1 }
        // Sending is how a chat gets bumped; the fake core moves the chat
        // it sent to and announces it, as the real one does.
        ChatMessages { id: chatTwo; account_id: 1; chat_id: 2 }
        Repeater {
            id: rows
            model: chats.rows
            Item { property int cid: model.chat_id }
        }
        Connections {
            target: core
            onCore_event: chats.handle_event(context_id, kind, payload_json)
        }
        function order() {
            var out = ''
            for (var i = 0; i < rows.count; i++) { out += rows.itemAt(i).cid + ',' }
            return out
        }
        function bump() { chatTwo.send('bump') }
        // What the core sends beside every message, every message sent
        // and every draft saved: the order may have changed, and no row.
        function reorder() { chats.handle_event(1, 'ChatlistChanged', '{}') }
    }
";

#[test]
fn a_message_moves_one_row_instead_of_rebuilding_the_list() {
    let mut probe = Probe::new("chat-list").core().start();

    probe.after(1, move |qml| qml.load(PROBE_QML));

    probe.after(2, move |qml| {
        qml.record("first", call!(qml, "order"));
        // Message in chat 2 moves it to top.
        qml.ask("bump", &[]);
    });

    probe.after(3, move |qml| {
        qml.record("second", call!(qml, "order"));
        qml.ask("reorder", &[]);
    });

    probe.settle(2);

    probe.run();
    let (first_order, second_order) = (probe.value("first"), probe.value("second"));

    let calls = probe.calls();
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();

    assert_eq!(
        first_order, "1,2,",
        "the list did not load in the core's order. Calls were: {names:?}"
    );
    assert_eq!(
        second_order, "2,1,",
        "a message in chat 2 did not move it to the top. Calls were: {names:?}"
    );

    // Reorder refetched only changed chat; rebuild would ask for both.
    let fetches: Vec<usize> = calls
        .iter()
        .filter(|(name, _)| name == "get_chatlist_items_by_entries")
        .map(|(_, params)| {
            params
                .pointer("/1")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .collect();
    assert_eq!(
        fetches.first(),
        Some(&2),
        "the initial load did not fetch both chats in one call: {fetches:?}"
    );
    assert_eq!(
        fetches.last(),
        Some(&1),
        "the reorder refetched more than the chat that changed: {fetches:?}"
    );

    // Bare `ChatlistChanged` relisted chats, read none: rows held, none changed.
    let last_listing = names
        .iter()
        .rposition(|name| *name == "get_chatlist_entries");
    let last_fetch = names
        .iter()
        .rposition(|name| *name == "get_chatlist_items_by_entries");
    assert!(
        last_listing > last_fetch,
        "a change of order alone was not listed, or re-read rows: {names:?}"
    );
}
