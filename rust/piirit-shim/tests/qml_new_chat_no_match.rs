//! A search without a hit says so on New chat and on the page that picks a contact to send, not
//! "No contacts yet"; spaces around the name are not searched for.

// Qt harness: see qml_group_page.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader }
        function load(url, props) {
            loader.setSource('', {})
            loader.setSource(url, JSON.parse(props))
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            if (node.forceLayout) { node.forceLayout() }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            if (node.contentItem && node.contentItem !== node) {
                var inside = findIn(node.contentItem, name)
                if (inside) { return inside }
            }
            return node.menu ? findIn(node.menu, name) : null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            return item ? '' + item[property] : 'missing:' + name
        }
        function search(text) {
            findIn(loader.item, 'searchField').text = text
            return 'ok'
        }
    }
";

#[test]
fn a_search_without_a_hit_does_not_claim_there_are_no_contacts() {
    let temp = common::temp_tree("new_chat_no_match");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(common::stubs_dir().to_string_lossy().into_owned().into());
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let core_ptr = std::ptr::addr_of!(core_box);
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let call = move |name: &str, args: &[&str]| -> String {
        let args: Vec<QVariant> = args.iter().map(|arg| QString::from(*arg).into()).collect();
        // SAFETY: called only while `engine.exec()` runs below; engine outlives it.
        let result = unsafe { (*engine_ptr).invoke_method(name.into(), &args) };
        QString::from_qvariant(result)
            .unwrap_or_default()
            .to_string()
    };
    let seen: common::Steps = common::Steps::default();
    let mut plan = common::Plan::default();
    // SAFETY: as `call`.
    plan.until(1, 30, move |_| unsafe { common::ready(&*core_ptr) });
    for page in ["NewChatPage.qml", "AttachContactPage.qml"] {
        plan.after(0, move || {
            call("load", &[&common::page_url(page), r#"{"accountId":1}"#]);
        });
        plan.until(1, 30, move |_| {
            !["", "0"].contains(&call("get", &["contacts", "count"]).as_str())
        });
        // Space after a name: finds them all the same.
        plan.after(0, move || {
            call("search", &["Ada "]);
        });
        let at = seen.clone();
        plan.until(1, 30, move |last| {
            let query = call("get", &["contacts", "query"]);
            if query.is_empty() && !last {
                return false;
            }
            common::record(&at, page, format!("searched {query:?}").into());
            call("search", &["zzqq"]);
            true
        });
        let at = seen.clone();
        plan.until(1, 30, move |last| {
            if call("get", &["contactsPlaceholder", "enabled"]) != "true" && !last {
                return false;
            }
            let text = call("get", &["contactsPlaceholder", "text"]);
            let hint = call("get", &["contactsPlaceholder", "hintText"]);
            common::record(&at, page, format!("{text}|{hint}").into());
            true
        });
    }
    // SAFETY: as `call`.
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    let steps = seen.borrow().clone();
    let said: Vec<(&str, &str)> = steps
        .iter()
        .map(|(page, said)| (page.as_str(), said.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("NewChatPage.qml", "searched \"Ada\""),
            ("NewChatPage.qml", "Nobody matches|"),
            ("AttachContactPage.qml", "searched \"Ada\""),
            ("AttachContactPage.qml", "Nobody matches|"),
        ],
        "a search without a hit, on a profile with contacts"
    );
}
