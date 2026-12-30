//! Archived turned on: screen's rows come first, as on first load. Core builds items one by
//! one; a long archive at once leaves the tap unanswered until the last is built.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::Value;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatList { id: chats; account_id: 1 }
        Repeater {
            id: rows
            model: chats.rows
            Item { property int cid: model.chat_id }
        }
        function archive() { chats.archived = true }
        function count() { return '' + rows.count }
        function first() { return rows.count > 0 ? '' + rows.itemAt(0).cid : '' }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_long_archive_shows_its_first_screenful_before_the_rest() {
    let temp = std::env::temp_dir().join(format!("piirit-archived-first-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // Rest of the archive (from 21st chat, id 320) held till first screenful is checked.
    let hold = temp.join("hold");
    std::fs::write(
        &hold,
        r#""get_chatlist_items_by_entries","params":[1,[320,"#,
    )
    .expect("write the hold file");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    // 31 archived chats: 3, 301..=330. Ordinary: 1, 2.
    std::env::set_var("PIIRIT_FAKE_MANY_ARCHIVED", "30");
    std::env::set_var("PIIRIT_FAKE_HOLD", &hold);

    piirit_shim::register_qml_types();

    let core_box = common::Shared::new(QObjectBox::new(DeltaChatCore::default()));
    let engine = common::engine();
    engine.set_object_property("core".into(), core_box.pinned());

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_handle = engine.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();

    macro_rules! call {
        ($name:expr) => {
            QString::from_qvariant(engine_handle.invoke_method($name.into(), &[]))
                .map(|text| text.to_string())
                .unwrap_or_default()
        };
    }

    let core_handle = core_box.handle();
    let mut plan = common::Plan::default();

    plan.until(1, 30, move |_| common::ready(&core_handle.get()));
    plan.after(0, move || {
        engine_handle.load_data(QByteArray::from(PROBE_QML));
    });
    plan.until(1, 30, move |last| {
        if call!("count") != "2" && !last {
            return false;
        }
        steps_handle.push(("ordinary-count", call!("count")));
        engine_handle.invoke_method("archive".into(), &[]);
        true
    });
    plan.until(1, 30, move |last| {
        if call!("count") != "20" && !last {
            return false;
        }
        steps_handle.push(("early-count", call!("count")));
        steps_handle.push(("early-first", call!("first")));
        std::fs::remove_file(&hold).ok();
        true
    });
    plan.until(1, 30, move |last| {
        if call!("count") != "31" && !last {
            return false;
        }
        steps_handle.push(("count", call!("count")));
        steps_handle.push(("first", call!("first")));
        engine_handle.quit();
        true
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

    let calls = common::calls(&journal);
    let fetches: Vec<usize> = calls
        .iter()
        .filter(|(name, _)| name == "get_chatlist_items_by_entries")
        .map(|(_, params)| {
            params
                .pointer("/1")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .collect();
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        value("ordinary-count"),
        "2",
        "the ordinary list did not load first, so nothing here is under test. {steps:?}"
    );
    let context = format!("steps: {steps:?}, fetches: {fetches:?}");

    assert_eq!(
        fetches,
        vec![2, 20, 11],
        "turning the archive on did not ask for one screenful of it and then the rest, \
         leaving the ordinary chats it holds alone. {context}"
    );
    assert_eq!(
        (value("early-count").as_str(), value("early-first").as_str()),
        ("20", "3"),
        "the first screenful was not shown, in order, before the rest was read. {context}"
    );
    assert_eq!(
        (value("count").as_str(), value("first").as_str()),
        ("31", "3"),
        "the rest of the archive did not follow the first screenful. {context}"
    );
}
