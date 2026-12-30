//! Chat-list context menu calls, with parameter shapes core accepts (pinned by `real_server.rs`).

#![allow(clippy::indexing_slicing)]

use serde_json::Value;

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string lastError: ''
        ChatList { id: chats; account_id: 1; onError: lastError = message }
        Connections {
            target: core
            onCore_event: chats.handle_event(context_id, kind, payload_json)
        }
        function act() {
            chats.mark_read(1)
            chats.mark_unread(2)
            chats.set_pinned(1, true)
            chats.set_mute_duration(1, 28800)
            chats.set_mute_duration(2, -1)
            chats.archive(1)
        }
        function remove() {
            chats.set_mute_duration(1, 0)
            chats.delete_chat(2)
        }
        function count() { return chats.count }
        function error() { return lastError }
    }
";

#[test]
fn the_context_menu_sends_what_the_core_expects() {
    let mut probe = Probe::new("chat-actions").core().start();

    probe.after(1, move |qml| qml.load(PROBE_QML));
    probe.after(2, move |qml| {
        qml.ask("act", &[]);
    });

    probe.after(2, move |qml| {
        qml.record("before_delete", call!(qml, "count"));
        qml.ask("remove", &[]);
    });

    probe.after(2, move |qml| {
        qml.record(
            "report",
            format!("{}#{}", call!(qml, "count"), call!(qml, "error")),
        );
    });

    probe.run();
    let before_delete = probe.value("before_delete");
    let report = probe.value("report");

    assert_outcome(&probe.calls(), &before_delete, &report);
}

/// Every action reaches core in its shape; deleted chat leaves list.
fn assert_outcome(calls: &[(String, Value)], before_delete: &str, report: &str) {
    let params_of = |method: &str| -> Vec<Value> {
        calls
            .iter()
            .filter(|(name, _)| name == method)
            .map(|(_, params)| params.clone())
            .collect()
    };
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
    let context = format!("calls: {names:?}");

    assert!(
        params_of("marknoticed_chat").contains(&serde_json::json!([1, 1])),
        "mark_read did not reach the core as marknoticed_chat(1, 1): {report}"
    );
    assert!(
        params_of("markfresh_chat").contains(&serde_json::json!([1, 2])),
        "mark_unread did not reach the core as markfresh_chat(1, 2). {context}"
    );
    // One method with variant name; four actions race, so assert on the set.
    let visibility = params_of("set_chat_visibility");
    assert!(
        visibility.contains(&serde_json::json!([1, 1, "Pinned"]))
            && visibility.contains(&serde_json::json!([1, 1, "Archived"]))
            && visibility.len() == 2,
        "pinning and archiving did not send the core's own variant names: {visibility:?}. \
         {context}"
    );
    // Timed, forever (both race), then unmute a step later.
    let mutes = params_of("set_chat_mute_duration");
    assert!(
        mutes.len() == 3
            && mutes[..2]
                .contains(&serde_json::json!([1, 1, {"kind": "Until", "duration": 28800}]))
            && mutes[..2].contains(&serde_json::json!([1, 2, {"kind": "Forever"}]))
            && mutes[2] == serde_json::json!([1, 1, {"kind": "NotMuted"}]),
        "muting for a while, forever, and unmuting did not send the core's tagged \
         durations: {mutes:?}. {context}"
    );
    assert_eq!(
        params_of("delete_chat"),
        vec![serde_json::json!([1, 2])],
        "deleting a chat did not reach the core. {context}"
    );

    assert_eq!(before_delete, "2", "the list did not load. {context}");
    assert_eq!(
        report, "1#",
        "a deleted chat stayed in the list, or an action failed. {context}"
    );
}
