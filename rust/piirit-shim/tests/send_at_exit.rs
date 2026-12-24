//! Closing the app right after Send: core is stopped only once it has stored the message and, with
//! network, sent it.

// Qt harness: see call_at_exit.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: chat; account_id: 1; chat_id: 1 }
        function send() { chat.send('on my way') }
        function draft() { chat.save_draft('a photo') }
        function photo() { chat.send_file('a photo', '/nowhere/holiday.jpg') }
        function offline() { core.stop_all_account_io() }
    }
";

/// Runs app till `steps` are done and core has seen `until`, closes it as window close does.
/// `gate`: file core waits on, by its env name; removed once core has seen `opener` and a moment
/// passed. Gives journal's methods, and whether the gate was still shut when app was gone.
fn close_after(
    name: &str,
    steps: &[&'static str],
    until: &'static [&'static str],
    gate: Option<(&str, &'static str)>,
) -> (Vec<String>, bool) {
    let temp = common::temp_tree(name);
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let shut = temp.join("gate");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        if let Some((variable, _)) = gate {
            std::fs::write(&shut, "").expect("shut the gate");
            std::env::set_var(variable, &shut);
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
    let core_ptr = std::ptr::addr_of!(core_box);
    let mut plan = common::Plan::default();
    // SAFETY for every block: fire only inside `exec()` on this thread; pointees outlive it.
    let steps = steps.to_vec();
    plan.until(1, 30, move |last| unsafe {
        let up = common::ready(&*core_ptr);
        if up || last {
            for step in &steps {
                (*engine_ptr).invoke_method((*step).into(), &[]);
            }
        }
        up || last
    });
    let seen = journal.clone();
    plan.until(1, 30, move |last| unsafe {
        let done = until.iter().all(|method| has(&seen, method)) || last;
        if done {
            (*engine_ptr).quit();
        }
        done
    });
    plan.run();
    engine.exec();
    let opening = gate.map(|(_, opener)| open_later(&journal, &shut, opener));
    let _ended = piirit_shim::shutdown();
    let left = shut.exists();
    if let Some(opening) = opening {
        opening.join().expect("open the gate");
    }
    (common::methods(&journal), left)
}

fn has(journal: &Path, method: &str) -> bool {
    common::methods(journal).iter().any(|name| name == method)
}

/// Gate opens a moment after core has seen `opener`: an app that doesn't wait is gone by then.
fn open_later(journal: &Path, gate: &Path, opener: &'static str) -> std::thread::JoinHandle<()> {
    let (journal, gate): (PathBuf, PathBuf) = (journal.into(), gate.into());
    // Poll's gap, and the moment a waiting app outlasts.
    #[allow(clippy::disallowed_methods)]
    std::thread::spawn(move || {
        for _ in 0..40 {
            if has(&journal, opener) {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(300));
        std::fs::remove_file(gate).expect("open the gate");
    })
}

#[test]
fn a_photo_core_has_not_stored_yet_is_waited_for() {
    let gate = ("PIIRIT_FAKE_SEND_GATE", "send_msg");
    let (methods, left) = close_after("exit-photo", &["photo"], &["send_msg"], Some(gate));
    assert!(
        !left,
        "core was stopped with the photo in hand: {methods:?}"
    );
    assert!(
        methods.iter().any(|name| name == "is_sending_finished"),
        "nobody asked whether the photo went out: {methods:?}"
    );
}

/// Written while the photo was picked; page is gone by core's answer.
#[test]
fn the_words_sent_are_not_left_as_a_draft() {
    let gate = ("PIIRIT_FAKE_SEND_GATE", "send_msg");
    let seen = &["misc_set_draft", "send_msg"];
    let (methods, _) = close_after("exit-draft", &["draft", "photo"], seen, Some(gate));
    assert!(
        methods.iter().any(|name| name == "remove_draft"),
        "the next start offers the sent words again: {methods:?}"
    );
}

#[test]
fn a_stored_message_is_waited_for_until_it_is_out() {
    let gate = ("PIIRIT_FAKE_OUTBOX", "is_sending_finished");
    let (methods, left) = close_after("exit-queue", &["send"], &["misc_send_msg"], Some(gate));
    assert!(
        !left,
        "core was stopped before the message was out: {methods:?}"
    );
}

#[test]
fn without_network_a_stored_message_waits_for_the_next_start() {
    let gate = ("PIIRIT_FAKE_OUTBOX", "never");
    let steps = ["offline", "send"];
    let seen = &["stop_io_for_all_accounts", "misc_send_msg"];
    let (methods, left) = close_after("exit-offline", &steps, seen, Some(gate));
    assert!(left, "app stayed for a message that cannot go: {methods:?}");
}

#[test]
fn with_nothing_sent_nothing_is_asked() {
    let (methods, _) = close_after("exit-idle", &[], &[], None);
    assert!(
        !methods.iter().any(|name| name == "is_sending_finished"),
        "{methods:?}"
    );
}
