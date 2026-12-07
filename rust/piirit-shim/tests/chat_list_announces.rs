//! Landed message is announced, whatever else core says about list in same breath.
//!
//! Core follows `IncomingMsg` with `ChatlistItemChanged` in same ms (plus
//! `ChatlistChanged` if order moved). Announcement riding first refresh goes stale:
//! reader sees nothing. Fake sends pair.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

// Fake announces sent message as arrival (real core doesn't): lands without network.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string announced: ''
        ChatList {
            id: chats
            account_id: 1
            onMessage_arrived: {
                announced += chat_id + ':' + chat_name + ':' + sender + ':' + preview + ':'
                    + picture + '|'
            }
        }
        ChatInfo {
            id: info
            account_id: 1
            chat_id: 2
        }
        ChatMessages {
            id: messages
            account_id: 1
            chat_id: 2
        }
        Connections {
            target: core
            onCore_event: {
                chats.handle_event(context_id, kind, payload_json)
                messages.handle_event(context_id, kind, payload_json)
            }
            onStatus_changed: {
                if (core.status === 'ready') { chats.reload(); messages.reload() }
            }
        }
        function loaded() { return '' + chats.count }
        function picture() { info.set_picture('/pictures/chat-2.jpg'); return 'ok' }
        function land() { messages.send('ping'); return 'ok' }
        function heard() { return announced }
    }
";

#[test]
fn an_arrival_is_announced_once_the_list_has_settled() {
    let temp = std::env::temp_dir().join(format!("piirit-list-announces-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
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
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! call {
        ($name:expr) => {{
            let result = (*engine_ptr).invoke_method($name.into(), &[]);
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let mut plan = common::Plan::default();

    plan.after(2, move || unsafe {
        (*steps_ptr).push(("loaded", call!("loaded")));
        (*steps_ptr).push(("quiet", call!("heard")));
        (*steps_ptr).push(("picture", call!("picture")));
    });

    plan.after(1, move || unsafe {
        (*steps_ptr).push(("land", call!("land")));
    });

    plan.after(2, move || unsafe {
        (*steps_ptr).push(("heard", call!("heard")));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(
        value("loaded"),
        "2",
        "the list did not load, so this proves nothing. {context}"
    );
    assert_eq!(
        value("quiet"),
        "",
        "something was announced before anything arrived. {context}"
    );
    assert_eq!(value("land"), "ok", "sending failed. {context}");
    assert_eq!(value("picture"), "ok", "{context}");
    // Fake row summary is "last in <chat>"; real core's is message text.
    assert_eq!(
        value("heard"),
        "2:chat 2::last in 2:/pictures/chat-2.jpg|",
        "the arrival was not announced exactly once, with the chat's name, \
         its row's preview and its picture, after the list event that \
         follows it. {context}"
    );
}
