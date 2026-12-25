//! Adding to an existing group.
//!
//! Picker is a dialog, so its header says how to add. Greys members already in,
//! narrows list to search, adds ticked people on accept only, to the group it was handed. Says
//! nobody to add only once core has said so.

// Qt harness: unsafe set_var pre-Qt; borrow_as_ptr.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::Value;

mod common;

// Group is the opening page's; here, the probe's.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatInfo {
            id: group
            account_id: 1
            chat_id: 2
        }
        Connections {
            target: core
            onStatus_changed: {
                if (core.status === 'ready') { group.reload() }
            }
        }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, { accountId: 1, chat: group })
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
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            return null
        }
        function click(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        function setText(name, value) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.text = value
            return 'ok'
        }
        // Dialog's header, and what a swipe forward or back does.
        function header() {
            var header = findIn(loader.item, 'addHeader')
            return header.title + '|' + header.acceptText
        }
        function canAdd() { return '' + loader.item.canAccept }
        function accept() { loader.item.accept(); return 'ok' }
        function cancel() { loader.item.reject(); return 'ok' }
        function groupLoaded() { return '' + group.loaded }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
    }
";

/// Fake core, engine with probe loaded; core started.
struct Harness {
    journal: std::path::PathBuf,
    core: QObjectBox<DeltaChatCore>,
    engine: QmlEngine,
}

/// `hold`: `PIIRIT_FAKE_HOLD` file, answers held while it is there.
fn start(name: &str, hold: Option<&std::path::Path>) -> Harness {
    let temp = std::env::temp_dir().join(format!("piirit-{name}-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        if let Some(hold) = hold {
            std::env::set_var("PIIRIT_FAKE_HOLD", hold);
        }
    }

    piirit_shim::register_qml_types();

    let core = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core.pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    Harness {
        journal,
        core,
        engine,
    }
}

macro_rules! call {
    ($engine:expr, $name:expr $(, $arg:expr)*) => {{
        let result = (*$engine).invoke_method(
            $name.into(),
            &[$(QVariant::from($arg)),*],
        );
        QString::from_qvariant(result)
            .map(|value| value.to_string())
            .unwrap_or_default()
    }};
}

