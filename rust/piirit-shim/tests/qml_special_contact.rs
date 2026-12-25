//! Page of Saved Messages offers nothing core refuses for contact 1, the reader: no Block, Edit
//! name, encryption info. Named as its chat, not "Me".

// Qt harness: see qml_unencrypted_chats.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        property int opened: 0
        property QtObject pageStack: QtObject { function push(url, props) { opened++ } }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 1, chatName: 'Saved messages' })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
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
        function offers() {
            if (!loader.item || loader.item.contactId === 0) { return '' }
            var out = ['contact ' + loader.item.contactId]
            var names = ['shareContact', 'blockContact', 'editName', 'encryptionInfo',
                         'encryptionLabel', 'ownNameLabel']
            for (var i = 0; i < names.length; i++) {
                if (findIn(loader.item, names[i]).visible) { out.push(names[i]) }
            }
            out.push(findIn(loader.item, 'nameLabel').name)
            // Own photo set, chat has no icon: none drawn, none opened.
            loader.item.avatarPath = '/tmp/me.png'
            loader.item.showPicture()
            out.push('opened ' + opened)
            return out.join(', ')
        }
    }
";

#[test]
fn saved_messages_page_offers_nothing_core_refuses() {
    let temp = common::temp_tree("special-contact");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_SELF_TALK", "1");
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
    plan.after(1, move || unsafe {
        let url = QString::from(common::page_url("ContactPage.qml"));
        (*engine_ptr).invoke_method("load".into(), &[QVariant::from(url)]);
    });
    let recorded = steps.clone();
    plan.until(1, 30, move |last| unsafe {
        let offers = QString::from_qvariant((*engine_ptr).invoke_method("offers".into(), &[]))
            .unwrap_or_default();
        let done = !offers.to_string().is_empty();
        if done || last {
            common::record(&recorded, "offers", offers);
            (*engine_ptr).quit();
        }
        done
    });
    plan.run();
    engine.exec();
    let steps = steps.borrow();
    assert_eq!(
        common::value_of(&steps, "offers"),
        "contact 1, chat 1, opened 0",
        "the page of a chat with oneself offers actions core refuses for contact 1"
    );
}
