//! Core's own words reach it in the reader's language.
//!
//! Core writes its own text ("Draft" in chat preview, "Member %1$s added by %2$s."
//! in groups, errors); English until handed the rest. Window hands
//! `js/StockStrings.js` (all via `qsTr()`) before starting core, so the first
//! request is the table. Later tables go to running server; non-table refused
//! before core sees it.
//!
//! No catalog here, so table is English source. `piirit-app`'s translations test
//! checks catalogs.

// Qt harness: see qml_share.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::Value;

mod common;

/// Core 2.71's notice to profiles that had classic email: Delta Chat Android's
/// `devicemsg_no_more_unencrypted` verbatim.
const NO_MORE_UNENCRYPTED: &str = "To improve security further, Delta Chat does not support \
    sending and receiving unencrypted messages anymore.\n\nIf you were using unencrypted chats in \
    the past, they are not lost and remain readable. To keep sending and receiving unencrypted \
    email in the future, use a regular email app.";

/// Silica's `pageStack`; see `network_hint.rs`. Navigates nothing.
#[derive(QObject, Default)]
struct StackProbe {
    base: qt_base_class!(trait QObject),
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        property string errors: ''
        Loader { id: window }
        Connections {
            target: core
            onCore_error: errors += message + ';'
        }
        function loadWindow(url) {
            window.setSource(url, {})
            return window.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function hand(json) { core.set_stock_strings(json); return 'ok' }
        function heard() { return errors }
    }
";

/// Tables core was handed, in order.
fn tables(journal: &std::path::Path) -> Vec<Value> {
    common::calls(journal)
        .into_iter()
        .filter(|(name, _)| name == "set_stock_strings")
        .map(|(_, params)| params[0].clone())
        .collect()
}

#[test]
fn the_core_is_handed_the_readers_words_first_and_again_when_they_change() {
    let temp = std::env::temp_dir().join(format!("piirit-stock-strings-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // `EnterKey` has no stub; window reaches pages using it.
    let tree = common::qml_tree_without_enter_key();

    // SAFETY: single-threaded; set before Qt and server.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let stack_box = QObjectBox::new(StackProbe::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    common::register_dbus_enum();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.set_object_property("pageStack".into(), stack_box.pinned());
    engine.set_property(
        "rpcServerPath".into(),
        QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let window = format!("file://{}", tree.join("piirit.qml").display());
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);
    let first = journal.clone();
    let later = journal;

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let mut plan = common::Plan::default();

    // SAFETY: fire only while `exec()` runs on this thread; all they point at outlives it.
    plan.after(1, move || unsafe {
        assert_eq!(call!("loadWindow", QString::from(window)), "ok");
    });

    // Core up: first asked, then non-table, then table.
    plan.after(2, move || unsafe {
        let methods = common::methods(&first);
        (*steps_ptr).push(("first", methods.first().cloned().unwrap_or_default()));
        call!("hand", QString::from("[\"not a table\"]"));
        call!("hand", QString::from("{\"draft\": \"Entwurf\"}"));
        call!("hand", QString::from("{\"3\": \"Entwurf\"}"));
    });

    plan.after(1, move || unsafe {
        (*steps_ptr).push(("errors", call!("heard")));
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
    let handed = tables(&later);
    let context = format!("steps: {steps:?}, tables: {}", handed.len());

    assert_eq!(
        value("first"),
        "set_stock_strings",
        "the core was asked something before it had the reader's words, \
         and text it writes into a message as it arrives stays English. \
         {context}"
    );
    let table = handed.first().cloned().unwrap_or_default();
    let entries = table.as_object().map_or(0, serde_json::Map::len);
    assert!(
        entries >= 100,
        "the window handed over {entries} stock strings, not the table. {context}"
    );
    assert_eq!(table["3"], "Draft", "{context}");
    // Live location's start and end (#603).
    assert_eq!(table["64"], "Location streaming enabled.", "{context}");
    assert_eq!(table["65"], "Location streaming disabled.", "{context}");
    assert_eq!(table["129"], "Member %1$s added by %2$s.", "{context}");
    assert_eq!(table["250"], NO_MORE_UNENCRYPTED, "{context}");

    // Non-tables reached nobody; table did.
    assert_eq!(
        handed.len(),
        2,
        "expected the window's table and the one handed over later, and \
         nothing for the two that are not tables. {context}"
    );
    assert_eq!(handed[1], serde_json::json!({"3": "Entwurf"}), "{context}");
    let errors = value("errors");
    assert_eq!(
        errors.matches("stock strings:").count(),
        2,
        "a table that is not one was not reported. {context}"
    );
}
