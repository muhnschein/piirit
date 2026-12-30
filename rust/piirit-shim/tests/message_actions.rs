//! Message menu sends: reply carries quote; delete and resend name their message.
//!
//! Delete is two calls: this account's devices, or other ends too. Reader's choice must reach core
//! intact. Choice made on page (`qml_delete_choice`).

use serde_json::Value;

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string lastError: ''
        ChatMessages { id: chat; account_id: 1; chat_id: 1
                       onError: lastError = message }
        // A second view of the same chat, standing in for the other end:
        // what it sends arrives at `chat` as someone else's message.
        ChatMessages { id: other; account_id: 1; chat_id: 1 }
        Connections {
            target: core
            onCore_event: {
                chat.handle_event(context_id, kind, payload_json)
                other.handle_event(context_id, kind, payload_json)
            }
        }
        function reply() {
            chat.quoted_message_id = 1
            chat.send('answering that')
        }
        // A reply the core refuses. The quote has to survive it: the reader
        // picked a message to answer, and a send that never happened is no
        // reason to drop it.
        function replyAndFail() {
            chat.quoted_message_id = 2
            chat.send('please fail')
        }
        function stillQuoting() { return '' + chat.quoted_message_id }
        // The reader is up in the history, not looking at the newest. The
        // far end is too, so only catching up can mark this read.
        function arrive() {
            chat.reading_history = true
            other.reading_history = true
            other.send('from them')
        }
        function catchUp() { chat.mark_seen_all() }
        // A deletion changes the id list, which is what makes the model
        // reload rather than append -- the other path that marks messages
        // read, and must not while the reader is up in the history.
        function forceReload() { chat.delete_message(1) }
        function remove() { chat.delete_message(2) }
        // The other kind: this account's own message, gone from
        // everybody's phone rather than from this one. 101 is the reply
        // sent above -- the fake core numbers what it is sent from 101,
        // above the ids it seeds a chat with.
        function removeEverywhere() { chat.delete_message_for_all(101) }
        function retry() { chat.resend_message(1) }
        function count() { return '' + chat.count }
        function error() { return lastError }
    }
";

#[test]
fn a_reply_carries_its_quote_and_the_rest_name_their_message() {
    let mut probe = Probe::new("message-actions").core().start();

    probe.after(1, move |qml| qml.load(PROBE_QML));
    probe.after(2, move |qml| {
        qml.record("loaded", call!(qml, "count"));
        call!(qml, "reply");
    });
    probe.after(2, move |qml| {
        // Read after send answered: quote clears only when message gone; failed send keeps
        // reply.
        qml.record("quote-cleared", call!(qml, "stillQuoting"));
        qml.record("after-reply", call!(qml, "count"));
        call!(qml, "replyAndFail");
    });
    probe.after(1, move |qml| {
        qml.record("quote-after-failure", call!(qml, "stillQuoting"));
        call!(qml, "remove");
    });
    probe.after(2, move |qml| {
        qml.record("after-delete", call!(qml, "count"));
        call!(qml, "retry");
        call!(qml, "arrive");
    });

    probe.after(2, move |qml| {
        call!(qml, "forceReload");
    });

    probe.after(2, move |qml| {
        call!(qml, "catchUp");
        call!(qml, "removeEverywhere");
    });
    probe.after(2, move |qml| qml.record("error", call!(qml, "error")));

    probe.run();

    assert_outcome(&probe);
}

/// Wire calls, and what they did to model.
fn assert_outcome(probe: &Probe) {
    let calls = probe.calls();
    let steps = probe.steps();
    let value = |label: &str| probe.value(label);
    let params_of = |method: &str| -> Vec<Value> {
        calls
            .iter()
            .filter(|(name, _)| name == method)
            .map(|(_, params)| params.clone())
            .collect()
    };
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
    let context = format!("steps: {steps:?}, calls: {names:?}");

    assert_eq!(value("loaded"), "2", "the chat did not load. {context}");

    // misc_send_msg's last param: quoted message.
    let sends = params_of("misc_send_msg");
    assert_eq!(
        sends.first().and_then(|params| params.pointer("/6")),
        Some(&serde_json::json!(1)),
        "the reply did not carry the message it answers: {sends:?}. {context}"
    );
    assert_eq!(
        value("quote-cleared"),
        "0",
        "the quote outlived the reply that used it. {context}"
    );
    assert_eq!(
        value("quote-after-failure"),
        "2",
        "a send the core refused took the reply's quote with it, so trying \
         again sends an unquoted message and says nothing about it. {context}"
    );
    assert_eq!(
        value("after-reply"),
        "3",
        "the reply is not in the chat. {context}"
    );

    // Two deletions: menu's, and one forcing reload.
    assert!(
        params_of("delete_messages").contains(&serde_json::json!([1, [2]])),
        "deleting did not name its message. {context}"
    );
    assert_eq!(
        value("after-delete"),
        "2",
        "a deleted message stayed in the chat. {context}"
    );
    assert_eq!(
        params_of("resend_messages"),
        vec![serde_json::json!([1, [1]])],
        "resending did not name its message. {context}"
    );
    // Reply deleted the other way: core's `delete_messages_for_all`, asks other ends to delete
    // too.
    assert_eq!(
        params_of("delete_messages_for_all"),
        vec![serde_json::json!([1, [101]])],
        "deleting for everyone did not reach the core as the call that \
         means it. {context}"
    );
    // Resend leaves id list alone: sync fetches nothing. Without explicit re-read row keeps
    // failed state.
    let refetched_after_resend = calls
        .iter()
        .skip_while(|(name, _)| name != "resend_messages")
        .any(|(name, params)| {
            name == "get_messages" && params.pointer("/1") == Some(&serde_json::json!([1]))
        });
    assert!(
        refetched_after_resend,
        "the resent message was never re-read, so its row still shows as \
         failed and still offers Send again. {context}"
    );
    assert!(
        value("error").contains("could not send"),
        "the refused send did not reach the page, got {:?}. {context}",
        value("error")
    );

    // A message arriving while the reader is up in the history is not read
    // yet: marking it so loses its unread badge in the chat list too. The
    // marker step splits the calls into before and after catching up.
    let seen_ids: Vec<Vec<u64>> = calls
        .iter()
        .filter(|(name, _)| name == "markseen_msgs")
        .filter_map(|(_, params)| params.pointer("/1").and_then(Value::as_array).cloned())
        .map(|ids| ids.iter().filter_map(Value::as_u64).collect())
        .collect();
    // 102 is what far end sent while reader was up in history.
    let arrived: Vec<&Vec<u64>> = seen_ids.iter().filter(|ids| ids.contains(&102)).collect();
    assert_eq!(
        arrived.len(),
        1,
        "a message arriving out of sight was marked read {} times rather than \
         once, when the reader caught up: {seen_ids:?}. {context}",
        arrived.len()
    );
}
