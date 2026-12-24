//! Own channel's page offers Edit: core takes its owner's edits, though `selfInGroup` is false there.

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
    }
";

#[test]
fn an_own_channel_can_be_edited() {
    let temp = common::temp_tree("own-channel-edit");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_OWN_CHANNELS", "2");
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
    let at = seen.clone();
    plan.after(0, move || {
        let url = common::page_url("GroupPage.qml");
        let page = call("load", &[&url, r#"{"accountId":1,"chatId":2}"#]);
        common::record(&at, "load", page.into());
    });
    let at = seen.clone();
    plan.until(1, 30, move |last| {
        if call("get", &["chat", "loaded"]) != "true" && !last {
            return false;
        }
        for item in [
            "groupMenu",
            "editGroup",
            "leaveButton",
            "deleteChat",
            "membersRow",
        ] {
            common::record(&at, item, call("get", &[item, "visible"]).into());
        }
        for flag in ["can_edit", "can_edit_description"] {
            common::record(&at, flag, call("get", &["chat", flag]).into());
        }
        // SAFETY: as `call`.
        unsafe { (*engine_ptr).quit() };
        true
    });
    plan.run();
    engine.exec();
    let steps = seen.borrow().clone();
    let shown = |item: &str| common::value_of(&steps, item).to_string();
    assert_eq!(
        shown("groupMenu"),
        "true",
        "the page did not load: {steps:?}"
    );
    assert_eq!(
        shown("editGroup"),
        "true",
        "the owner's channel page has no Edit channel: {steps:?}"
    );
    assert_eq!(
        [shown("can_edit"), shown("can_edit_description")],
        ["true", "true"],
        "name and picture, description: {steps:?}"
    );
    // Core has no leaving one's own channel.
    assert_eq!(
        [
            shown("leaveButton"),
            shown("deleteChat"),
            shown("membersRow")
        ],
        ["false", "true", "true"],
        "own channel: Leave, Delete, Members: {steps:?}"
    );
}
