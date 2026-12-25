//! What a message row takes from core: sender's name (renamed; not in the group), day it is listed
//! under.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: chat; account_id: 1 }
        ChatInfo { id: info; account_id: 1 }
        Connections {
            target: core
            onCore_event: chat.handle_event(context_id, kind, payload_json)
        }
        Repeater {
            id: rows
            model: chat.rows
            Item {
                property string sender: model.sender_name
                property string quoted: model.quote_author
                property int day: model.day_number
                property bool filled: model.loaded
            }
        }
        property string listed: ''
        function open(id) { chat.chat_id = id; info.chat_id = id }
        // Contact 10 wrote these; '' until fetched.
        function sender() {
            var row = rows.itemAt(rows.count - 1)
            return row && row.filled ? row.sender : ''
        }
        function rename() { info.rename_contact(10, 'Countess') }
        // As core says for every message they write.
        function seen() { chat.handle_event(1, 'ContactsChanged', JSON.stringify({ contactId: 10 })) }
        function names() {
            var out = []
            for (var i = 0; i < rows.count; i++) {
                out.push(rows.itemAt(i).sender + '<' + rows.itemAt(i).quoted)
            }
            return out.join(' ')
        }
        // Row 5 of 30: not among the 20 a chat opens with, so listed first, fetched on ask.
        function days() {
            var row = rows.itemAt(5)
            if (!row) { return '' }
            if (!row.filled) {
                listed = 'listed=' + row.day
                chat.hydrate(0, 9)
                return ''
            }
            return listed + ' fetched=' + row.day
        }
    }
";

/// Chat opened on fake core, whose answers pass through `sed`; `steps` in turn, last one read till
/// it says something. Journal beside it.
fn run(name: &str, chat: u32, sed: &str, steps: &[&'static str]) -> (String, Vec<String>) {
    let temp = common::temp_tree(&format!("chat-rows-{name}"));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let server = temp.join("core.sh");
    let fake = env!("CARGO_BIN_EXE_fake-core-server");
    std::fs::write(
        &server,
        format!("#!/bin/sh\nexec {fake} | sed -u '{sed}'\n"),
    )
    .expect("write the wrapper");
    std::fs::set_permissions(&server, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "30");
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(server.to_string_lossy().into_owned()));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let call = move |name: &str, args: &[QVariant]| unsafe {
        let answer = (*engine_ptr).invoke_method(name.into(), args);
        QString::from_qvariant(answer)
            .map(|value| value.to_string())
            .unwrap_or_default()
    };
    let mut plan = common::Plan::default();
    plan.after(1, move || {
        call("open", &[chat.into()]);
    });
    let (last_step, before) = steps.split_last().expect("a step to read");
    for step in before.iter().copied() {
        plan.after(1, move || {
            call(step, &[]);
        });
    }
    let said: std::rc::Rc<std::cell::RefCell<String>> = std::rc::Rc::default();
    let (seen, read) = (said.clone(), *last_step);
    // After core is through with what steps asked.
    plan.after(1, || {});
    plan.until(1, 30, move |last| {
        *seen.borrow_mut() = call(read, &[]);
        let done = !seen.borrow().is_empty() || last;
        if done {
            unsafe { (*engine_ptr).quit() };
        }
        done
    });
    plan.run();
    engine.exec();
    let answer = said.borrow().clone();
    (answer, common::methods(&journal))
}

#[test]
fn a_sender_who_is_not_in_the_group_is_marked() {
    let sed = r#"s/"overrideSenderName":null/"overrideSenderName":"Bob"/g"#;
    assert_eq!(
        run("outsider", 2, sed, &["sender"]).0,
        "~Bob",
        "the message of somebody who is not in the group is signed like a member's"
    );
}

#[test]
fn a_saved_copy_stays_under_the_day_it_was_saved() {
    // Core's answers for a copy: saved 2023-12-01 (marker, sort time), sent 2023-11-15.
    let sed = r#"s/"kind":"dayMarker","timestamp":[0-9]*/"kind":"dayMarker","timestamp":1701432000/g; s/"overrideSenderName":null/"overrideSenderName":null,"sortTimestamp":1701432000/g"#;
    assert_eq!(
        run("saved-day", 1, sed, &["days"]).0,
        "listed=19692 fetched=19692",
        "the row leaves the day core lists it under for the day the original was sent"
    );
}

#[test]
fn a_rename_reaches_the_messages_and_quotes_on_screen() {
    // Quote of message 10, which is here.
    let sed = r#"s/"quote":null/"quote":{"kind":"WithMessage","messageId":10,"text":"earlier","authorDisplayName":"Ada Lovelace"}/g"#;
    let (names, calls) = run("renamed", 2, sed, &["rename", "names"]);
    assert!(names.contains("Countess<Countess"), "{names}");
    assert!(
        !names.contains("Ada"),
        "contact renamed, rows keep the old name: {names}"
    );
    let after = calls
        .iter()
        .skip_while(|name| *name != "change_contact_name");
    assert_eq!(
        after.filter(|name| *name == "get_messages").count(),
        0,
        "messages were fetched again for a name: {calls:?}"
    );
}

#[test]
fn a_quote_follows_a_rename_of_someone_with_no_message_loaded() {
    // Row here is by contact 77, who quotes 10's message far up.
    let sed = r#"s/"fromId":10,/"fromId":77,/g; s/"quote":null/"quote":{"kind":"WithMessage","messageId":99,"text":"earlier","authorDisplayName":"Ada Lovelace"}/g; /"displayName":"Countess"/s/"authorDisplayName":"Ada Lovelace"/"authorDisplayName":"Ada King"/g"#;
    let (names, calls) = run("quoted-only", 2, sed, &["rename", "seen", "names"]);
    assert!(
        names.ends_with("<Ada King"),
        "the quote keeps the old name: {names}"
    );
    let after = calls
        .iter()
        .skip_while(|name| *name != "change_contact_name");
    assert_eq!(
        after.filter(|name| *name == "get_messages").count(),
        1,
        "asked again without a new name: {calls:?}"
    );
}

#[test]
fn a_quote_of_a_message_not_loaded_gets_the_name_core_gives_it() {
    // 99 is far up: its author may be another Ada Lovelace. Asked after the rename, core gives a
    // name nobody could guess.
    let sed = r#"s/"quote":null/"quote":{"kind":"WithMessage","messageId":99,"text":"earlier","authorDisplayName":"Ada Lovelace"}/g; /"displayName":"Countess"/s/"authorDisplayName":"Ada Lovelace"/"authorDisplayName":"Ada King"/g"#;
    let (names, calls) = run("namesake", 2, sed, &["rename", "names"]);
    assert_eq!(
        names, "Countess<Ada King",
        "the quote's name was guessed, or core's answer lost"
    );
    let after = calls
        .iter()
        .skip_while(|name| *name != "change_contact_name");
    assert_eq!(
        after.filter(|name| *name == "get_messages").count(),
        1,
        "core was not asked whose quote it is: {calls:?}"
    );
}