#[test]
fn the_picker_adds_who_was_ticked_and_greys_who_is_in() {
    let mut harness = start("add-members", None);
    let engine_ptr = std::ptr::addr_of_mut!(harness.engine);
    let core_ptr = std::ptr::addr_of!(harness.core);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! get {
        ($name:expr, $property:expr) => {
            call!(
                engine_ptr,
                "get",
                QString::from($name),
                QString::from($property)
            )
        };
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    // Opened from a group page that shows its members: group loaded first.
    plan.until(1, 30, move |_| unsafe { common::ready(&*core_ptr) });
    plan.until(1, 30, move |_| unsafe {
        call!(engine_ptr, "groupLoaded") == "true"
    });
    plan.after(0, move || unsafe {
        record!(
            "load",
            call!(
                engine_ptr,
                "load",
                QString::from(common::page_url("AddMembersPage.qml"))
            )
        );
        // Nothing read yet. Empty model: "no answer" early, "no contacts" later.
        record!("placeholder-fresh", get!("contactsPlaceholder", "enabled"));
    });

    plan.until(1, 30, move |last| unsafe {
        if get!("memberRow11", "enabled").starts_with("missing:") && !last {
            return false;
        }
        // Ada already in; Grace not.
        record!("in-greyed", get!("memberRow10", "enabled"));
        record!("out-offered", get!("memberRow11", "enabled"));
        call!(engine_ptr, "accept");
        record!("nothing-picked", call!(engine_ptr, "canAdd"));
        // Tapping someone in does nothing.
        record!(
            "tap-in",
            call!(engine_ptr, "click", QString::from("memberRow10"))
        );
        record!("still-nothing", call!(engine_ptr, "canAdd"));
        // Search narrows to Grace, found by address.
        record!(
            "search",
            call!(
                engine_ptr,
                "setText",
                QString::from("searchField"),
                QString::from("grace")
            )
        );
        true
    });

    plan.until(1, 30, move |last| unsafe {
        if !get!("memberRow10", "enabled").starts_with("missing:") && !last {
            return false;
        }
        record!("ada-hidden", get!("memberRow10", "enabled"));
        record!("grace-found", get!("memberRow11", "enabled"));
        record!(
            "tap-out",
            call!(engine_ptr, "click", QString::from("memberRow11"))
        );
        record!("picked", call!(engine_ptr, "canAdd"));
        record!("header", call!(engine_ptr, "header"));
        // Twice: adding on cancel instead of accept shows as two calls.
        call!(engine_ptr, "cancel");
        call!(engine_ptr, "cancel");
        record!("add", call!(engine_ptr, "accept"));
        // Search no contact answers: list really empty.
        record!(
            "search-nobody",
            call!(
                engine_ptr,
                "setText",
                QString::from("searchField"),
                QString::from("zzqq-nobody-is-called-this")
            )
        );
        true
    });

    // Core answered, nobody to show: placeholder is the only thing on list.
    plan.until(1, 30, move |last| unsafe {
        if get!("contactsPlaceholder", "enabled") != "true" && !last {
            return false;
        }
        record!("placeholder-empty", get!("contactsPlaceholder", "enabled"));
        (*engine_ptr).quit();
        true
    });

    plan.run();
    harness.engine.exec();

    assert_outcome(&steps, &common::calls(&harness.journal));
}

#[test]
fn members_heard_after_the_picker_opened_grey_out() {
    let temp = common::temp_tree("add-members-hold");
    let hold = temp.join("hold");
    std::fs::write(&hold, r#""get_full_chat_by_id""#).expect("write the hold file");
    let mut harness = start("add-members-late", Some(&hold));
    let engine_ptr = std::ptr::addr_of_mut!(harness.engine);
    let core_ptr = std::ptr::addr_of!(harness.core);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    let mut plan = common::Plan::default();

    plan.until(1, 30, move |_| unsafe { common::ready(&*core_ptr) });
    // Group's read held: core not settled.
    plan.after_busy(0, move || unsafe {
        call!(
            engine_ptr,
            "load",
            QString::from(common::page_url("AddMembersPage.qml"))
        );
    });
    // Rows up, group's members not yet: then they land.
    plan.until(1, 30, move |last| unsafe {
        let ada = call!(
            engine_ptr,
            "get",
            QString::from("memberRow10"),
            QString::from("enabled")
        );
        if ada.starts_with("missing:") && !last {
            return false;
        }
        (*steps_ptr).push(("group-unheard", call!(engine_ptr, "groupLoaded")));
        let _ = std::fs::remove_file(&hold);
        true
    });
    plan.until(1, 30, move |last| unsafe {
        if call!(engine_ptr, "groupLoaded") != "true" && !last {
            return false;
        }
        let ada = call!(
            engine_ptr,
            "get",
            QString::from("memberRow10"),
            QString::from("enabled")
        );
        (*steps_ptr).push(("in-greyed", ada));
        (*engine_ptr).quit();
        true
    });

    plan.run();
    harness.engine.exec();

    let context = format!("steps: {steps:?}");
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        value("group-unheard"),
        "false",
        "the group's members came before the rows, so this proves nothing. {context}"
    );
    assert_eq!(
        value("in-greyed"),
        "false",
        "someone already in, heard of after the picker opened, can be picked again. {context}"
    );
}

/// Only the one not in could be picked; accept alone added them, once.
fn assert_outcome(steps: &[(&str, String)], calls: &[(String, Value)]) {
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
    let context = format!("steps: {steps:?}\ncalls: {names:?}");
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };

    for label in [
        "load",
        "tap-in",
        "search",
        "tap-out",
        "add",
        "search-nobody",
    ] {
        assert_eq!(value(label), "ok", "step {label} failed. {context}");
    }
    assert_eq!(
        value("placeholder-fresh"),
        "false",
        "\"No contacts to add\" is up before the core has said whether \
         there are any, so it flashes under the rows on the way in. {context}"
    );
    assert_eq!(
        value("placeholder-empty"),
        "true",
        "a search nobody answers to says nothing at all, which reads as a \
         list that has not loaded. {context}"
    );
    assert!(
        value("ada-hidden").starts_with("missing:"),
        "searching for Grace still lists Ada. {context}"
    );
    assert_eq!(
        value("grace-found"),
        "true",
        "searching for Grace did not find her, or found her greyed. {context}"
    );
    let grace = serde_json::json!([1, 0, "grace"]);
    assert!(
        calls
            .iter()
            .any(|(name, params)| name == "get_contacts" && *params == grace),
        "the typed search never reached the core as a query. {context}"
    );
    assert_eq!(
        value("in-greyed"),
        "false",
        "someone already in the group can be picked again. {context}"
    );
    assert_eq!(
        value("out-offered"),
        "true",
        "someone not in the group cannot be picked. {context}"
    );
    assert_eq!(
        value("nothing-picked"),
        "false",
        "adding is offered with nobody picked. {context}"
    );
    assert_eq!(
        value("still-nothing"),
        "false",
        "tapping someone already in counted as picking them. {context}"
    );
    assert_eq!(
        value("picked"),
        "true",
        "picking someone did not enable adding. {context}"
    );

    let added: Vec<Value> = calls
        .iter()
        .filter(|(name, _)| name == "add_contact_to_chat")
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(
        added,
        vec![serde_json::json!([1, 2, 11])],
        "the picked contact was not the one added, or not the only one. {context}"
    );
    assert_eq!(
        value("header"),
        "Add members|Add to group",
        "the page does not say on it how to add who was ticked. {context}"
    );
}
