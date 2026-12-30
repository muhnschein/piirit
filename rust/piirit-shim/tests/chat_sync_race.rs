//! Reverse of `chat_send_race`: send reply lands during event's reconciliation; must not append row
//! twice.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: chat; account_id: 1; chat_id: 1 }
        Connections {
            target: core
            onCore_event: chat.handle_event(context_id, kind, payload_json)
        }
        function count() { return chat.count }
        function send(text) { chat.send(text) }
    }
";

#[test]
fn a_send_answered_mid_fetch_lands_once() {
    let temp = std::env::temp_dir().join(format!("piirit-sync-race-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let (gate, hold) = (temp.join("send-gate"), temp.join("fetch-hold"));

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    // Event out first, send reply next, event's fetch last: each held till one before landed.
    std::env::set_var("PIIRIT_FAKE_SEND_GATE", &gate);
    std::env::set_var("PIIRIT_FAKE_HOLD", &hold);

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.set_object_property("core".into(), core_box.pinned());

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_handle = engine.handle();

    let mut plan = common::Plan::default();

    plan.after(1, move || {
        engine_handle.load_data(QByteArray::from(PROBE_QML));
    });
    let (gate_now, fetch) = (gate.clone(), hold.clone());
    plan.after(2, move || {
        std::fs::write(&fetch, "\"get_message_list_items\"").expect("write the fetch hold");
        std::fs::write(&gate_now, "").expect("write the send gate");
        engine_handle.invoke_method("send".into(), &[QVariant::from(QString::from("hello"))]);
    });
    // Event's fetch asked (held): reply let go.
    let asked = journal.clone();
    plan.until(1, 30, move |last| {
        let fetching = common::methods(&asked)
            .iter()
            .skip_while(|name| *name != "misc_send_msg")
            .any(|name| name == "get_message_list_items");
        if !fetching && !last {
            return false;
        }
        std::fs::remove_file(&gate).expect("open the send gate");
        true
    });
    // Reply's row in: fetch let go.
    plan.until(1, 30, move |last| {
        let value = engine_handle.invoke_method("count".into(), &[]);
        if u32::from_qvariant(value).unwrap_or_default() < 3 && !last {
            return false;
        }
        std::fs::remove_file(&hold).expect("open the fetch hold");
        true
    });

    let count_after_send = common::Shared::cell(0_u32);
    let count_handle = count_after_send.handle();
    plan.after(3, move || {
        let value = engine_handle.invoke_method("count".into(), &[]);
        count_handle.set(u32::from_qvariant(value).unwrap_or_default());
        engine_handle.quit();
    });

    plan.run();
    engine.exec();
    let count_after_send = count_after_send.take();

    let names = common::methods(&journal);

    // Reconciliation must run or ordering untested. Id list read, not message: reply already put
    // row in, so nothing fetched.
    assert!(
        names
            .iter()
            .skip_while(|name| *name != "misc_send_msg")
            .any(|name| name == "get_message_list_items"),
        "the event never reconciled after the send: {names:?}"
    );

    // Two seeded + one sent.
    assert_eq!(
        count_after_send, 3,
        "the sent message was added twice: {names:?}"
    );
}
