//! Request turned down inside its chat: chat goes too, also with its info page on top.

// Qt harness: see qml_quote_jump.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        // Rule of Silica's PageStack.js: pop(page) goes down TO `page`, pop() closes the top one.
        property QtObject pageStack: QtObject {
            property var open: []
            function push(page, properties) { return probe.question }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
            function previousPage(page) {
                if (open.indexOf(page) < 0) {
                    throw new Error('Cannot find previousPage for argument not present in stack')
                }
                return open[open.indexOf(page) - 1]
            }
            function completeAnimation() {}
            function pop(target) {
                var left = open.slice()
                if (target === undefined) { left.pop() }
                while (target !== undefined && left[left.length - 1] !== target) { left.pop() }
                open = left
            }
        }
        // Dialog a push answers with; Silica takes it off the stack before core answers.
        property QtObject question: QtObject { signal accepted() }
        property QtObject list: QtObject { objectName: 'chat list' }
        property QtObject info: QtObject { objectName: 'info page' }
        property string said: ''
        Loader { id: loader }
        Connections {
            target: loader.item ? findIn(loader.item, 'messages') : null
            // After page's own handler.
            onClosed: later.start()
        }
        Timer {
            id: later
            interval: 100
            onTriggered: {
                var top = pageStack.open[pageStack.open.length - 1]
                said = top === loader.item ? 'the blocked chat' : top.objectName
            }
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 1, chatName: 'Mira' })
            pageStack.open = [list, loader.item]
        }
        function block(infoOpen) {
            findIn(loader.item, 'declineButton').clicked(null)
            if (infoOpen) { pageStack.open = [list, loader.item, info] }
            question.accepted()
        }
        function verdict() { return said }
    }
";

#[test]
fn blocking_a_contact_request_leaves_its_chat() {
    assert_eq!(
        on_top_after_block(false),
        "chat list",
        "Block left the reader in the chat"
    );
}

#[test]
fn blocking_with_the_info_page_open_leaves_both() {
    assert_eq!(on_top_after_block(true), "chat list");
}

/// Page left on top once core blocked.
fn on_top_after_block(info_open: bool) -> String {
    let temp = common::temp_tree("request-left");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_REQUESTS", "1");
    }
    let tree = common::qml_tree_without_enter_key();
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
    let seen: std::rc::Rc<std::cell::RefCell<String>> = std::rc::Rc::default();

    let mut plan = common::Plan::default();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
    plan.after(1, move || unsafe {
        (*engine_ptr).invoke_method("load".into(), &[QVariant::from(QString::from(url))]);
    });
    plan.after(1, move || unsafe {
        (*engine_ptr).invoke_method("block".into(), &[QVariant::from(info_open)]);
    });
    let said = seen.clone();
    plan.until(1, 30, move |last| unsafe {
        let answer = (*engine_ptr).invoke_method("verdict".into(), &[]);
        *said.borrow_mut() = QString::from_qvariant(answer)
            .map(|v| v.to_string())
            .unwrap_or_default();
        let done = !said.borrow().is_empty() || last;
        if done {
            (*engine_ptr).quit();
        }
        done
    });
    plan.run();
    engine.exec();

    let on_top = seen.borrow().clone();
    on_top
}
