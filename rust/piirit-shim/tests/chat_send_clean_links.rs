//! Clean-links on: sent link drops tracking params.
//!
//! Dconf setting. Model rewrites text before core; peer and own bubble show cleaned link.

use serde_json::Value;

mod common;
use common::{call, Probe};

const DIRTY: &str = "see https://example.org/page?utm_source=mail&id=7&fbclid=x now";
const CLEAN: &str = "see https://example.org/page?id=7 now";

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: chat; account_id: 1; chat_id: 1 }
        function sendAsTyped(text) {
            chat.clean_links = false
            chat.send(text)
            return 'ok'
        }
        function sendCleaned(text) {
            chat.clean_links = true
            chat.send(text)
            return 'ok'
        }
    }
";

#[test]
fn links_are_cleaned_on_the_way_out_only_when_asked() {
    let mut probe = Probe::new("clean-links").core().start();
    probe.after(1, |qml| qml.load(PROBE_QML));
    probe.after(2, |qml| {
        call!(qml, "sendAsTyped", DIRTY);
    });
    probe.after(2, |qml| {
        call!(qml, "sendCleaned", DIRTY);
    });
    probe.settle(2);
    probe.run();

    let sent: Vec<String> = probe
        .calls()
        .into_iter()
        .filter(|(method, _)| method == "misc_send_msg")
        .filter_map(|(_, params)| {
            params
                .pointer("/2")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .collect();
    assert_eq!(
        sent,
        vec![DIRTY.to_string(), CLEAN.to_string()],
        "the first send should go as typed and the second with its link cleaned"
    );
}
