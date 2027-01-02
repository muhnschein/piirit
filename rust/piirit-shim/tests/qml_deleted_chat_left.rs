//! "Delete chat" on the contact or group page, swiped back during the countdown: page is off the
//! stack when core answers, the chat below closes all the same. So does a chat under a page of
//! people (who reacted, message info), where the contact page was opened from; another chat stays
//! open.

#![allow(clippy::expect_used)]

use std::rc::Rc;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        // Silica's PageStack.js: attached page leaves the stack as the back swipe starts, but lives
        // on; previousPage of a page off the stack throws.
        property QtObject pageStack: QtObject {
            property var open: []
            function completeAnimation() {}
            function find(matches) {
                for (var i = open.length - 1; i >= 0; i--) {
                    if (matches(open[i])) { return open[i] }
                }
                return null
            }
            function previousPage(page) {
                if (open.indexOf(page) < 0) {
                    throw new Error('Cannot find previousPage for argument not present in stack')
                }
                return open[open.indexOf(page) - 1]
            }
            function pop(target) {
                var left = open.slice()
                while (left[left.length - 1] !== target) { left.pop() }
                open = left
            }
        }
        property QtObject list: QtObject { objectName: 'chat list' }
        property QtObject chat: QtObject { objectName: 'the chat'; property int chatId: 1 }
        property QtObject people: QtObject { objectName: 'message info' }
        property string said: ''
        Loader { id: loader }
        Connections {
            target: loader.item ? findIn(loader.item, 'chat') : null
            // After page's own handler.
            onClosed: later.start()
        }
        Timer {
            id: later
            interval: 100
            onTriggered: said = 'on top after Delete chat: '
                                + pageStack.open[pageStack.open.length - 1].objectName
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
        function load(url, chatId, overPeople, openChat) {
            said = ''
            chat.chatId = openChat
            loader.setSource(url, { accountId: 1, chatId: chatId, chatName: 'Ada' })
            pageStack.open = overPeople ? [list, chat, people, loader.item]
                                        : [list, chat, loader.item]
        }
        function deleteAndSwipeBack(overPeople) {
            findIn(loader.item, 'deleteChat').clicked(null)
            if (overPeople) { return }
            pageStack.open = [list, chat]
            loader.item.status = PageStatus.Deactivating
        }
        function verdict() { return said }
    }
";

#[test]
fn a_chat_deleted_from_its_info_page_is_left_even_if_swiped_back_early() {
    let temp = common::temp_tree("deleted-chat-left");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let engine_handle = engine.handle();
    let seen: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();

    let mut plan = common::Plan::default();
    for (page, chat, over_people, open_chat) in [
        ("ContactPage.qml", 1, false, 1),
        ("GroupPage.qml", 2, false, 2),
        ("ContactPage.qml", 3, true, 3),
        // Group open, its member's own chat deleted.
        ("ContactPage.qml", 4, true, 9),
    ] {
        plan.after(1, move || {
            let url = QString::from(common::page_url(page));
            engine_handle.invoke_method(
                "load".into(),
                &[
                    url.into(),
                    chat.into(),
                    over_people.into(),
                    open_chat.into(),
                ],
            );
        });
        plan.after(1, move || {
            engine_handle.invoke_method("deleteAndSwipeBack".into(), &[over_people.into()]);
        });
        let said = Rc::clone(&seen);
        plan.until(1, 30, move |last| {
            let answer = engine_handle.invoke_method("verdict".into(), &[]);
            let answer = QString::from_qvariant(answer)
                .unwrap_or_default()
                .to_string();
            let done = !answer.is_empty() || last;
            if done {
                said.borrow_mut().push(answer);
            }
            done
        });
    }
    plan.after(0, move || engine_handle.quit());
    plan.run();
    engine.exec();

    assert_eq!(
        *seen.borrow(),
        [
            "on top after Delete chat: chat list",
            "on top after Delete chat: chat list",
            "on top after Delete chat: chat list",
            "on top after Delete chat: message info",
        ],
        "wrong page left open (contact, group page, contact page over message info in its own chat, \
         in a group)"
    );
}
