//! Block in a request's row menu asks first, as in the chat. A group has no Block: core can't block
//! one, it deletes it; the row's Delete, with its countdown, is there for that.

// Qt harness: see qml_mute_flow.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        property string pushed: ''
        QtObject {
            id: stack
            property bool busy: false
            property QtObject dialog: QtObject { signal accepted(); signal rejected() }
            function push(url, props) {
                pushed += ('' + url).split('/').pop() + ':' + props.contactName + '|'
                return dialog
            }
        }
        function stackObject() { return stack }
        function load(url) { loader.setSource(url, { accountId: 1 }) }
        /// Every item so named, in tree order: one per chat row.
        function all(node, name, found) {
            if (!node) { return found }
            if (node.objectName === name && found.indexOf(node) < 0) { found.push(node) }
            if (node.forceLayout) { node.forceLayout() }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) { all(kids[i], name, found) }
            if (node.contentItem && node.contentItem !== node) { all(node.contentItem, name, found) }
            return node.menu ? all(node.menu, name, found) : found
        }
        /// Rows: chat 1, one-to-one; chat 2, a group.
        function offered(name) {
            return all(loader.item, name, []).slice(0, 2).map(function (item) {
                return item.visible
            }).join()
        }
        function words(name) {
            return all(loader.item, name, []).slice(0, 2).map(function (item) {
                return item.text
            }).join()
        }
        function block() { all(loader.item, 'blockItem', [])[0].clicked(); return pushed }
        function accept() { stack.dialog.accepted(); return 'ok' }
    }
";

#[test]
fn blocking_a_request_from_the_list_asks_first() {
    let temp = common::temp_tree("list-block-asks");
    let journal = common::fresh_journal(&temp);
    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_REQUESTS", "1,2");
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(common::stubs_dir().to_string_lossy().into_owned().into());
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    let stack = engine.invoke_method("stackObject".into(), &[]);
    engine.set_property("pageStack".into(), stack);
    core_box
        .pinned()
        .borrow_mut()
        .start(env!("CARGO_BIN_EXE_fake-core-server").into());
    let core_ptr = std::ptr::addr_of!(core_box);
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: called only while `engine.exec()` runs below; engine outlives it.
    let call = move |name: &str, args: &[QVariant]| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), args))
            .unwrap_or_default()
            .to_string()
    };
    let mut plan = common::Plan::default();
    // SAFETY: as `call`.
    plan.until(1, 30, move |_| unsafe { common::ready(&*core_ptr) });
    plan.after(0, move || {
        call(
            "load",
            &[QString::from(common::page_url("ChatListPage.qml")).into()],
        );
    });
    let seen = common::Steps::default();
    let (at, calls) = (seen.clone(), journal.clone());
    plan.until(1, 30, move |last| {
        let rows = call("offered", &[QString::from("deleteItem").into()]);
        if rows != "true,true" && !last {
            return false;
        }
        for item in ["acceptItem", "blockItem", "deleteItem"] {
            let offered = call("offered", &[QString::from(item).into()]);
            common::record(&at, item, offered.into());
        }
        let words = call("words", &[QString::from("deleteItem").into()]);
        common::record(&at, "words", words.into());
        common::record(&at, "asked", call("block", &[]).into());
        true
    });
    let at = seen.clone();
    plan.after(2, move || {
        common::record(&at, "before", format!("{:?}", blocks(&calls)).into());
        call("accept", &[]);
    });
    // SAFETY: as `call`.
    plan.after(1, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    let steps = seen.borrow();
    let value = |label: &str| common::value_of(&steps, label).to_string();
    assert_eq!(
        [value("acceptItem"), value("blockItem"), value("deleteItem")],
        ["true,true", "true,false", "true,true"],
        "Accept, Block, Delete on a person's request and a group's. {steps:?}"
    );
    // Deleting a group request leaves nothing.
    assert_eq!(value("words"), "Delete,Delete", "{steps:?}");
    assert_eq!(
        value("asked"),
        "BlockContactDialog.qml:chat 1|",
        "{steps:?}"
    );
    assert_eq!(
        value("before"),
        "[]",
        "blocked before the answer. {steps:?}"
    );
    assert_eq!(blocks(&journal), ["[1,1]"], "the answer did not block");
}

/// Chats blocked, as core was told.
fn blocks(journal: &std::path::Path) -> Vec<String> {
    common::calls(journal)
        .into_iter()
        .filter(|(name, _)| name == "block_chat")
        .map(|(_, params)| params.to_string())
        .collect()
}
