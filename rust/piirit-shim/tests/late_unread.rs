//! Message that arrived late stands above ones already read: line and `late_from` name it, and its
//! read receipt waits till it was on screen.

// Qt harness: see unread_mark.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::Value;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: messages; account_id: 1; in_front: true; onArrived: told += count }
        property int told: 0
        Connections {
            target: core
            onCore_event: messages.handle_event(context_id, kind, payload_json)
        }
        function open() { messages.chat_id = 1 }
        function again() { messages.chat_id = 0; messages.chat_id = 1 }
        function atEnd() {
            had = messages.count
            messages.hydrate(messages.count - 10, messages.count - 1)
        }
        function past() { messages.hydrate(messages.count, messages.count) }
        function justBelow() { messages.hydrate(2, 11) }
        function onIt() { messages.hydrate(1, 10) }
        // Scrolled up from the end; page covered.
        function away() { messages.reading_history = true; messages.in_front = false }
        function back() { messages.in_front = true }
        function reachEnd() { messages.mark_seen_all() }
        function down() { messages.reading_history = false }
        function drop() { messages.delete_message(messages.late_from) }
        /// Row more than chat had on opening.
        function arrived() { return messages.count > had }
        property int had: 0
        function report() {
            return 'line=' + messages.unread_from + ' late=' + messages.late_from
                   + ' told=' + told
        }
    }
";

