//! Sending a contact: core writes its vCard, the file goes out like any attachment, and the
//! sent row is a contact card.
//!
//! Card file is a capture (cache dir, discardable once sent) whose name says nothing of the
//! contact: file names travel, and the reader's nickname for someone is not for others.

// Qt harness: see chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::{json, Value};

mod common;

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
#[allow(clippy::too_many_lines)]
fn a_contact_goes_out_as_the_card_the_core_wrote_and_arrives_as_a_contact() {
    let temp = std::env::temp_dir().join(format!("piirit-send-contact-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let steps = common::Steps::default();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            QString::from_qvariant((*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            ))
            .unwrap_or_default()
        }};
    }

    let mut plan = common::Plan::default();

    plan.after(1, move || unsafe {
        (*engine_ptr).load_data(QByteArray::from(PROBE_QML));
    });
    plan.after(2, move || unsafe {
        call!("rename");
    });
    plan.after(2, move || unsafe {
        // Nobody: core refuses, nothing written.
        call!("make", 999);
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        common::record(&recorded, "nobody", call!("path"));
        common::record(&recorded, "nobody-error", call!("error"));
        call!("make", 11);
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        let path = call!("path");
        let card = std::fs::read_to_string(path.to_string()).unwrap_or_default();
        common::record(&recorded, "path", path);
        common::record(&recorded, "card", card.into());
        call!("send");
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        common::record(&recorded, "sent-row", call!("newest"));
        common::record(&recorded, "error", call!("error"));
        call!("discard");
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let steps = steps.borrow();
    let value = |label: &str| common::value_of(&steps, label);

    assert_eq!(
        value("nobody"),
        "",
        "a card was reported for a contact the core does not know"
    );
    assert!(
        !value("nobody-error").is_empty(),
        "the core's refusal to write a card went unreported"
    );

    let path = std::path::Path::new(value("path"));
    assert_eq!(
        path.parent(),
        Some(temp.join("cache/piirit/piirit/captures").as_path()),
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

    let calls = common::calls(&journal);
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
        (Some(&json!(1)), Some(value("path"))),
        "the send did not carry the card file into the open chat: {sends:?}"
    );
}
