//! Message field on real page: keyboard kept over a send, word still being typed counts.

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
        function open(url, sharedText) {
            loader.setSource(url, { accountId: 1, chatId: 1, chatName: 'chat 1',
                                    sharedText: sharedText })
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
fn the_keyboard_stays_up_over_a_send() {
    assert_eq!(said("keyboard"), "stays up");
}

#[test]
fn opening_the_tray_takes_the_keyboard_down() {
    assert_eq!(said("tray"), "true, tray open: false");
}

#[test]
fn a_word_still_being_typed_can_be_sent() {
    assert_eq!(said("composing"), "false, composing: true");
}
