//! Blocking contact who gets reader's live location ends the sharing (#586), from contact page and
//! from block list. Core alone goes on sending.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::{json, Value};

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: chat; account_id: 1; chat_id: 1 }
        ChatInfo { id: contact; account_id: 1; chat_id: 1 }
        ContactList { id: people; account_id: 1 }
        LiveLocation { id: live }
        Connections {
            target: core
            onCore_event: live.handle_event(context_id, kind, payload_json)
        }
        function share() { live.refresh(); chat.share_location(1800); return 'ok' }
        function contactPage() { contact.block_contact(10); return 'ok' }
        function blockList() { people.block(10); return 'ok' }
        function active() { return '' + live.active }
    }
";

#[test]
fn blocking_on_the_contact_page_ends_live_location() {
    assert_eq!(shared_then_blocked("contactPage"), ended());
}

#[test]
fn blocking_from_the_list_ends_live_location() {
    assert_eq!(shared_then_blocked("blockList"), ended());
}

/// Stopped first: core finds no blocked chat by contact.
fn ended() -> (String, Vec<(String, Value)>) {
    (
        "false".into(),
        vec![
            ("send_locations_to_chat".into(), json!([1, 1, 1800])),
            ("send_locations_to_chat".into(), json!([1, 1, 0])),
            ("block_contact".into(), json!([1, 10])),
        ],
    )
}

/// Share with chat 1, block its contact with `how`: whether phone's position is still wanted, and
/// what core was asked.
fn shared_then_blocked(how: &'static str) -> (String, Vec<(String, Value)>) {
    let temp = common::temp_tree(&format!("block-location-{how}"));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1");
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.set_object_property("core".into(), core_box.pinned());
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let engine_handle = engine.handle();
    let call = move |name: &str| {
        let result = engine_handle.invoke_method(name.into(), &[]);
        QString::from_qvariant(result)
            .unwrap_or_default()
            .to_string()
    };
    let active = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let seen = std::rc::Rc::clone(&active);

    let mut plan = common::Plan::default();
    plan.after(1, move || {
        engine_handle.load_data(QByteArray::from(PROBE_QML));
    });
    plan.after(1, move || {
        call("share");
    });
    plan.until(1, 10, move |last| {
        let sharing = call("active") == "true";
        assert!(sharing || !last, "live location never started");
        sharing
    });
    plan.after(0, move || {
        call(how);
    });
    plan.until(1, 5, move |last| {
        let now = call("active");
        let done = now == "false" || last;
        if done {
            *seen.borrow_mut() = now;
        }
        done
    });
    let written = journal.clone();
    plan.until(1, 5, move |last| {
        let done = last || common::methods(&written).contains(&"block_contact".to_owned());
        if done {
            engine_handle.quit();
        }
        done
    });
    plan.run();
    engine.exec();

    let asked = common::calls(&journal)
        .into_iter()
        .filter(|(name, _)| name == "send_locations_to_chat" || name == "block_contact")
        .collect();
    let active = active.borrow().clone();
    (active, asked)
}
