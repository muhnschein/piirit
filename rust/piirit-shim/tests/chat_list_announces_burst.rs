//! Arrival landing while list's refresh is out is announced from rows read after it, not from
//! that refresh's: notification said chat's previous message, or nothing for a new chat.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string announced: ''
        property int marked: 0
        ChatList {
            id: chats
            account_id: 1
            onMessage_arrived: announced += chat_id + ':' + sender + ':' + preview + '|'
        }
        Connections {
            target: core
            onCore_event: {
                if (context_id === 0 && kind === 'WebxdcInstanceDeleted') {
                    marked = JSON.parse(payload_json).msgId
                }
                chats.handle_event(context_id, kind, payload_json)
            }
            onStatus_changed: {
                if (core.status === 'ready') { chats.reload() }
            }
        }
        function loaded() { return chats.count > 0 ? 'yes' : 'no' }
        function got() { return '' + marked }
        function heard() { return announced }
    }
";

#[test]
fn arrivals_in_one_burst_are_each_announced_with_their_own_newest_message() {
    let temp = common::temp_tree("list-announces-burst");
    let script = temp.join("script");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_SCRIPT", &script);
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: steps fire inside `exec()`; engine outlives it.
    let call = move |name: &str| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), &[]))
            .map(|text| text.to_string())
            .unwrap_or_default()
    };
    let mut heard = String::new();
    let heard_ptr = std::ptr::addr_of_mut!(heard);

    let mut plan = common::Plan::default();
    plan.until(1, 30, move |_| call("loaded") == "yes");
    // One batch: chat 5 (new) starts refresh; chat 2's arrival lands while it is out.
    plan.after(0, move || {
        let beside = script.with_extension("next");
        std::fs::write(&beside, "arrive 5\narrive 2\nmark 1\n").expect("write the script");
        std::fs::rename(&beside, &script).expect("hand the script over");
    });
    plan.until(1, 30, move |_| call("got") == "1");
    plan.after(0, move || unsafe {
        *heard_ptr = call("heard");
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let mut announced: Vec<&str> = heard.split('|').filter(|part| !part.is_empty()).collect();
    announced.sort_unstable();
    assert_eq!(
        announced,
        vec!["2:Ada Lovelace:message 102", "5::message 101"],
        "two chats got a message in one burst and were not each announced once, saying that \
         message (chat 2 held `message 10` before)."
    );
}
