//! What the phone itself finds out about a sound: read from the file once, kept over a restart,
//! forgotten with the message. Real files, real store.

// Qt harness: see qml_chat_list.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        id: probe
        property string told: ''
        property bool onScreen: true
        Loader { id: holder; active: true; sourceComponent: facts }
        Component {
            id: facts
            SoundFacts {
                active: probe.onScreen
                onKnown: {
                    probe.told += message_id + ':' + bars.length + ':' + duration_ms + ':'
                                  + heard + ';'
                }
                onGone: probe.told += message_id + ':gone;'
            }
        }
        // As a new start: nothing remembered but the store.
        function restart() { holder.active = false; holder.active = true }
        function look(id, path, sent) { holder.item.look(1, id, path, sent) }
        function mark(id) { holder.item.mark_heard(1, id) }
        function event(kind) { holder.item.handle_event(1, kind, '{}') }
        function drop(id) { holder.item.handle_event(1, 'MsgDeleted', JSON.stringify({ msgId: id })) }
        function run(script) { return '' + eval(script) }
    }
";

#[test]
fn a_sound_is_read_once_kept_over_a_restart_and_forgotten_with_its_message() {
    let temp = common::temp_tree("sound-facts");
    std::fs::create_dir_all(temp.join("accounts")).expect("create accounts dir");
    let tone = temp.join("tone.m4a");
    piirit_video::synth_tone(&tone, 3, 44_100, 1, false).expect("write the tone");
    let broken = temp.join("broken.m4a");
    std::fs::write(&broken, [7_u8; 400]).expect("write the broken file");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();
    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(PROBE_QML));

    let later = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("a clock")
        .as_secs()
        + 600;
    let tone = tone.display().to_string();
    let broken = broken.display().to_string();
    // What to do, then all that is told: message:bars:ms:heard.
    let steps = [
        // Core talks before anyone looks: count starts here, not at the first look.
        ("event('Info')".to_owned(), ""),
        (
            format!("look(19, '{tone}', Math.floor(Date.now() / 1000))"),
            "19:0:0:false;19:100:3000:false;",
        ),
        // Known at once: nothing yet. Then read.
        (
            format!("look(20, '{tone}', {later})"),
            "20:0:0:false;20:100:3000:false;",
        ),
        // Back on screen: not read again.
        (format!("look(20, '{tone}', {later})"), "20:100:3000:false;"),
        ("mark(20); mark(20)".to_owned(), "20:100:3000:true;"),
        // Sent before Piirit kept count.
        (
            format!("look(21, '{tone}', 1000)"),
            "21:0:0:true;21:100:3000:true;",
        ),
        // Can't be read: said once, not tried again.
        (
            format!("look(22, '{broken}', {later})"),
            "22:0:0:false;22:0:0:false;",
        ),
        (format!("look(22, '{broken}', {later})"), "22:0:0:false;"),
        // In background files wait.
        (
            format!("onScreen = false; look(24, '{tone}', {later})"),
            "24:0:0:false;",
        ),
        ("onScreen = true".to_owned(), "24:100:3000:false;"),
        // New start, file gone: store knows.
        (
            format!("restart(); look(20, '/nowhere.m4a', {later})"),
            "20:100:3000:true;",
        ),
        // Second one is answered by the store after it dropped the first.
        (
            format!("drop(20); look(23, '{tone}', {later})"),
            "20:gone;23:0:0:false;23:100:3000:false;",
        ),
        (
            format!("restart(); look(20, '/nowhere.m4a', {later})"),
            "20:0:0:false;",
        ),
    ];

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: runs inside `exec()`; `engine` outlives it.
    let run = move |script: &str| unsafe {
        let answer = (*engine_ptr).invoke_method("run".into(), &[QString::from(script).into()]);
        QString::from_qvariant(answer)
            .unwrap_or_default()
            .to_string()
    };
    let told: Rc<RefCell<Vec<String>>> = Rc::default();
    let mut plan = common::Plan::default();
    for (script, wanted) in steps.clone() {
        plan.after(0, move || {
            run(&format!("told = ''; {script}"));
        });
        plan.poll(Duration::from_millis(50), 400, move |_| {
            run("told").matches(';').count() >= wanted.matches(';').count()
        });
        // Anything told too much comes now.
        let told = told.clone();
        plan.after(1, move || told.borrow_mut().push(rounded(&run("told"))));
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();

    let told = told.borrow();
    for (index, (script, wanted)) in steps.iter().enumerate() {
        assert_eq!(
            told.get(index).map(String::as_str),
            Some(*wanted),
            "after {script}. {told:?}"
        );
    }
}

/// Codec pads: length to nearest 100 ms.
fn rounded(told: &str) -> String {
    told.split_inclusive(';')
        .map(|one| {
            let mut parts: Vec<String> = one.split(':').map(str::to_owned).collect();
            if let Some(ms) = parts.get_mut(2) {
                let exact: u32 = ms.parse().expect("a length");
                *ms = ((exact + 50) / 100 * 100).to_string();
            }
            parts.join(":")
        })
        .collect()
}

/// Core sends no `MsgDeleted` for a deleted chat's messages, nor for a removed profile's.
#[test]
fn messages_gone_unsaid_are_forgotten_at_the_next_start() {
    let temp = common::temp_tree("sound-facts-sweep");
    std::fs::create_dir_all(temp.join("accounts")).expect("create accounts dir");
    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", common::fresh_journal(&temp));
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();
    let core = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: runs inside `exec()`; `engine` outlives it.
    let run = move |script: &str| unsafe {
        (*engine_ptr).invoke_method("run".into(), &[QString::from(script).into()]);
    };
    let marked = {
        let file = temp.join("sounds.sqlite");
        move || -> Vec<(u32, u32)> {
            rusqlite::Connection::open(&file)
                .and_then(|store| {
                    store
                        .prepare("SELECT account, msg FROM heard ORDER BY account, msg")?
                        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                        .collect()
                })
                .unwrap_or_default()
        }
    };
    let mut plan = common::Plan::default();
    // 13 is there; 4242 and profile 99 are not. No core yet: all stay.
    plan.after(0, move || {
        run("mark(13); mark(4242); holder.item.mark_heard(99, 13); event('Info')");
    });
    let all = marked.clone();
    plan.poll(Duration::from_millis(50), 400, move |last| {
        assert!(!last, "never written: {:?}", all());
        all().len() == 3
    });
    let core_ptr = std::ptr::addr_of!(core);
    plan.after(0, move || unsafe {
        (*core_ptr)
            .pinned()
            .borrow_mut()
            .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    });
    let left = marked.clone();
    plan.poll(Duration::from_millis(50), 200, move |_| {
        // First one after core is up sweeps.
        run("event('Info')");
        left().len() < 3
    });
    plan.after(1, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    assert_eq!(marked(), [(1, 13)]);
}
