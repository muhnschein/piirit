//! Double tap must not send twice.
//!
//! Compose clears on core answer, not tap: failed send keeps text. Window with text+file still set
//! (seconds, big video copy): second tap must not resend.
//!
//! Fake server holds first send's answer: window stays open as long as test needs.

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string trail: ''
        ChatMessages { id: chat; account_id: 1; chat_id: 1 }
        Connections {
            target: chat
            onSending_changed: trail = trail + (chat.sending ? 'busy ' : 'free ')
        }
        // Three taps in the time one send takes.
        function hammerText() {
            chat.send('hello')
            chat.send('hello')
            chat.send('hello')
            return '' + chat.sending
        }
        function hammerFile() {
            chat.send_file('', '/tmp/piirit-fake/holiday photo.png')
            chat.send_file('', '/tmp/piirit-fake/holiday photo.png')
            return '' + chat.sending
        }
        function busy() { return '' + chat.sending }
        function seen() { return trail }
    }
";

#[test]
fn a_second_tap_while_the_first_send_is_in_flight_sends_nothing() {
    let probe = Probe::new("send-twice");
    let hold = probe.temp().join("hold");
    std::fs::write(&hold, "send_msg").expect("write the hold file");
    let mut probe = probe.env("PIIRIT_FAKE_HOLD", &hold).core().start();

    probe.after(1, |qml| qml.load(PROBE_QML));
    probe.after(2, |qml| qml.record("text-taps", call!(qml, "hammerText")));
    // Still in first send: held.
    probe.after_busy(1, move |qml| {
        qml.record("busy-during", call!(qml, "busy"));
        let _ = std::fs::remove_file(&hold);
    });
    probe.after(2, |qml| {
        qml.record("busy-after", call!(qml, "busy"));
        qml.record("file-taps", call!(qml, "hammerFile"));
    });
    probe.after(3, |qml| qml.record("trail", call!(qml, "seen")));
    probe.run();

    let value = |label: &str| probe.value(label);
    let context = format!("steps: {:?}", probe.steps());

    // Text and picture sends, one each. See `media.rs`.
    let sends = probe
        .calls()
        .into_iter()
        .filter(|(method, _)| method == "misc_send_msg" || method == "send_msg")
        .count();
    assert_eq!(
        sends, 2,
        "five taps produced {sends} sends where they should have produced \
         two -- one per send that was actually free to start. {context}"
    );

    assert_eq!(
        value("text-taps"),
        "true",
        "the model does not report itself busy while a send is outstanding, \
         so nothing can disable the button. {context}"
    );
    assert_eq!(
        value("busy-during"),
        "true",
        "the model stopped reporting itself busy before the core answered. {context}"
    );
    assert_eq!(
        value("busy-after"),
        "false",
        "the model is still busy after the send was answered, so the button \
         never comes back. {context}"
    );
    // Twice each way, never twice in a row: stuck or never-rising flag fails.
    assert_eq!(
        value("trail"),
        "busy free busy free ",
        "the busy flag did not go up and come down once per send. {context}"
    );
}
