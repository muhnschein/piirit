//! Chat with an unread message above ones already read: page offers the way up to it, until it was
//! on screen.

// Qt harness: see qml_saved_sender.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import QtQuick.Window 2.0
    import Sailfish.Silica 1.0
    Item {
        width: 540
        height: 960
        property QtObject pageStack: QtObject {
            function push(page, properties) { return null }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        // App counts as in front only with an active window.
        Window { visible: true; Component.onCompleted: requestActivate() }
        Loader { id: loader; anchors.fill: parent }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 1, chatName: 'Ada',
                                    status: PageStatus.Active })
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                   ? findIn(node.contentItem, name) : null
        }
        function shown() { return findIn(loader.item, 'lateButton').visible ? 'yes' : '' }
        function seen() { return findIn(loader.item, 'messages').late_from === 0 ? 'yes' : '' }
        function press() { findIn(loader.item, 'lateButton').clicked() }
        function place() {
            var list = findIn(loader.item, 'lateButton').parent.children
            var messages = findIn(loader.item, 'messages')
            for (var i = 0; i < list.length; i++) {
                if (list[i].firstShown !== undefined) {
                    return 'first=' + list[i].firstShown + ' following=' + list[i].following
                           + ' late=' + messages.late_from + ' button=' + shown()
                }
            }
            return 'no list'
        }
    }
";

#[test]
fn the_page_leads_up_to_a_late_message_until_it_was_seen() {
    let temp = common::temp_tree("late-button");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();
    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        // Window needs a renderer; no OpenGL here.
        std::env::set_var("QT_QUICK_BACKEND", "software");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        // Messages 1 to 60: 2 is fresh, the rest read.
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "60");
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
    let steps = common::Steps::default();
    let mut plan = common::Plan::default();
    // SAFETY for every block: fire only inside `exec()` on this thread; engine outlives it.
    let ask = move |name: &str| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), &[]))
            .unwrap_or_default()
            .to_string()
    };
    let url = common::page_url_in(&tree, "ConversationPage.qml");
    plan.after(1, move || unsafe {
        (*engine_ptr).invoke_method("load".into(), &[QVariant::from(QString::from(url))]);
    });
    for (label, wait) in [("opened", "shown"), ("seen", "seen")] {
        let recorded = steps.clone();
        plan.until(1, 20, move |last| {
            let done = !ask(wait).is_empty();
            if done || last {
                common::record(&recorded, label, ask("place").into());
                if done && wait == "shown" {
                    ask("press");
                }
            }
            done || last
        });
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    let steps = steps.borrow();
    let opened = common::value_of(&steps, "opened");
    assert!(
        opened.ends_with("following=true late=2 button=yes") && !opened.starts_with("first=0 "),
        "{opened}"
    );
    assert_eq!(
        common::value_of(&steps, "seen"),
        "first=0 following=false late=0 button="
    );
}
