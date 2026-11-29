//! Draft still being written when chat is reopened. Leaving page writes draft; fresh page reads
//! it. Two calls, core answers concurrently: read must wait for write, else field comes up empty
//! while chat list says "Draft".
//!
//! Here: write held by gate file, page reopened meanwhile, gate lifted; text must be back. Then
//! the other way: field emptied while a write is held; the older write must not land last.

// Qt harness: see qml_conversation_open.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const DRAFT: &str = "half a thought";

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Piirit 1.0
    Item {
        Loader { id: loader }
        function open(url, accountId, chatId) {
            loader.setSource('', {})
            loader.setSource(url, {
                accountId: accountId,
                chatId: chatId,
                status: PageStatus.Active
            })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function leave() {
            loader.item.status = PageStatus.Deactivating
            return 'ok'
        }
        function comeBack() {
            loader.item.status = PageStatus.Active
            return 'ok'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            return null
        }
        function type(text) {
            var field = findIn(loader.item, 'messageField')
            if (!field) { return 'missing:messageField' }
            field.text = text
            return 'ok'
        }
        function typed() {
            var field = findIn(loader.item, 'messageField')
            return field ? field.text : 'missing:messageField'
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_chat_reopened_before_its_draft_is_written_still_shows_it() {
    let temp = std::env::temp_dir().join(format!("piirit-draft-slow-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();
    let journal = common::fresh_journal(&temp);
    let gate = temp.join("draft-gate");
    std::fs::write(&gate, b"").expect("drop the gate file");

    // SAFETY: single-threaded; set pre-Qt and before server inherits.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_FAKE_DRAFT_GATE", &gate);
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
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);
    let page = common::page_url_in(&tree, "ConversationPage.qml");
    let reopen = page.clone();
    let asked = journal.clone();
    let early = journal.clone();
    let lifted = gate.clone();
    let again = page.clone();
    let asked_again = journal;
    let dropped = gate.clone();
    let lifted_again = gate;

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    let count = |journal: &std::path::Path, method: &str| {
        common::methods(journal)
            .iter()
            .filter(|name| *name == method)
            .count()
    };

    let mut plan = common::Plan::default();

    plan.after(1, move || unsafe {
        (*steps_ptr).push(("open", call!("open", QString::from(page.clone()), 1, 1)));
    });
    // Leave and reopen in one turn: fastest a reader could be.
    plan.after(1, move || unsafe {
        (*steps_ptr).push(("typed", call!("type", QString::from(DRAFT))));
        (*steps_ptr).push(("left", call!("leave")));
        (*steps_ptr).push(("reopen", call!("open", QString::from(reopen.clone()), 1, 1)));
    });
    // Write reached core and is held there.
    plan.until(1, 30, move |last| unsafe {
        if count(&asked, "misc_set_draft") == 0 && !last {
            return false;
        }
        (*steps_ptr).push(("writes", count(&asked, "misc_set_draft").to_string()));
        true
    });
    // A read not waiting for the write would be answered (empty) by now.
    plan.after_busy(1, move || unsafe {
        (*steps_ptr).push(("early-reads", count(&early, "get_draft").to_string()));
        (*steps_ptr).push(("held", call!("typed")));
        std::fs::remove_file(&lifted).expect("lift the gate");
    });
    plan.until(1, 30, move |last| unsafe {
        let back = call!("typed");
        if back != DRAFT && !last {
            return false;
        }
        (*steps_ptr).push(("back", back));
        true
    });
    // Other words written (held), then field emptied: two calls, core free to answer second first.
    plan.after(1, move || unsafe {
        std::fs::write(&dropped, b"").expect("drop the gate file again");
        call!("type", QString::from("something else"));
        call!("leave");
        call!("comeBack");
        call!("type", QString::from(""));
        call!("leave");
    });
    plan.until(1, 30, move |last| {
        count(&asked_again, "misc_set_draft") == 2 || last
    });
    plan.after_busy(1, move || {
        std::fs::remove_file(&lifted_again).expect("lift the gate again");
    });
    plan.after(1, move || unsafe {
        (*steps_ptr).push(("again", call!("open", QString::from(again.clone()), 1, 1)));
    });
    plan.after(1, move || unsafe {
        (*steps_ptr).push(("emptied", call!("typed")));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(value("open"), "ok", "the page did not load. {context}");
    assert_eq!(value("typed"), "ok", "nothing was typed. {context}");
    assert_eq!(
        value("reopen"),
        "ok",
        "the page did not load a second time. {context}"
    );
    assert_eq!(
        value("writes"),
        "1",
        "leaving did not write the draft. {context}"
    );
    // First page's read only: second waits behind held write.
    assert_eq!(
        value("early-reads"),
        "1",
        "the reopened chat asked for its draft while the draft was still being written. {context}"
    );
    assert_eq!(
        value("back"),
        DRAFT,
        "a chat reopened while its draft was still being written came up empty. {context}"
    );
    assert_eq!(
        (value("again").as_str(), value("emptied").as_str()),
        ("ok", ""),
        "words written before the field was emptied came back as the draft. {context}"
    );
}
