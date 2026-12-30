//! Saved Messages names who wrote a copied message, as a group does.

#![allow(clippy::expect_used)]

use std::rc::Rc;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        property QtObject pageStack: QtObject {
            function push(page, properties) { return null }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 1, chatName: 'Saved messages',
                                    status: PageStatus.Active })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function findIn(node, name, fits) {
            if (!node) { return null }
            if (node.objectName === name && (!fits || fits(node))) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name, fits)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                   ? findIn(node.contentItem, name, fits) : null
        }
        function copy() {
            var bubble = findIn(loader.item, 'messageDelegate', function(b) {
                return !b.isOutgoing && !b.isInfo && b.senderName.length > 0
            })
            if (!bubble) { return '' }
            return 'self-talk=' + findIn(loader.item, 'messages').is_self_talk
                 + ' from=' + bubble.senderName
                 + ' name-shown=' + findIn(bubble, 'senderLabel').visible
        }
    }
";

#[test]
fn a_copy_in_saved_messages_names_its_sender() {
    let temp = common::temp_tree("saved-sender");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("PIIRIT_FAKE_SELF_TALK", "1");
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
    let steps = common::Steps::default();
    let mut plan = common::Plan::default();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
    plan.after(1, move || {
        engine_handle.invoke_method("load".into(), &[QVariant::from(QString::from(url))]);
    });
    let recorded = Rc::clone(&steps);
    plan.until(1, 30, move |last| {
        let copy = QString::from_qvariant(engine_handle.invoke_method("copy".into(), &[]))
            .unwrap_or_default();
        let done = !copy.to_string().is_empty();
        if done || last {
            common::record(&recorded, "copy", copy);
            engine_handle.quit();
        }
        done
    });
    plan.run();
    engine.exec();
    let steps = steps.borrow();
    assert_eq!(
        common::value_of(&steps, "copy"),
        "self-talk=true from=Ada Lovelace name-shown=true",
        "a message Ada wrote stands in Saved Messages without her name"
    );
}
