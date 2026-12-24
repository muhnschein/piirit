//! Message field on real page: cursor after text put in it, keyboard kept over a send, word
//! still being typed counts.

// Qt harness: see qml_quote_jump.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        property QtObject pageStack: QtObject {
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        Loader { id: loader; focus: true }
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
        function field() { return findIn(loader.item, 'messageField') }
        function cursor() { return field().text + ', cursor at ' + field().cursorPosition }
        function open(url, sharedText) {
            loader.setSource(url, { accountId: 1, chatId: 1, chatName: 'chat 1',
                                    sharedText: sharedText })
        }
        // Row menu's Edit on 'hello', over words not sent yet.
        function edit(url) {
            open(url, '')
            field().text = 'later'
            findIn(loader.item, 'messageList').editRequested(1, 'hello')
            var editing = cursor()
            loader.item.cancelEdit()
            return editing + '; ' + cursor()
        }
        function shared(url) { open(url, 'look'); return cursor() }
        function draft(url) {
            open(url, '')
            var messages = findIn(loader.item, 'messages')
            messages.draft_more('unsent')
            return cursor()
        }
        function keyboard(url) {
            open(url, '')
            return field().focusOutBehavior === FocusBehavior.KeepFocus
                    ? 'stays up' : 'closes on a tap on send'
        }
        function tray(url) {
            open(url, '')
            field().focus = true
            var before = field().focus
            findIn(loader.item, 'attachButton').open = true
            return before + ', tray open: ' + field().focus
        }
        // Tap in conversation; send button is inside input row.
        function tapAway(url) {
            open(url, '')
            var off = findIn(loader.item, 'keyboardDismiss')
            field().focus = true
            off.clickedOutside(0, 0)
            return field().focus + ', covers ' + (off.height === findIn(loader.item, 'inputRow').height)
        }
        function composing(url) {
            open(url, '')
            var empty = findIn(loader.item, 'sendButton').enabled
            field().inputMethodComposing = true
            return empty + ', composing: ' + findIn(loader.item, 'sendButton').enabled
        }
    }
";

/// What probe's `script` says of a page just opened.
fn said(script: &str) -> String {
    let temp = common::temp_tree(&format!("message-field-{script}"));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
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
    let url = QString::from(common::page_url_in(&tree, "ConversationPage.qml"));
    let answer = engine.invoke_method(script.into(), &[QVariant::from(url)]);
    QString::from_qvariant(answer)
        .map(|value| value.to_string())
        .unwrap_or_default()
}

#[test]
fn edit_and_its_cancel_put_the_cursor_after_the_text() {
    assert_eq!(
        said("edit"),
        "hello, cursor at 5; later, cursor at 5",
        "typing after Edit goes in front of the message"
    );
}

#[test]
fn text_shared_into_a_chat_has_the_cursor_after_it() {
    assert_eq!(said("shared"), "look, cursor at 4");
}

#[test]
fn a_draft_has_the_cursor_after_it() {
    assert_eq!(said("draft"), "unsent, cursor at 6");
}

#[test]
fn the_keyboard_stays_up_over_a_send() {
    assert_eq!(said("keyboard"), "stays up");
}

#[test]
fn a_tap_in_the_conversation_takes_the_keyboard_down() {
    assert_eq!(said("tapAway"), "false, covers true");
}

#[test]
fn opening_the_tray_takes_the_keyboard_down() {
    assert_eq!(said("tray"), "true, tray open: false");
}

#[test]
fn a_word_still_being_typed_can_be_sent() {
    assert_eq!(said("composing"), "false, composing: true");
}
