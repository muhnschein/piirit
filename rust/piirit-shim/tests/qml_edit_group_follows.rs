//! Edit group page sends what the reader changed there, nothing else: a field left alone follows
//! another member's change, and a page covered (gallery, call) sends nothing until it is left.

// Qt harness: see qml_group_page.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Piirit 1.0
    Item {
        // Silica takes a page off the stack before telling it so; a covered one stays on.
        property QtObject pageStack: QtObject {
            property var open: []
            function find(matches) {
                for (var i = open.length - 1; i >= 0; i--) {
                    if (matches(open[i])) { return open[i] }
                }
                return null
            }
        }
        ChatInfo { id: chat; account_id: 1; chat_id: 2 }
        // Another member's hand.
        ChatInfo { id: other; account_id: 1; chat_id: 2 }
        Connections {
            target: core
            onCore_event: {
                chat.handle_event(context_id, kind, payload_json)
                other.handle_event(context_id, kind, payload_json)
            }
            onStatus_changed: { chat.reload(); other.reload() }
        }
        Loader { id: loader }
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
        function loaded() { return '' + (chat.loaded && other.loaded && chat.name.length > 0) }
        function open(url) {
            loader.setSource('', {})
            loader.setSource(url, { chat: chat })
            pageStack.open = [loader.item]
            loader.item.status = PageStatus.Active
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function type(field, words) { findIn(loader.item, field).text = words; return 'ok' }
        function elsewhere(name, description) {
            other.rename(name)
            other.set_description(description)
            return 'ok'
        }
        function fields() {
            return findIn(loader.item, 'groupNameField').text + '/'
                   + findIn(loader.item, 'descriptionField').text
        }
        function known() { return chat.name + '/' + chat.description }
        function cover() {
            pageStack.open = [loader.item, chat]
            loader.item.status = PageStatus.Deactivating
            loader.item.status = PageStatus.Inactive
            return 'ok'
        }
        function uncover() {
            pageStack.open = [loader.item]
            loader.item.status = PageStatus.Active
            return 'ok'
        }
        function leave() {
            pageStack.open = []
            loader.item.status = PageStatus.Deactivating
            return 'ok'
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn only_the_readers_own_edits_are_sent_and_only_on_leaving() {
    let temp = common::temp_tree("edit-group-follows");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_DESCRIPTION", "Walks\u{a0}!");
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
        .start(env!("CARGO_BIN_EXE_fake-core-server").into());

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let call = move |name: &str, args: &[&str]| -> String {
        let args: Vec<QVariant> = args.iter().map(|arg| QString::from(*arg).into()).collect();
        // SAFETY: called only while `engine.exec()` runs below; engine outlives it.
        let result = unsafe { (*engine_ptr).invoke_method(name.into(), &args) };
        QString::from_qvariant(result)
            .unwrap_or_default()
            .to_string()
    };
    let page = common::page_url("EditGroupPage.qml");
    let seen = common::Steps::default();
    let mut plan = common::Plan::default();

    // Nothing touched, left. Field turns the no-break space plain: no edit.
    plan.until(1, 30, move |_| call("loaded", &[]) == "true");
    let url = page.clone();
    plan.after(0, move || {
        call("open", &[&url]);
        call("leave", &[]);
    });

    // Nothing touched, both changed elsewhere, left.
    let url = page.clone();
    plan.after(0, move || {
        call("open", &[&url]);
        call("elsewhere", &["Renamed elsewhere", "Told elsewhere"]);
    });
    let at = seen.clone();
    plan.until(1, 30, move |last| {
        if call("known", &[]) != "Renamed elsewhere/Told elsewhere" && !last {
            return false;
        }
        common::record(&at, "followed", call("fields", &[]).into());
        call("leave", &[]);
        true
    });

    // Description edited, name changed elsewhere meanwhile.
    plan.after(1, move || {
        call("open", &[&page]);
        call("type", &["descriptionField", "Mine"]);
        call("elsewhere", &["Renamed again", "Told elsewhere"]);
    });
    let at = seen.clone();
    plan.until(1, 30, move |last| {
        if !call("known", &[]).starts_with("Renamed again/") && !last {
            return false;
        }
        common::record(&at, "own-kept", call("fields", &[]).into());
        call("cover", &[]);
        true
    });
    let (at, calls) = (seen.clone(), journal.clone());
    plan.after(1, move || {
        common::record(&at, "covered", format!("{:?}", sent(&calls)).into());
        call("uncover", &[]);
        call("leave", &[]);
    });
    plan.after(1, move || {
        // SAFETY: as `call`.
        unsafe { (*engine_ptr).quit() };
    });
    plan.run();
    engine.exec();

    let steps = seen.borrow().clone();
    let elsewhere = [
        "Renamed elsewhere".to_string(),
        "Told elsewhere".to_string(),
        "Renamed again".to_string(),
    ];
    assert_eq!(
        common::value_of(&steps, "followed"),
        "Renamed elsewhere/Told elsewhere",
        "fields left alone do not follow the others' change. {steps:?}"
    );
    assert_eq!(
        common::value_of(&steps, "own-kept"),
        "Renamed again/Mine",
        "the reader's own words went, or the other field stayed behind. {steps:?}"
    );
    let mut covered = elsewhere.to_vec();
    covered.sort();
    assert_eq!(
        common::value_of(&steps, "covered"),
        format!("{covered:?}"),
        "covering the page sent an unfinished edit, or an untouched field was sent. {steps:?}"
    );
    let mut all = elsewhere.to_vec();
    all.push("Mine".into());
    all.sort();
    assert_eq!(
        sent(&journal),
        all,
        "leaving sent something other than the one field edited"
    );
}

/// Names and descriptions sent to core, sorted: the two calls of a pair race.
fn sent(journal: &std::path::Path) -> Vec<String> {
    let mut words: Vec<String> = common::calls(journal)
        .into_iter()
        .filter(|(name, _)| name == "set_chat_name" || name == "set_chat_description")
        .map(|(_, params)| params[2].as_str().unwrap_or_default().to_string())
        .collect();
    words.sort();
    words
}
