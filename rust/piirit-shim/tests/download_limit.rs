//! Download limit reaches every account.
//!
//! Per-account in core: write each on set, and unwritten ones on list read (new profiles), not
//! every read. Nothing written before QML sets a value.

use serde_json::Value;

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        // Handed over before the core is up, as the app's root does.
        Component.onCompleted: core.download_limit = 1048576
        // The account list is read once the core is ready, the way the
        // welcome page reads it.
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
        }
        function change(bytes) { core.download_limit = bytes; return 'ok' }
        function refresh() { core.refresh_accounts(); return 'ok' }
    }
";

#[test]
fn the_limit_is_written_to_each_account_when_set_and_when_the_list_is_read() {
    let mut probe = Probe::new("download-limit").core().load(PROBE_QML).start();

    // The list read again, with the limit already written: nothing new.
    probe.after(3, move |qml| {
        call!(qml, "refresh");
    });
    // Changed once first write has landed.
    probe.after(1, move |qml| {
        call!(qml, "change", 0);
    });
    // Read after change: already written.
    probe.after(1, move |qml| {
        call!(qml, "refresh");
    });
    probe.settle(2);

    probe.run();

    let calls = probe.calls();
    let limits: Vec<(u64, String)> = calls
        .iter()
        .filter(|(method, params)| {
            method == "set_config"
                && params.pointer("/1").and_then(Value::as_str) == Some("download_limit")
        })
        .filter_map(|(_, params)| {
            Some((
                params.pointer("/0").and_then(Value::as_u64)?,
                params.pointer("/2").and_then(Value::as_str)?.to_string(),
            ))
        })
        .collect();
    assert_eq!(
        limits,
        vec![(1, "1048576".to_string()), (1, "0".to_string())],
        "expected the limit written to account 1 when the list was first \
         read, and again when it changed -- and not each time the list was \
         read again: {calls:?}"
    );
}
