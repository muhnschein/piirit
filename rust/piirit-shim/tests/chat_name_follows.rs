//! Conversation name follows rename, from events that can change it.
//!
//! Header name comes from chat list at open; a rename heard only from group page would leave
//! contact- or other-device-renamed chat stale. Says so only when changed.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property int changes: 0
        // The conversation's model, on the group; and the group page's,
        // which is what renames it. The chat is set once the core is up,
        // as it is in the app: a conversation is only ever opened from
        // a list the core filled.
        ChatMessages { id: messages; account_id: 1; onChat_name_changed: changes += 1 }
        ChatInfo { id: info; account_id: 1 }
        function open() { messages.chat_id = 2; info.chat_id = 2; return 'ok' }
        Connections {
            target: core
            onCore_event: {
                messages.handle_event(context_id, kind, payload_json)
                info.handle_event(context_id, kind, payload_json)
            }
        }
        function name() { return messages.chat_name }
        function changed() { return '' + changes }
        function rename(name) { info.rename(name); return 'ok' }
    }
";

#[test]
fn the_name_over_the_messages_follows_a_rename() {
    let temp = std::env::temp_dir().join(format!("piirit-chat-name-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));

    piirit_shim::register_qml_types();

    let core_box = common::Shared::new(QObjectBox::new(DeltaChatCore::default()));
    let engine = common::engine();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_handle = engine.handle();
    let core_handle = core_box.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            steps_handle.push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    plan.until(1, 30, move |_| common::ready(&core_handle.get()));
    plan.after(0, move || {
        record!("open", call!("open"));
    });

    plan.until(1, 30, move |last| {
        if call!("name").is_empty() && !last {
            return false;
        }
        record!("loaded", call!("name"));
        record!("changes-loaded", call!("changed"));
        record!("rename", call!("rename", QString::from("Hikers")));
        true
    });

    plan.until(1, 30, move |last| {
        if call!("name") != "Hikers" && !last {
            return false;
        }
        record!("renamed", call!("name"));
        record!("changes-renamed", call!("changed"));
        engine_handle.quit();
        true
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(value("open"), "ok", "the chat was not opened. {context}");
    assert_eq!(
        value("loaded"),
        "chat 2",
        "the model did not read the chat's name on loading. {context}"
    );
    assert_eq!(
        value("changes-loaded"),
        "1",
        "reading the name once should say so once. {context}"
    );
    assert_eq!(value("rename"), "ok", "no rename. {context}");
    assert_eq!(
        value("renamed"),
        "Hikers",
        "the rename beside the conversation did not reach its model. {context}"
    );
    assert_eq!(
        value("changes-renamed"),
        "2",
        "the name was announced other than once per change. {context}"
    );
}