/// Chat of 30 on fake core. Reports after each of `steps`; journal's receipts beside it, as of
/// then.
/// ` badge gone`: chat marked noticed in that step.
/// `arrive N`: message lands with N below it.
fn run(name: &str, env: &[(&str, &str)], steps: &[&'static str]) -> Vec<String> {
    let temp = common::temp_tree(name);
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let arrival = temp.join("arrival");
    // SAFETY: single-threaded; set before Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        // Messages 1 to 30: 2 is fresh, 3 to 30 are read.
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "30");
        std::env::set_var("PIIRIT_FAKE_LATE_ARRIVAL", &arrival);
        for (key, value) in env {
            std::env::set_var(key, value);
        }
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let reports: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    let mut plan = common::Plan::default();
    let before = std::rc::Rc::new(std::cell::Cell::new(0));
    for step in steps.iter().copied() {
        let arrival = arrival.clone();
        // SAFETY for both blocks: fire only inside `exec()` on this thread; engine outlives it.
        plan.after(1, move || unsafe {
            if let Some(below) = step.strip_prefix("arrive ") {
                // Whole at once: core watches for it.
                let part = arrival.with_extension("part");
                std::fs::write(&part, below).expect("write the arrival file");
                std::fs::rename(&part, &arrival).expect("drop the arrival file");
            } else {
                (*engine_ptr).invoke_method(step.into(), &[]);
            }
        });
        if step.starts_with("arrive") {
            // Core looks for the file on its own clock.
            plan.until(1, 30, move |last| unsafe {
                let there = (*engine_ptr).invoke_method("arrived".into(), &[]);
                last || bool::from_qvariant(there).unwrap_or_default()
            });
        }
        let (journal, reports, before) = (journal.clone(), reports.clone(), before.clone());
        plan.after(1, move || unsafe {
            let report = (*engine_ptr).invoke_method("report".into(), &[]);
            let report = QString::from_qvariant(report).unwrap_or_default();
            let marks = noticed(&journal);
            let badge = if marks > before.replace(marks) {
                " badge gone"
            } else {
                ""
            };
            reports
                .borrow_mut()
                .push(format!("{step}: {report}{}{badge}", receipts(&journal)));
        });
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    let reports = reports.borrow().clone();
    reports
}

/// ` read=` ids that got a receipt; empty for none.
fn receipts(journal: &std::path::Path) -> String {
    let ids: std::collections::BTreeSet<u64> = common::calls(journal)
        .into_iter()
        .filter(|(method, _)| method == "markseen_msgs")
        .filter_map(|(_, params)| params.get(1).and_then(Value::as_array).cloned())
        .flatten()
        .filter_map(|id| id.as_u64())
        .collect();
    if ids.is_empty() {
        String::new()
    } else {
        format!(" read={ids:?}")
    }
}

/// Times chat was marked noticed: badge gone, next opening finds nothing new.
fn noticed(journal: &std::path::Path) -> usize {
    common::methods(journal)
        .iter()
        .filter(|method| *method == "marknoticed_chat")
        .count()
}

#[test]
fn a_late_message_gets_the_line_and_waits_for_the_reader() {
    assert_eq!(
        run(
            "late-open",
            &[],
            &[
                "open",
                "atEnd",
                "reachEnd",
                "justBelow",
                "away",
                "onIt",
                "back",
                "down"
            ]
        ),
        [
            "open: line=2 late=2 told=0",
            // Row filled by now, above the screen.
            "atEnd: line=2 late=2 told=0",
            "reachEnd: line=2 late=2 told=0",
            "justBelow: line=2 late=2 told=0",
            "away: line=2 late=2 told=0",
            "onIt: line=2 late=2 told=0",
            "back: line=2 late=0 told=0 read={2}",
            "down: line=2 late=0 told=0 read={2} badge gone",
        ]
    );
}

#[test]
fn a_late_message_on_screen_as_the_chat_opens_is_read() {
    let reports = run("late-in-sight", &[], &["open", "onIt"]);
    assert_eq!(
        reports,
        [
            "open: line=2 late=2 told=0",
            "onIt: line=2 late=0 told=0 read={2} badge gone"
        ]
    );
}

/// 2 late; 101 to 140 unread at the end, as many as opening fills for sure.
#[test]
fn the_badge_waits_beside_other_unread_ones() {
    let long = [("PIIRIT_FAKE_LONG_CHAT", "140")];
    let reports = run("late-some", &long, &["open", "atEnd"]);
    for report in &reports {
        assert!(report.contains("line=2 late=2"), "{reports:?}");
        assert!(!report.contains("badge gone"), "{reports:?}");
    }
}

/// 101 to 150 unread on opening, none late: badge goes. One that comes late then keeps its own.
#[test]
fn a_late_message_in_a_busy_open_chat_keeps_its_badge() {
    let long = [
        ("PIIRIT_FAKE_LONG_CHAT", "150"),
        ("PIIRIT_FAKE_READ_UP_TO", "100"),
    ];
    // View asks for its rows again once one landed above.
    let steps = [
        "open",
        "atEnd",
        "arrive 10",
        "atEnd",
        "away",
        "back",
        "down",
    ];
    let reports = run("late-busy", &long, &steps);
    assert!(reports[0].ends_with(" badge gone"), "{reports:?}");
    assert!(reports[2].contains("late=151"), "{reports:?}");
    for report in &reports[2..] {
        assert!(!report.contains("badge gone"), "{reports:?}");
    }
}

/// 2 late; 101 to 150 unread at the end, more than opening fills.
#[test]
fn many_unread_do_not_stay_on_the_badge_for_a_late_one() {
    let long = [("PIIRIT_FAKE_LONG_CHAT", "150")];
    let reports = run("late-many", &long, &["open"]);
    assert!(
        reports[0].starts_with("open: line=2 late=2 told=0"),
        "{reports:?}"
    );
    assert!(reports[0].ends_with(" badge gone"), "{reports:?}");
}

/// All 30 read, ten newest on screen (rows 20 to 29).
const READ: [(&str, &str); 1] = [("PIIRIT_FAKE_READ_UP_TO", "30")];

#[test]
fn a_message_landing_above_the_screen_is_late() {
    let reports = run("late-above", &READ, &["open", "atEnd", "arrive 10", "onIt"]);
    assert_eq!(
        reports[2..],
        // Not counted below; line had no place yet. Row 20, still out of sight.
        [
            "arrive 10: line=101 late=101 told=0",
            "onIt: line=101 late=101 told=0"
        ]
    );
}

/// Own messages fill the screen (20 too: the arrival moves rows by one); those of others stand
/// between it and the late one.
#[test]
fn own_messages_on_the_screen_do_not_hide_a_late_one() {
    let own = [READ[0], ("PIIRIT_FAKE_OWN_MESSAGES", OWN_FROM_20)];
    let steps = ["open", "atEnd", "arrive 15", "again"];
    let reports = run("late-own", &own, &steps);
    assert_eq!(
        reports[2..],
        [
            "arrive 15: line=101 late=101 told=0",
            // Opening says the same.
            "again: line=101 late=101 told=0"
        ]
    );
}

/// Nothing but own messages below.
#[test]
fn a_message_above_own_ones_only_is_late() {
    let own = [READ[0], ("PIIRIT_FAKE_OWN_MESSAGES", OWN_FROM_20)];
    let steps = ["open", "atEnd", "arrive 11", "again", "atEnd"];
    let reports = run("late-own-only", &own, &steps);
    assert_eq!(
        reports[2..],
        [
            "arrive 11: line=101 late=101 told=0",
            "again: line=101 late=101 told=0",
            "atEnd: line=101 late=101 told=0"
        ]
    );
}

/// 101 to 120 unread, answered below from elsewhere.
#[test]
fn unread_messages_above_an_answer_are_not_late() {
    let own = [
        ("PIIRIT_FAKE_LONG_CHAT", "125"),
        ("PIIRIT_FAKE_READ_UP_TO", "100"),
        ("PIIRIT_FAKE_OWN_MESSAGES", "121,122,123,124,125"),
    ];
    let reports = run("late-answered", &own, &["open"]);
    assert!(
        reports[0].starts_with("open: line=101 late=0 told=0"),
        "{reports:?}"
    );
    assert!(reports[0].ends_with(" badge gone"), "{reports:?}");
}

/// View still past the end, as after deletions.
#[test]
fn a_new_message_at_the_end_is_never_late() {
    let reports = run("late-never", &READ, &["open", "atEnd", "past", "arrive 0"]);
    assert_eq!(reports[3], "arrive 0: line=0 late=0 told=1 read={101}");
}

const OWN_FROM_20: &str = "20,21,22,23,24,25,26,27,28,29,30";

#[test]
fn a_message_landing_on_the_screen_is_not_late() {
    let reports = run("late-within", &READ, &["open", "atEnd", "arrive 9"]);
    assert_eq!(reports[2], "arrive 9: line=0 late=0 told=1 read={101}");
}

#[test]
fn a_late_message_that_is_deleted_is_no_longer_pointed_at() {
    let reports = run("late-deleted", &[], &["open", "drop", "away", "down"]);
    assert_eq!(
        reports[1..],
        [
            "drop: line=2 late=0 told=0",
            "away: line=2 late=0 told=0",
            // Badge waits for nothing any more.
            "down: line=2 late=0 told=0 badge gone"
        ]
    );
}

#[test]
fn nothing_is_marked_read_before_the_unread_ones_are_known() {
    let temp = common::temp_tree("late-gate");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let hold = temp.join("hold");
    std::fs::write(&hold, r#""get_fresh_msg_cnt""#).expect("write the hold file");
    // SAFETY: single-threaded; set before Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_HOLD", &hold);
        // 101 to 125 unread; 101 to 105 filled only once the view asks.
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "125");
        std::env::set_var("PIIRIT_FAKE_READ_UP_TO", "100");
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let core_ptr = std::ptr::addr_of!(core_box);
    let early = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut plan = common::Plan::default();
    // SAFETY for every block: fire only inside `exec()` on this thread; pointees outlive it.
    plan.until(1, 30, move |last| unsafe {
        let up = common::ready(&*core_ptr) || last;
        if up {
            (*engine_ptr).invoke_method("open".into(), &[]);
        }
        up
    });
    let has = |journal: &std::path::Path, method: &str| {
        common::methods(journal).iter().any(|name| name == method)
    };
    let (asked, marked) = (journal.clone(), early.clone());
    let mut looks = 0;
    plan.until(1, 30, move |last| unsafe {
        looks += i32::from(has(&asked, "get_fresh_msg_cnt"));
        // View fills its rows, reader reaches the end; last look: what that sent is in the journal.
        match looks {
            1 => {
                (*engine_ptr).invoke_method("atEnd".into(), &[]);
            }
            2 => {
                (*engine_ptr).invoke_method("reachEnd".into(), &[]);
            }
            _ => {}
        }
        if looks < 3 && !last {
            return false;
        }
        marked.set(has(&asked, "marknoticed_chat") || has(&asked, "markseen_msgs"));
        std::fs::remove_file(&hold).expect("let core answer");
        true
    });
    let asked = journal.clone();
    plan.until(1, 30, move |last| unsafe {
        let done = has(&asked, "marknoticed_chat") || last;
        if done {
            (*engine_ptr).quit();
        }
        done
    });
    plan.run();
    engine.exec();
    assert!(
        !early.get(),
        "chat marked read while core was still asked what is unread"
    );
    assert!(has(&journal, "marknoticed_chat"), "badge stays");
}
