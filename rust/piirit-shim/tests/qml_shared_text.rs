//! Text shared into a chat goes after the unsent draft waiting there, not over it.

// Qt harness: see qml_drafts.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader }
        function open(url, shared) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: 1, chatId: 1, sharedText: shared,
                                    status: PageStatus.Active })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function leave() { loader.item.status = PageStatus.Deactivating; return 'ok' }
        function field(node) {
            if (!node || node.objectName === 'messageField') { return node || null }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = field(kids[i])
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node ? field(node.contentItem) : null
        }
        function type(text) { field(loader.item).text = text; return 'ok' }
        // Share picked the chat that is open.
        function more(text) { loader.item.addShared('', text); return 'ok' }
        function typed() { return field(loader.item).text }
    }
";

#[test]
fn text_shared_into_a_chat_keeps_the_draft_waiting_there() {
    let temp = std::env::temp_dir().join(format!("piirit-shared-text-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();
    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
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
    let mut seen: Vec<String> = Vec::new();
    let seen_ptr: *mut Vec<String> = std::ptr::addr_of_mut!(seen);
    let page = common::page_url_in(&tree, "ConversationPage.qml");
    let call = move |name: &str, args: &[&str]| {
        let args: Vec<QVariant> = args.iter().map(|arg| QString::from(*arg).into()).collect();
        // SAFETY: fires only while `exec()` runs on this thread; engine outlives it.
        let result = unsafe { (*engine_ptr).invoke_method(name.into(), &args) };
        let result = QString::from_qvariant(result).unwrap_or_default();
        unsafe { (*seen_ptr).push(format!("{name}={result}")) };
    };

    let mut plan = common::Plan::default();
    let url = page.clone();
    plan.after(1, move || call("open", &[&url, ""]));
    plan.after(1, move || {
        call("type", &["half a message"]);
        call("leave", &[]);
    });
    // Share sheet: same chat picked, text handed over.
    let url = page.clone();
    plan.after(1, move || call("open", &[&url, "a shared note"]));
    // Past the draft's 1 s debounce; then back without sending, and the chat opened again.
    plan.after(3, move || call("leave", &[]));
    plan.after(1, move || call("open", &[&page, ""]));
    plan.after(2, move || unsafe {
        call("more", &["another"]);
        call("typed", &[]);
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let drafts: Vec<_> = common::calls(&journal)
        .into_iter()
        .filter(|(name, _)| name.contains("draft"))
        .collect();
    assert_eq!(
        seen.last().map(String::as_str),
        Some("typed=half a message\na shared note\nanother"),
        "the half-written message or the shared text is gone: {seen:?}, {drafts:?}"
    );
}
