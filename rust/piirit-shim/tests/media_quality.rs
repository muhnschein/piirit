//! Outgoing media quality reaches every account.
//!
//! Per-account in core, written on set and on each account-list read (new profiles). Same as
//! download limit; see `download_limit.rs`.
//!
//! Core reads it only when recoding an outgoing picture. See `media.rs`; recoding pinned in
//! `deltachat-jsonrpc/tests/real_server.rs`.

use serde_json::Value;

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        // Handed over before the core is up, as the app's root does.
        Component.onCompleted: core.media_quality = 0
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
        function change(quality) { core.media_quality = quality; return 'ok' }
    }
";

#[test]
fn the_quality_is_written_to_each_account_when_set_and_when_the_list_is_read() {
    let mut probe = Probe::new("media-quality").core().load(PROBE_QML).start();

    // Changed once the first write has had time to land. Balanced is the
    // default, so this is also the case a plain `0` has to survive: it is
    // handed over rather than left unsaid, and the core is told.
    probe.after(4, move |qml| {
        call!(qml, "change", 1);
    });
    probe.settle(3);

    probe.run();

    let calls = probe.calls();
    let written: Vec<(u64, String)> = calls
        .iter()
        .filter(|(method, params)| {
            method == "set_config"
                && params.pointer("/1").and_then(Value::as_str) == Some("media_quality")
        })
        .filter_map(|(_, params)| {
            Some((
                params.pointer("/0").and_then(Value::as_u64)?,
                params.pointer("/2").and_then(Value::as_str)?.to_string(),
            ))
        })
        .collect();
    assert_eq!(
        written,
        vec![(1, "0".to_string()), (1, "1".to_string())],
        "expected the quality written to account 1 when the list was read, \
         and again when it changed: {calls:?}"
    );
}
