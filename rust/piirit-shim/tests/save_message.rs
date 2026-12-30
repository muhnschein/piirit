//! Saving a message: core copies it into Saved Messages; unsaving deletes that copy.
//!
//! Row carries both ends (`savedMessageId` on original, `originalMsgId` on copy): menu and
//! footer mark read them. Core announces an unsave only for the copy's chat, so the original's
//! row must be re-read on the answer.

use serde_json::{json, Value};

mod common;
use common::{call, Probe};

/// Chat the fake core calls Saved Messages (`PIIRIT_FAKE_SELF_TALK`).
const SAVED_CHAT: u32 = 7;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string lastError: ''
        property string elsewhere: ''
        ChatMessages { id: chat; account_id: 1; chat_id: 1
                       onError: lastError = message }
        ChatMessages { id: saved; account_id: 1; chat_id: 7
                       onQuote_elsewhere: elsewhere = chat_id + ':' + message_id }
        Connections {
            target: core
            onCore_event: {
                chat.handle_event(context_id, kind, payload_json)
                saved.handle_event(context_id, kind, payload_json)
            }
        }
        Repeater {
            id: rows
            model: chat.rows
            Item {
                property int savedAs: model.saved_message_id
                property int copyOf: model.original_message_id
                property string body: model.text
            }
        }
        Repeater {
            id: copies
            model: saved.rows
            Item {
                property int mid: model.message_id
                property int savedAs: model.saved_message_id
                property int copyOf: model.original_message_id
                property string body: model.text
            }
        }
        function kinds() { return chat.is_self_talk + ' ' + saved.is_self_talk }
        function savedAs() {
            var row = rows.itemAt(0)
            return row ? '' + row.savedAs : 'no-row'
        }
        function copyRows() {
            var parts = []
            for (var i = 0; i < copies.count; i++) {
                var row = copies.itemAt(i)
                parts.push(row.mid + ' copies ' + row.copyOf + ' saved ' + row.savedAs
                           + ' same-text ' + (row.body === rows.itemAt(0).body))
            }
            return parts.join('; ')
        }
        function save() { chat.save_message(1) }
        function unsave() { chat.unsave_message(1) }
        function showOriginal() { saved.show_quoted(copies.itemAt(0).copyOf) }
        function original() { return elsewhere }
        function error() { return lastError }
    }
";

#[test]
fn saving_copies_into_saved_messages_and_unsaving_deletes_the_copy() {
    let mut probe = Probe::new("save-message")
        .env("PIIRIT_FAKE_SELF_TALK", SAVED_CHAT.to_string())
        // Core's per-message event: what takes the copy's row out.
        .env("PIIRIT_FAKE_MSG_DELETED", "1")
        .core()
        .start();

    probe.after(1, move |qml| qml.load(PROBE_QML));
    probe.after(2, move |qml| {
        qml.record("kinds", call!(qml, "kinds"));
        qml.record("before", call!(qml, "savedAs"));
        // Not saved: nothing to delete.
        call!(qml, "unsave");
        call!(qml, "save");
    });
    probe.after(2, move |qml| {
        qml.record("saved", call!(qml, "savedAs"));
        qml.record("copies", call!(qml, "copyRows"));
        call!(qml, "showOriginal");
    });
    probe.after(2, move |qml| {
        qml.record("elsewhere", call!(qml, "original"));
        call!(qml, "unsave");
    });
    probe.after(2, move |qml| {
        qml.record("unsaved", call!(qml, "savedAs"));
        qml.record("copies-after", call!(qml, "copyRows"));
        qml.record("error", call!(qml, "error"));
    });

    probe.run();

    let value = |label: &str| probe.value(label);

    assert_eq!(
        value("kinds"),
        "false true",
        "only the chat the core calls Saved Messages is one: the menu offers Save by this"
    );
    assert_eq!(
        value("before"),
        "0",
        "an unsaved message carried a saved copy"
    );
    assert_eq!(
        value("saved"),
        "101",
        "the saved message's row does not name its copy: no mark, and no way to unsave"
    );
    assert_eq!(
        value("copies"),
        "101 copies 1 saved 0 same-text true",
        "the copy in Saved Messages does not lead back to its original"
    );
    assert_eq!(
        value("elsewhere"),
        "1:1",
        "the copy's original was not found in its own chat"
    );
    assert_eq!(
        value("unsaved"),
        "0",
        "the row still says saved after its copy was deleted"
    );
    assert_eq!(
        value("copies-after"),
        "",
        "the copy's row outlived the unsave in an open Saved Messages (core names the deleted \
         message; the chat's newest row goes on that alone)"
    );
    assert_eq!(value("error"), "", "saving or unsaving reported an error");

    let calls = probe.calls();
    let params_of = |method: &str| -> Vec<Value> {
        calls
            .iter()
            .filter(|(name, _)| name == method)
            .map(|(_, params)| params.clone())
            .collect()
    };
    // (accountId, messageIds).
    assert_eq!(
        params_of("save_msgs"),
        vec![json!([1, [1]])],
        "the save did not name its account and message, once"
    );
    assert_eq!(
        params_of("delete_messages"),
        vec![json!([1, [101]])],
        "unsaving must delete the copy and nothing else: never the original, and nothing while \
         the message is not saved"
    );
}
