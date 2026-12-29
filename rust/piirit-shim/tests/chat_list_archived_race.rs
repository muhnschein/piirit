//! Archived list must not lose its chats to an older answer.
//!
//! `account_id` and `archived` set in different event-loop turns each start a fetch (same turn:
//! one); slower answer must not win. Fake holds first fetch's listing to make order certain.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

// Account first; archived wanted later, once ordinary list was asked for.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatList { id: chats }
        function open() { chats.account_id = 1 }
        function archive() { chats.archived = true }
        // One archived chat; older answer knows none archived, shows none.
        function count() { return chats.count }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn the_archived_list_is_not_overwritten_by_a_slow_ordinary_one() {
    let temp = std::env::temp_dir().join(format!("piirit-archived-race-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // First ordinary listing answered only once archived fetch landed.
    let hold = temp.join("hold");
    std::fs::write(&hold, r#""get_chatlist_entries","params":[1,null"#)
        .expect("write the hold file");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("PIIRIT_FAKE_JOURNAL", temp.join("journal.ndjson"));
    std::env::set_var("PIIRIT_FAKE_HOLD", &hold);

    piirit_shim::register_qml_types();

    let core_box = common::Shared::new(QObjectBox::new(DeltaChatCore::default()));
    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_handle = engine.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();

    macro_rules! call {
        ($name:expr) => {{
            let result = engine_handle.invoke_method($name.into(), &[]);
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let core_handle = core_box.handle();
    let journal = temp.join("journal.ndjson");
    let mut plan = common::Plan::default();

    plan.until(1, 30, move |_| common::ready(&core_handle.get()));
    plan.after(0, move || {
        engine_handle.load_data(QByteArray::from(PROBE_QML));
        engine_handle.invoke_method("open".into(), &[]);
    });

    // First listing caught: hold nothing more (caught one waits for file to go), then archive.
    let asked = journal.clone();
    let caught = hold.clone();
    plan.until(1, 30, move |last| {
        let listed = common::methods(&asked)
            .iter()
            .any(|name| name == "get_chatlist_entries");
        if !listed && !last {
            return false;
        }
        std::fs::write(&caught, "nothing").expect("rewrite the hold file");
        engine_handle.invoke_method("archive".into(), &[]);
        true
    });

    // Archived fetch back; first one held.
    plan.until(1, 30, move |last| {
        if call!("count") != "1" && !last {
            return false;
        }
        steps_handle.push(("early", call!("count")));
        std::fs::remove_file(&hold).ok();
        true
    });

    // First answer let go, its rows asked for (list's last request): lands next.
    plan.until(1, 30, move |_| {
        common::methods(&journal)
            .iter()
            .filter(|name| *name == "get_chatlist_items_by_entries")
            .count()
            >= 2
    });
    // A late count of none is the bug: watch a while for it.
    plan.until(1, 3, move |last| {
        let count = call!("count");
        if count == "1" && !last {
            return false;
        }
        steps_handle.push(("late", count));
        engine_handle.quit();
        true
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let asked = |method: &str| -> Vec<String> {
        common::calls(&temp.join("journal.ndjson"))
            .into_iter()
            .filter(|(name, _)| name == method)
            .map(|(_, params)| params.to_string())
            .collect()
    };
    let listings = asked("get_chatlist_entries");
    let rows = asked("get_chatlist_items_by_entries");
    let context = format!("steps: {steps:?}, listings: {listings:?}, rows: {rows:?}");

    // No overlap, no race: test would pass on broken code.
    assert_eq!(
        listings.len(),
        3,
        "the model did not ask for the ordinary listing, then both, so nothing here is \
         being tested. {context}"
    );
    assert!(
        listings.iter().any(|params| params.contains("[1,null")),
        "no request for the ordinary listing was made. {context}"
    );
    assert!(
        listings.iter().any(|params| params.contains("[1,1,")),
        "no request for the archived listing was made. {context}"
    );

    assert_eq!(
        rows,
        ["[1,[3,1,2]]", "[1,[1,2]]"],
        "the first fetch was not answered after the archived one, so \
         this test is no longer arranged the way the bug needs. {context}"
    );
    assert_eq!(
        value("early"),
        "1",
        "the archived fetch did not arrive first, so this test is no longer \
         arranged the way the bug needs. {context}"
    );
    assert_eq!(
        value("late"),
        "1",
        "a late answer to the first fetch replaced the archived one, so the \
         archived list lost its chat. {context}"
    );
}
