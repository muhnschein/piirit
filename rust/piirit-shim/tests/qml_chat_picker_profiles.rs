//! Chat picker profile choice: only for callers whose chat can be any profile's. Asked for, >1
//! profile: choice over list names list's profile as profiles page does; turning it turns list to
//! that profile's chats, and `accountId` (read back by caller) says picked chat's profile. Till
//! they are in, no chat to tap: old one would pair with new profile. Not asked: no choice;
//! forward/share send from starting profile.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Probe with components dir; see `qml_chat_list.rs`.
fn probe_qml() -> String {
    let components =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components");
    PROBE_QML.replace("__COMPONENTS__", &components.display().to_string())
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import 'file://__COMPONENTS__'
    Item {
        id: probe

        property QtObject pageStack: QtObject {
            function pop() {}
        }

        Loader { id: loader }
        function load(url, properties) {
            loader.setSource('', {})
            loader.setSource(url, JSON.parse(properties))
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
            if (node.menu) {
                var inMenu = findIn(node.menu, name)
                if (inMenu) { return inMenu }
            }
            return null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        function page(property) { return '' + loader.item[property] }
        function click(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        function rowOf(node) {
            if (node.objectName === 'pickerRow') { return node }
            // List lays out in polish pass, never run windowless.
            if (node.forceLayout) { node.forceLayout() }
            for (var i = 0; i < node.children.length; i++) {
                var row = rowOf(node.children[i])
                if (row) { return row }
            }
            return null
        }
        // A chat reader can tap?
        function tappable() {
            var row = rowOf(loader.item)
            return row && row.visible && row.enabled ? 'chat' : 'none'
        }
        // As after a core restart: same status, said again.
        function coreBack() { core.status_changed(); return core.status }
        function readProfiles() { core.refresh_accounts(); return 'ok' }
    }
";

/// How a request for this profile's chat list reads on the wire.
fn chats_of(account: u32) -> String {
    format!(r#""method":"get_chatlist_entries","params":[{account},"#)
}

#[test]
#[allow(clippy::too_many_lines)]
fn the_picker_offers_the_other_profiles_only_when_asked() {
    let temp =
        std::env::temp_dir().join(format!("piirit-qml-picker-profiles-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    let hold = temp.join("hold");
    let fail = temp.join("fail-once");
    // SAFETY: single-threaded; set pre-Qt and before server inherits. Two profiles: choice exists.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1,2");
        std::env::set_var("PIIRIT_FAKE_HOLD", &hold);
        std::env::set_var("PIIRIT_FAKE_FAIL_ONCE", &fail);
        std::env::set_var("PIIRIT_FAKE_LOST_ROW", "2");
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(probe_qml().as_str()));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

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
    macro_rules! get {
        ($name:expr, $property:expr) => {
            call!("get", QString::from($name), QString::from($property))
        };
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }
    macro_rules! load {
        ($properties:expr) => {
            call!(
                "load",
                QString::from(common::page_url("ChatPickerPage.qml")),
                QString::from($properties)
            )
        };
    }

    // SAFETY for every block: fire only while `exec()` runs on this thread; all they

    let mut plan = common::Plan::default();

    // point at outlives it.
    plan.after(1, move || unsafe {
        record!("read-profiles", call!("readProfiles"));
    });

    plan.after(1, move || unsafe {
        // Asked for: choice, on profile picker opened on.
        record!(
            "load-choice",
            load!(r#"{"accountId": 1, "profileChoice": true}"#)
        );
        record!("profiles", call!("page", QString::from("profileCount")));
        record!("choice-shown", get!("pickerProfileCombo", "visible"));
        record!("choice-says", get!("pickerProfileCombo", "value"));
        record!("list-on", get!("pickerChats", "account_id"));

        // Turned to other profile: list follows.
        record!("turn", call!("click", QString::from("pickerProfile2")));
        record!("page-on", call!("page", QString::from("accountId")));
        record!("list-turned", get!("pickerChats", "account_id"));
        record!("turned-says", get!("pickerProfileCombo", "value"));
    });

    plan.after(2, move || unsafe {
        record!("turned-loaded", call!("page", QString::from("chatsLoaded")));
        record!("turned-count", get!("pickerChats", "count"));

        // Not asked for: no choice.
        record!("load-plain", load!(r#"{"accountId": 1}"#));
        record!("plain-hidden", get!("pickerProfileCombo", "visible"));

        // Opened on since-deleted profile (a quick action's): falls back to profile settings were
        // opened from.
        record!(
            "load-gone",
            load!(r#"{"accountId": 9, "profileChoice": true, "fallbackAccountId": 2}"#)
        );
    });

    plan.after(1, move || unsafe {
        record!("gone-on", call!("page", QString::from("accountId")));
        record!("gone-list", get!("pickerChats", "account_id"));
        record!("gone-loaded", call!("page", QString::from("chatsLoaded")));
        record!("gone-error", call!("page", QString::from("errorMessage")));
        // Nothing to fall back on: first profile.
        record!(
            "load-gone-first",
            load!(r#"{"accountId": 9, "profileChoice": true}"#)
        );
    });

    plan.after(1, move || unsafe {
        record!("gone-first-on", call!("page", QString::from("accountId")));
    });

    // Turned while the other profile's chats take their time.
    let holding = hold.clone();
    plan.after(1, move || unsafe {
        record!("tap-before", call!("tappable"));
        std::fs::write(&holding, chats_of(2)).expect("hold profile 2");
        call!("click", QString::from("pickerProfile2"));
        record!("tap-turned", call!("tappable"));
    });
    let holding = hold.clone();
    plan.after_busy(1, move || unsafe {
        record!("tap-waiting", call!("tappable"));
        record!(
            "waiting-loaded",
            call!("page", QString::from("chatsLoaded"))
        );
        std::fs::remove_file(&holding).expect("release profile 2");
    });
    plan.after(1, move || unsafe {
        record!("tap-landed", call!("tappable"));
        // Profile 2's chat 2 won't load: profile 1's must not stand in.
        record!("landed-count", get!("pickerChats", "count"));
        std::fs::write(&fail, chats_of(1)).expect("fail profile 1");
        call!("click", QString::from("pickerProfile1"));
    });
    plan.after(1, move || unsafe {
        record!("tap-failed", call!("tappable"));
        record!("failed-says", call!("page", QString::from("errorMessage")));
        record!("core-back", call!("coreBack"));
    });
    let holding = hold.clone();
    plan.after(1, move || unsafe {
        record!("tap-back", call!("tappable"));
        // Next: profile 1's answer on its way as reader turns to 2.
        std::fs::write(&holding, chats_of(1)).expect("hold profile 1");
        load!(r#"{"accountId": 1, "profileChoice": true}"#);
    });
    let holding = hold.clone();
    plan.after_busy(1, move || unsafe {
        std::fs::remove_file(&holding).expect("release profile 1");
        // Answer waits in Qt's queue: this step holds the loop.
        let patience = std::time::Instant::now();
        while !piirit_shim::core_settled() && patience.elapsed().as_secs() < 20 {
            #[allow(clippy::disallowed_methods)] // Poll's gap.
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::fs::write(&holding, chats_of(2)).expect("hold profile 2");
        call!("click", QString::from("pickerProfile2"));
    });
    plan.after_busy(1, move || unsafe {
        record!("late-loaded", call!("page", QString::from("chatsLoaded")));
        std::fs::remove_file(&hold).expect("release profile 2");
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

    assert_eq!(
        value("load-choice"),
        "ok",
        "the picker did not load. {context}"
    );
    assert_eq!(
        value("profiles"),
        "2",
        "the picker does not count the profiles there are. {context}"
    );
    assert_eq!(
        value("choice-shown"),
        "true",
        "the picker asked for a choice of profile does not offer one. \
         {context}"
    );
    assert_eq!(
        value("choice-says"),
        "account1@example.org",
        "the choice does not name the profile the list is on. {context}"
    );
    assert_eq!(value("list-on"), "1", "{context}");
    assert_eq!(
        value("page-on"),
        "2",
        "turning the choice does not say which profile it was turned to. \
         {context}"
    );
    assert_eq!(
        value("list-turned"),
        "2",
        "the list does not follow the profile chosen. {context}"
    );
    assert_eq!(
        value("turned-says"),
        "account2@example.org",
        "the choice does not name the profile it was turned to. {context}"
    );
    assert_eq!(
        value("turned-loaded"),
        "true",
        "the other profile's chats never arrive. {context}"
    );
    assert_ne!(
        value("turned-count"),
        "0",
        "the other profile's list is empty. {context}"
    );
    assert_eq!(
        value("plain-hidden"),
        "false",
        "a picker not asked for a choice of profile offers one. {context}"
    );
    assert_eq!(value("load-gone"), "ok", "{context}");
    assert_eq!(
        (
            value("gone-on").as_str(),
            value("gone-list").as_str(),
            value("gone-loaded").as_str(),
            value("gone-error").as_str()
        ),
        ("2", "2", "true", ""),
        "a picker opened on a deleted profile stayed on it: an error over \
         an empty list, and no way to turn it with one profile left. \
         {context}"
    );
    assert_eq!(value("gone-first-on"), "1", "{context}");
    assert_eq!(value("tap-before"), "chat", "{context}");
    assert_eq!(
        (
            value("tap-turned").as_str(),
            value("tap-waiting").as_str(),
            value("waiting-loaded").as_str()
        ),
        ("none", "none", "false"),
        "a chat of the profile turned away from can be tapped, and would \
         be saved under the new one. {context}"
    );
    assert_eq!(
        (value("tap-landed").as_str(), value("landed-count").as_str()),
        ("chat", "1"),
        "the list is not the new profile's own. {context}"
    );
    assert_ne!(value("failed-says"), "", "nothing failed. {context}");
    assert_eq!(
        value("tap-failed"),
        "none",
        "the other profile's list failed and the old one stayed. {context}"
    );
    assert_eq!(
        (value("core-back").as_str(), value("tap-back").as_str()),
        ("ready", "chat"),
        "the list stays empty after the core came back. {context}"
    );
    assert_eq!(
        value("late-loaded"),
        "false",
        "the old profile's late answer passed for the new one's. {context}"
    );
}
