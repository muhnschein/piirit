//! Searching chat list, archived list, one contact's chats. All must reach core.
//!
//! Filtering loaded rows finds only on-screen chats; archived is a disjoint list.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::Value;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatList { id: chats; account_id: 1 }
        function search(text) { chats.query = text }
        function showArchived() { chats.archived = true }
        function accept(chatId) { chats.accept_chat(chatId) }
        function block(chatId) { chats.block_chat(chatId) }
        function byContact(contactId) { chats.contact_id = contactId }
        Repeater {
            id: rows
            model: chats.rows
            Item { property int cid: model.chat_id }
        }
        function ids() {
            var ids = []
            for (var i = 0; i < rows.count; i++) { ids.push(rows.itemAt(i).cid) }
            return ids.join(',')
        }
    }
";

/// Parameters: (`accountId`, `listFlags`, `query`, `contactId`).
fn query_of(params: &Value) -> Option<&str> {
    params.get(2).and_then(Value::as_str)
}

fn contact_of(params: &Value) -> Option<u64> {
    params.get(3).and_then(Value::as_u64)
}

/// See [`query_of`].
fn flags_of(params: &Value) -> Option<u64> {
    params.get(1).and_then(Value::as_u64)
}

/// Every `get_chatlist_entries` call's parameters, in order.
fn entry_calls(journal: &std::path::Path) -> Vec<Value> {
    common::calls(journal)
        .into_iter()
        .filter(|(method, _)| method == "get_chatlist_entries")
        .map(|(_, params)| params)
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_search_and_the_archived_list_are_asked_of_the_core() {
    let temp = std::env::temp_dir().join(format!("piirit-chat-filters-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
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
    let core_ptr = std::ptr::addr_of!(core_box);

    let mut plan = common::Plan::default();

    plan.until(1, 30, move |_| unsafe { common::ready(&*core_ptr) });
    plan.after(0, move || unsafe {
        (*engine_ptr).load_data(QByteArray::from(PROBE_QML));
    });

    // Ordinary list asked first, then the search.
    let asked = journal.clone();
    plan.until(1, 30, move |_| !entry_calls(&asked).is_empty());
    plan.after(0, move || unsafe {
        (*engine_ptr).invoke_method("search".into(), &[QVariant::from(QString::from("anna"))]);
    });

    let asked = journal.clone();
    plan.until(1, 30, move |_| {
        entry_calls(&asked)
            .iter()
            .any(|params| query_of(params) == Some("anna"))
    });
    plan.after(0, move || unsafe {
        (*engine_ptr).invoke_method("showArchived".into(), &[]);
        (*engine_ptr).invoke_method("accept".into(), &[QVariant::from(7u32)]);
        (*engine_ptr).invoke_method("block".into(), &[QVariant::from(9u32)]);
    });

    plan.after(1, move || unsafe {
        (*engine_ptr).invoke_method("byContact".into(), &[QVariant::from(10u32)]);
    });

    let asked = journal.clone();
    plan.until(1, 30, move |last| {
        let methods = common::methods(&asked);
        let entries = entry_calls(&asked);
        let done = entries.iter().any(|params| flags_of(params) == Some(1))
            && entries.iter().any(|params| contact_of(params) == Some(10))
            && methods.iter().any(|name| name == "accept_chat")
            && methods.iter().any(|name| name == "block_chat");
        done || last
    });
    // Archived still set: contact's chats show all the same (core ignores it for them).
    let mut shown = String::new();
    let shown_ptr = std::ptr::addr_of_mut!(shown);
    plan.until(1, 30, move |last| unsafe {
        let ids = QString::from_qvariant((*engine_ptr).invoke_method("ids".into(), &[]))
            .map(|text| text.to_string())
            .unwrap_or_default();
        if ids != "1,2,3" && !last {
            return false;
        }
        *shown_ptr = ids;
        (*engine_ptr).quit();
        true
    });

    plan.run();
    engine.exec();

    let entries = entry_calls(&journal);
    assert!(
        !entries.is_empty(),
        "the model never asked the core for a chat list at all"
    );

    assert!(
        entries
            .iter()
            .any(|params| query_of(params) == Some("anna")),
        "the search text never reached the core, so a search can only find \
         chats already on screen. calls: {entries:?}"
    );
    assert!(
        entries.iter().any(|params| flags_of(params) == Some(1)),
        "the archived list was never asked for with DC_GCL_ARCHIVED_ONLY, \
         so it would show the ordinary chats again. calls: {entries:?}"
    );
    assert!(
        entries.iter().any(|params| contact_of(params) == Some(10)),
        "one contact's chats were never asked of the core by contact. calls: {entries:?}"
    );
    // First load: neither search nor archive.
    let first = entries.first().cloned().unwrap_or(Value::Null);
    assert_eq!(
        query_of(&first),
        None,
        "the ordinary list was loaded with a query. calls: {entries:?}"
    );
    assert_eq!(
        (flags_of(&first), contact_of(&first)),
        (None, None),
        "the ordinary list was loaded with list flags or for one contact. calls: {entries:?}"
    );

    assert_eq!(
        shown, "1,2,3",
        "one contact's chats, ordinary and archived, were not all shown while the \
         archived flag was set. calls: {entries:?}"
    );

    let methods = common::methods(&journal);
    assert!(
        methods.iter().any(|name| name == "accept_chat"),
        "accepting a contact request asked the core nothing. calls: {methods:?}"
    );
    assert!(
        methods.iter().any(|name| name == "block_chat"),
        "blocking a contact request asked the core nothing. calls: {methods:?}"
    );

    let _ = std::fs::remove_dir_all(&temp);
}
