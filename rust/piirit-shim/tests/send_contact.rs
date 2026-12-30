//! Sending a contact: core writes its vCard, the file goes out like any attachment, and the
//! sent row is a contact card.
//!
//! Card file is a capture (cache dir, discardable once sent) whose name says nothing of the
//! contact: file names travel, and the reader's nickname for someone is not for others.

use serde_json::{json, Value};

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string made: ''
        property string lastError: ''
        ChatMessages { id: chat; account_id: 1; chat_id: 1
                       onError: lastError = message }
        ChatInfo { id: info; account_id: 1; chat_id: 1 }
        ContactCard { id: card; account_id: 1
                      onReady: made = path
                      onError: lastError = message }
        Captures { id: captures }
        Connections {
            target: core
            onCore_event: chat.handle_event(context_id, kind, payload_json)
        }
        Repeater {
            id: rows
            model: chat.rows
            Item {
                property string kind: model.view_type
                property string who: model.vcard_name + ' <' + model.vcard_addr + '>'
            }
        }
        // Grace, renamed by the reader: the card must not carry that.
        function rename() { info.rename_contact(11, 'Boss, do not tell') }
        function make(contactId) { card.make(contactId) }
        function path() { return made }
        function send() { chat.send_file('', made) }
        function newest() {
            var row = rows.itemAt(rows.count - 1)
            return row ? row.kind + ' ' + row.who : 'no-row'
        }
        function discard() { captures.discard(made) }
        function error() { var was = lastError; lastError = ''; return was }
    }
";

#[test]
fn a_contact_goes_out_as_the_card_the_core_wrote_and_arrives_as_a_contact() {
    let probe = Probe::new("send-contact");
    let cache = probe.temp().join("cache");
    let mut probe = probe.env("XDG_CACHE_HOME", &cache).core().start();

    probe.after(1, move |qml| qml.load(PROBE_QML));
    probe.after(2, move |qml| {
        call!(qml, "rename");
    });
    probe.after(2, move |qml| {
        // Nobody: core refuses, nothing written.
        call!(qml, "make", 999);
    });
    probe.after(2, move |qml| {
        qml.record("nobody", call!(qml, "path"));
        qml.record("nobody-error", call!(qml, "error"));
        call!(qml, "make", 11);
    });
    probe.after(2, move |qml| {
        let path = call!(qml, "path");
        let card = std::fs::read_to_string(&path).unwrap_or_default();
        qml.record("path", path);
        qml.record("card", card);
        call!(qml, "send");
    });
    probe.after(2, move |qml| {
        qml.record("sent-row", call!(qml, "newest"));
        qml.record("error", call!(qml, "error"));
        call!(qml, "discard");
    });

    probe.run();

    let value = |label: &str| probe.value(label);

    assert_eq!(
        value("nobody"),
        "",
        "a card was reported for a contact the core does not know"
    );
    assert!(
        !value("nobody-error").is_empty(),
        "the core's refusal to write a card went unreported"
    );

    let path = value("path");
    let path = std::path::Path::new(&path);
    assert_eq!(
        path.parent(),
        Some(cache.join("piirit/piirit/captures").as_path()),
        "the card is not a capture, so the chat cannot discard it once sent: {path:?}"
    );
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    assert!(
        name.starts_with("contact-") && name.ends_with(".vcf"),
        "the card's file name is not `contact-<time>.vcf` (`.vcf` is what the core types as a \
         contact; the name travels, so it must not say whose): {name}"
    );
    assert_eq!(
        value("card"),
        "BEGIN:VCARD\r\nVERSION:4.0\r\nEMAIL:grace@example.org\r\nFN:grace\r\nEND:VCARD\r\n",
        "the file is not the card the core wrote, byte for byte"
    );
    assert_eq!(
        value("sent-row"),
        "Vcard grace <grace@example.org>",
        "the sent message is not a contact card with the picked contact on it"
    );
    assert_eq!(
        value("error"),
        "",
        "making or sending the card reported an error"
    );
    assert!(
        !path.exists(),
        "the sent card could not be discarded: it would sit in the cache"
    );

    let calls = probe.calls();
    let params_of = |method: &str| -> Vec<Value> {
        calls
            .iter()
            .filter(|(name, _)| name == method)
            .map(|(_, params)| params.clone())
            .collect()
    };
    // (accountId, contactIds): one card per ask.
    assert_eq!(
        params_of("make_vcard"),
        vec![json!([1, [999]]), json!([1, [11]])],
        "the core was not asked for exactly the picked contact's card"
    );
    let sends = params_of("misc_send_msg");
    assert_eq!(
        sends.len(),
        1,
        "the card was not sent exactly once: {sends:?}"
    );
    // (accountId, chatId, text, file, filename, location, quotedMessageId).
    assert_eq!(
        (sends[0].get(1), sends[0].get(3).and_then(Value::as_str)),
        (Some(&json!(1)), Some(value("path").as_str())),
        "the send did not carry the card file into the open chat: {sends:?}"
    );
}
