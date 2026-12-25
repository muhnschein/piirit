//! Followed channel: core names only its owner and the reader, so neither chat nor page counts
//! members; leaving is worded for a channel, which its invite lets one back into. No edits: core
//! refuses a reader's.

// Qt harness: see qml_group_page.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        QtObject {
            id: stack
            property bool busy: false
            property var asked: ({})
            function push(url, props) { asked = props; return null }
        }
        function stackObject() { return stack }
        Loader { id: loader }
        /// What the page tells the dialog it opens.
        function leave() {
            findIn(loader.item, 'leaveButton').clicked()
            return JSON.stringify(stack.asked)
        }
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
#[allow(clippy::too_many_lines)]
fn a_followed_channel_counts_no_members_and_is_left_as_one() {
    let temp = common::temp_tree("followed_channel_members");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_CHANNELS", "2");
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(common::stubs_dir().to_string_lossy().into_owned().into());
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    let stack = engine.invoke_method("stackObject".into(), &[]);
    engine.set_property("pageStack".into(), stack);
    let tree = common::qml_tree_without_enter_key();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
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
    plan.after(0, move || {
        call(
            "load",
            &[&url, r#"{"accountId":1,"chatId":2,"chatName":"News"}"#],
        );
    });
    let at = seen.clone();
    plan.until(1, 30, move |last| {
        if call("get", &["conversationHeader", "subtitle"]).is_empty() && !last {
            return false;
        }
        let subtitle = call("get", &["conversationHeader", "subtitle"]);
        common::record(&at, "subtitle", subtitle.into());
        let url = common::page_url("GroupPage.qml");
        call("load", &[&url, r#"{"accountId":1,"chatId":2}"#]);
        true
    });
    let at = seen.clone();
    plan.until(1, 30, move |last| {
        if call("get", &["chat", "loaded"]) != "true" && !last {
            return false;
        }
        for item in [
            "editGroup",
            "deleteChat",
            "membersRow",
            "membersHeader",
            "leaveButton",
        ] {
            common::record(&at, item, call("get", &[item, "visible"]).into());
        }
        common::record(&at, "leave", call("get", &["leaveButton", "text"]).into());
        let told = call("leave", &[]);
        for (label, properties) in [
            ("channel", told.as_str()),
            ("group", r#"{"groupName":"News"}"#),
        ] {
            call(
                "load",
                &[&common::page_url("LeaveGroupDialog.qml"), properties],
            );
            common::record(&at, label, call("get", &["leaveText", "text"]).into());
        }
        // SAFETY: as `call`.
        unsafe { (*engine_ptr).quit() };
        true
    });
    plan.run();
    engine.exec();
    let steps = seen.borrow().clone();
    let value = |label: &str| common::value_of(&steps, label).to_string();
    assert_eq!(value("subtitle"), "Channel", "under its name. {steps:?}");
    for item in ["editGroup", "deleteChat", "membersRow", "membersHeader"] {
        assert_eq!(value(item), "false", "{item} on its page. {steps:?}");
    }
    assert_eq!(
        [value("leaveButton"), value("leave")],
        ["true", "Leave channel"],
        "{steps:?}"
    );
    assert_eq!(
        value("channel"),
        "Leave chat 2? You need its invite to join again."
    );
    assert_eq!(
        value("group"),
        "Leave News? Only a member can add you back."
    );
}
