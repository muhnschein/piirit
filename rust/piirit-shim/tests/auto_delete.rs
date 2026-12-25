//! Deletion period for all accounts; core counts affected messages first.
//!
//! dconf setting. Core `delete_device_after` is per account: written on set and on each
//! account-list read, so later profiles get it (as download limit).

use serde_json::Value;

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        property string estimated: ''
        // Handed over before the core is up, as the app's root does.
        Component.onCompleted: core.delete_device_after = 0
        Timer {
            id: poll
            interval: 200; running: true; repeat: true
            onTriggered: {
                if (core.status === 'ready') {
                    poll.running = false
                    core.add_account()
                }
            }
        }
        Connections {
            target: core
            onAccount_added: core.refresh_accounts()
            onAuto_deletion_estimated: estimated += seconds + ':' + count + ';'
        }
        function change(seconds) { core.delete_device_after = seconds; return 'ok' }
        function estimate(seconds) { core.estimate_auto_deletion(seconds); return 'ok' }
        function heard() { return estimated }
    }
";

#[test]
fn the_period_is_written_to_each_account_and_the_core_counts_first() {
    let mut probe = Probe::new("auto-delete").core().load(PROBE_QML).start();

    probe.after(4, move |qml| {
        call!(qml, "estimate", 3600u32);
    });
    probe.after(2, move |qml| {
        call!(qml, "change", 3600u32);
    });
    probe.after(2, |qml| qml.record("heard", call!(qml, "heard")));

    probe.run();
    let heard = probe.value("heard");

    let calls = probe.calls();
    let periods: Vec<(u64, String)> = calls
        .iter()
        .filter(|(method, params)| {
            method == "set_config"
                && params.pointer("/1").and_then(Value::as_str) == Some("delete_device_after")
        })
        .filter_map(|(_, params)| {
            Some((
                params.pointer("/0").and_then(Value::as_u64)?,
                params.pointer("/2").and_then(Value::as_str)?.to_string(),
            ))
        })
        .collect();
    assert_eq!(
        periods,
        vec![(1, "0".to_string()), (1, "3600".to_string())],
        "expected the period written to account 1 when the list was read, and \
         again when it changed: {calls:?}"
    );
    // estimate_auto_deletion_count params: account, from_server, seconds.
    // From device.
    let estimates: Vec<Value> = calls
        .iter()
        .filter(|(method, _)| method == "estimate_auto_deletion_count")
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(
        estimates,
        vec![serde_json::json!([1, false, 3600])],
        "the count was not asked for in the shape the core takes: {calls:?}"
    );
    // Fake: every seeded message older than an hour.
    assert_eq!(
        heard, "3600:4;",
        "the count did not come back with the period it was asked for: {calls:?}"
    );
}
