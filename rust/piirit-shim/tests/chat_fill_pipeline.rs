//! Row fetches for a fast-moving reader overlap.
//!
//! One fetch at a time was too few: a fling outruns the round trip, and passed rows' fetch blocked
//! rows ahead (blank screen on fast scroll). Pinned: second ask goes out while first is in air; both land.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Several pages, so two asks can be a page apart.
const MESSAGES: u32 = 130;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: chat; account_id: 1; chat_id: 1 }
        Repeater {
            id: rows
            model: chat.rows
            Item { property bool filled: model.loaded }
        }
        function count() { return '' + chat.count }
        function filledAt(index) {
            if (index < 0 || index >= rows.count) { return 'no-row' }
            return '' + rows.itemAt(index).filled
        }
        function ask(first, last) { chat.hydrate(first, last); return 'ok' }
        function busy() { return chat.hydrating ? 'yes' : 'no' }
    }
";

#[test]
fn a_second_ask_goes_out_while_the_first_is_still_in_the_air() {
    let temp = std::env::temp_dir().join(format!("piirit-fill-pipeline-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // Dropped once chat is open: holds both asks' answers till test lets go.
    let hold = temp.join("hold");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("PIIRIT_FAKE_LONG_CHAT", MESSAGES.to_string());
    std::env::set_var("PIIRIT_FAKE_HOLD", &hold);
    // Else looking for unread ones fetches too.
    std::env::set_var("PIIRIT_FAKE_READ_UP_TO", MESSAGES.to_string());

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
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let core_handle = core_box.handle();
    let mut plan = common::Plan::default();

    plan.until(1, 30, move |_| common::ready(&core_handle.get()));
    plan.after(0, move || {
        engine_handle.load_data(QByteArray::from(PROBE_QML));
    });
    // Open: every row there, newest page filled.
    let dropped = hold.clone();
    plan.until(1, 30, move |last| {
        let open = call!("count") == MESSAGES.to_string()
            && call!("filledAt", i32::try_from(MESSAGES - 1).unwrap_or(0)) == "true";
        if !open && !last {
            return false;
        }
        steps_handle.push(("opened", call!("count")));
        std::fs::write(&dropped, r#""get_messages""#).expect("write the hold file");
        // Chat top, then a page further down; neither answered yet.
        steps_handle.push(("ask-top", call!("ask", 0, 10)));
        steps_handle.push(("ask-far", call!("ask", 70, 80)));
        true
    });
    // Second ask reaches core while first is held: two in the air at once.
    let asked = journal.clone();
    plan.until(1, 30, move |last| {
        let fetches = fetches(&asked);
        if fetches < 3 && !last {
            return false;
        }
        steps_handle.push(("in-air", fetches.to_string()));
        steps_handle.push(("busy", call!("busy")));
        std::fs::remove_file(&hold).ok();
        true
    });
    // Both answers in.
    plan.until(1, 30, move |last| {
        if call!("busy") == "yes" && !last {
            return false;
        }
        steps_handle.push(("top-filled", call!("filledAt", 0)));
        steps_handle.push(("far-filled", call!("filledAt", 70)));
        steps_handle.push(("idle", call!("busy")));
        steps_handle.push(("still-whole", call!("count")));
        engine_handle.quit();
        true
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

    assert_outcome(&steps, &journal);
}

/// `get_messages` calls reaching fake so far.
fn fetches(journal: &std::path::Path) -> usize {
    common::methods(journal)
        .iter()
        .filter(|name| *name == "get_messages")
        .count()
}

/// What run shows, out of test body.
fn assert_outcome(steps: &[(&str, String)], journal: &std::path::Path) {
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(
        value("opened"),
        MESSAGES.to_string(),
        "the chat did not open with a row per message. {context}"
    );

    // Fetch that opened chat, then both asks.
    assert_eq!(
        value("in-air"),
        "3",
        "only the chat's opening page and one ask reached the core while \
         the first ask's answer was held: the second waited for the first to \
         land, and the rows in front of the reader stayed blank for a round \
         trip they did not need to wait for. {context}"
    );
    assert_eq!(
        fetches(journal),
        3,
        "fetches reaching the core should be the chat's opening page and \
         then the two asks; more means one was asked twice. {context}"
    );
    assert_eq!(
        value("busy"),
        "yes",
        "rows were on their way and the model did not say so. {context}"
    );

    // Both land, each where asked.
    assert_eq!(
        value("top-filled"),
        "true",
        "the top of the chat was not filled in. {context}"
    );
    assert_eq!(
        value("far-filled"),
        "true",
        "the rows a page further down were not filled in: the second ask \
         was dropped. {context}"
    );
    assert_eq!(
        value("idle"),
        "no",
        "every fetch had landed and the model still said rows were on \
         their way. {context}"
    );
    assert_eq!(
        value("still-whole"),
        MESSAGES.to_string(),
        "filling rows in changed how many there are. {context}"
    );
}
