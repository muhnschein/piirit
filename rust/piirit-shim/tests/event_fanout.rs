//! Unread event never leaves shim.
//!
//! Each page and cover list re-parses every `core_event`; core sends mostly own log, thousands in
//! bulk sync, screen off. So `relay` drops kinds not in `HANDLED_EVENT_KINDS` before serialising.
//!
//! List vs reader: `event_kinds.rs`. Here: 4 sent, 2 read, only those arrive.

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        property string seen: ''
        Connections {
            target: core
            // Qt 5.6 handler syntax; see WelcomePage.qml.
            onCore_event: seen = seen + kind + ','
        }
        function begin(path) { core.start(path); return 'ok' }
        function heard() { return '' + seen }
    }
";

#[test]
fn only_the_kinds_something_reads_are_handed_out() {
    let server = env!("CARGO_BIN_EXE_fake-core-server");
    let mut probe = Probe::new("fanout")
        // Two app reads, two core log lines; `Info` is most (one per step of each
        // connection/message).
        .env(
            "PIIRIT_FAKE_SEED_EVENTS",
            "Info,IncomingMsg,SmtpConnected,MsgsChanged",
        )
        .core()
        .stubs()
        .load(PROBE_QML);

    probe.after(1, move |qml| {
        qml.record("begin", call!(qml, "begin", server));
    });

    probe.after(4, move |qml| qml.record("seen", call!(qml, "heard")));

    probe.run();

    assert_eq!(probe.value("begin"), "ok", "the core did not start");
    let seen = probe.value("seen");

    assert!(
        seen.contains("IncomingMsg"),
        "a message arriving never reached the app, so the gate in `relay` \
         drops what the whole app is for: {seen:?}"
    );
    assert!(
        seen.contains("MsgsChanged"),
        "a change to a chat's messages never reached the app: {seen:?}"
    );
    assert!(
        !seen.contains("Info"),
        "the core's own log reached every listener in the app, which is the \
         work this gate exists to not do: {seen:?}"
    );
    assert!(
        !seen.contains("SmtpConnected"),
        "an event nothing in the app reads was serialised and handed to \
         every page and every cover list: {seen:?}"
    );
}
