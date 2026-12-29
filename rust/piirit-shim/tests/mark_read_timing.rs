//! Opening chat clears unread badge, even if page wasn't on screen at arrival.
//!
//! `reading_history` stops receipts for unseen messages. Driven by `readerIsLooking`, false until
//! page transition ends; a local fetch can finish first. Checked once at load, chat was never
//! marked read: badge stayed, as later code marks only arriving messages.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::Value;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        // True at load: the page is still transitioning in, which is what
        // ConversationPage's readerIsLooking reports until it is Active.
        ChatMessages {
            id: messages
            account_id: 1
            chat_id: 1
            reading_history: true
        }
        function arrive() { messages.reading_history = false }
        function count() { return messages.count }
    }
";

#[test]
fn a_chat_opened_before_its_page_settles_is_still_marked_read() {
    let temp = std::env::temp_dir().join(format!("piirit-mark-read-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));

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

    // The load has finished by now, and nothing should have been marked:
    // as far as the app knows nobody is looking yet.
    let during_load = common::Shared::cell(Vec::new());
    let during_handle = during_load.handle();
    plan.after(2, move || {
        during_handle.set(common::methods(std::path::Path::new(
            &std::env::var("PIIRIT_FAKE_JOURNAL").unwrap_or_default(),
        )));
        // Page finishes transition: reader now looking.
        engine_handle.invoke_method("arrive".into(), &[]);
    });

    plan.after(3, move || {
        engine_handle.quit();
    });

    plan.run();
    engine.exec();
    let during_load = during_load.take();

    let calls = common::calls(&journal);
    assert_outcome(&calls, &during_load);
}

fn assert_outcome(calls: &[(String, Value)], during_load: &[String]) {
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
    let context = format!("calls: {names:?}");

    assert!(
        !during_load.iter().any(|name| name == "marknoticed_chat"),
        "the chat was marked read while the reader was still not looking, \
         which is what reading_history exists to prevent. \
         during load: {during_load:?}"
    );
    assert!(
        names.contains(&"marknoticed_chat"),
        "the reader started looking and the chat was never marked read, so \
         its unread badge never clears. {context}"
    );
}
