//! Delete in the chat list leaves a group first: deleted alone, the next message brings it back.
//! Not left, not deleted: afterwards nobody could leave it.

// Qt harness: see qml_mute_flow.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        QtObject {
            id: stack
            property bool busy: false
            function push(url) { return null }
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
        /// Row menu entry of the group, chat 2 (second row).
        function click(name) {
            var items = all(loader.item, name, [])
            if (items.length < 2 || !items[1].visible) { return 'missing' }
            words = items[0].text + '|' + items[1].text
            items[1].clicked()
            return 'clicked'
        }
        /// Entry's words on the one-to-one chat and on the group.
        property string words: ''
        function said() { return words }
        function failure() { return all(loader.item, 'errorBanner', [])[0].text }
    }
";

#[test]
fn deleting_a_group_from_the_list_leaves_it() {
    let temp = common::temp_tree("list-delete-leaves");
    let journal = common::fresh_journal(&temp);
    let refuse = temp.join("refuse");
    std::fs::write(&refuse, r#""leave_group""#).expect("arm the refusal");
    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_FAKE_FAIL_ONCE", &refuse);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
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
    plan.until(1, 30, move |_| {
        call("click", &[QString::from("deleteItem").into()]) == "clicked"
    });
    // Refused once: countdown, then error.
    let failure = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let told = failure.clone();
    plan.until(1, 30, move |last| {
        let failed = call("failure", &[]);
        if failed.is_empty() && !last {
            return false;
        }
        *told.borrow_mut() = failed;
        call("click", &[QString::from("deleteItem").into()]);
        true
    });
    let calls = journal.clone();
    let words = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let said = words.clone();
    // Silica's countdown first.
    plan.until(1, 30, move |last| {
        let deleted = common::methods(&calls)
            .iter()
            .any(|name| name == "delete_chat");
        if deleted || last {
            *said.borrow_mut() = call("said", &[]);
            // SAFETY: as `call`.
            unsafe { (*engine_ptr).quit() };
        }
        deleted
    });
    plan.run();
    engine.exec();
    let sent: Vec<_> = common::calls(&journal)
        .into_iter()
        .filter(|(name, _)| name == "leave_group" || name == "delete_chat")
        .map(|(name, params)| format!("{name}{params}"))
        .collect();
    assert_eq!(
        sent,
        ["leave_group[1,2]", "leave_group[1,2]", "delete_chat[1,2]"],
        "group deleted, reader still a member for everybody else. {failure:?}"
    );
    assert_ne!(*failure.borrow(), "", "refused leave goes unsaid");
    assert_eq!(
        *words.borrow(),
        "Delete|Leave and delete",
        "the entry does not say that the group is left too"
    );
}
