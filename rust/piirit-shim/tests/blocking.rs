//! Blocking a contact; core's blocked-contacts list.
//!
//! Core hides blocked contact from `get_contacts`, returns it via
//! `get_blocked_contacts` only. Block = row moves between lists.
//! Checks both calls and other list hearing via core event.

mod common;
use common::{call, Probe};

/// Writable contacts and blocked lists.
/// Only first reloaded by hand; second hears via core event.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string lastError: ''
        property string applied: ''
        property bool started: false
        property int victim: 0

        ContactList {
            id: everyone
            account_id: 1
            onError: lastError = message
            onBlocking_applied: applied = applied + contact_id + ':' + blocked + ','
            // Off the data rather than off a clock: under load the core
            // takes longer to come up, and a fixed tick then reads an
            // empty list.
            onRows_changed: {
                if (!started && everyone.count > 1) {
                    started = true
                    victim = ordinary.itemAt(0).cid
                    everyone.block(victim)
                }
            }
        }

        ContactList {
            id: blockList
            account_id: 1
            blocked: true
            onError: lastError = message
            onBlocking_applied: applied = applied + contact_id + ':' + blocked + ','
        }

        Connections {
            target: core
            // What an open page does with a core event, and the only way
            // the blocked list hears of a block made anywhere else.
            onCore_event: {
                everyone.handle_event(context_id, kind, payload_json)
                blockList.handle_event(context_id, kind, payload_json)
            }
            onStatus_changed: {
                if (core.status === 'ready') {
                    everyone.reload()
                    blockList.reload()
                }
            }
        }

        Repeater { id: ordinary; model: everyone.rows; Item { property int cid: model.contact_id } }
        Repeater { id: barred; model: blockList.rows; Item { property int cid: model.contact_id } }

        function ids(rows) {
            var out = ''
            for (var i = 0; i < rows.count; i++) { out += rows.itemAt(i).cid + ',' }
            return out
        }
        function ordinaryIds() { return ids(ordinary) }
        function blockedIds() { return ids(barred) }
        function letBackIn() { blockList.unblock(victim); return '' + victim }
        function report() { return applied + '#' + lastError }
    }
";

#[test]
fn blocking_moves_a_contact_between_the_two_lists() {
    let mut probe = Probe::new("blocking").core().start();

    probe.after(1, move |qml| qml.load(PROBE_QML));
    // Block done by now.
    probe.after(3, move |qml| {
        qml.record("ordinary-after-block", call!(qml, "ordinaryIds"));
        qml.record("blocked-after-block", call!(qml, "blockedIds"));
        qml.record("unblock", call!(qml, "letBackIn"));
    });
    probe.after(3, move |qml| {
        qml.record("ordinary-after-unblock", call!(qml, "ordinaryIds"));
        qml.record("blocked-after-unblock", call!(qml, "blockedIds"));
        qml.record("report", call!(qml, "report"));
    });

    probe.run();

    let value = |label: &str| probe.value(label);
    let calls = probe.calls();
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
    let context = format!("steps: {:?}, calls: {names:?}", probe.steps());
    let params_of = |method: &str| -> Vec<serde_json::Value> {
        calls
            .iter()
            .filter(|(name, _)| name == method)
            .map(|(_, params)| params.clone())
            .collect()
    };

    // Core's two calls, account first, as deltachat-android sends.
    assert_eq!(
        params_of("block_contact"),
        vec![serde_json::json!([1, 10])],
        "blocking did not reach the core as block_contact(account, contact). {context}"
    );
    assert_eq!(
        params_of("unblock_contact"),
        vec![serde_json::json!([1, 10])],
        "unblocking did not reach the core as unblock_contact(account, contact). {context}"
    );
    // Blocked list: own method, account only.
    assert!(
        params_of("get_blocked_contacts").contains(&serde_json::json!([1])),
        "the blocked list was never read with get_blocked_contacts(account). {context}"
    );

    assert_eq!(
        (value("ordinary-after-block"), value("blocked-after-block")),
        ("11,".to_string(), "10,".to_string()),
        "blocking did not take the contact out of the ordinary list and put \
         them in the blocked one -- the second is reloaded by the core's \
         event alone. {context}"
    );
    assert_eq!(
        (
            value("ordinary-after-unblock"),
            value("blocked-after-unblock")
        ),
        ("10,11,".to_string(), String::new()),
        "unblocking did not put the contact back. {context}"
    );
    // Each way said once, on list call made on.
    assert_eq!(
        value("report"),
        "10:true,10:false,#",
        "the block and the unblock were not each announced once, or \
         something failed. {context}"
    );
}
