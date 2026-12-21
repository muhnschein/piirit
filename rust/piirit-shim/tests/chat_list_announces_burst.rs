//! Arrival landing while list's refresh is out is announced from rows read after it, not from
//! that refresh's: notification said chat's previous message, or nothing for a new chat. Chat
//! read before list reads its row, or while that answer is on the way: no banner, older
//! notification goes. Message opening with quote lines announced and restated by its own words
//! after them (#496).

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string announced: ''
        property int marked: 0
        ChatList {
            id: chats
            account_id: 1
            onMessage_arrived: {
                announced += chat_id + ':' + sender + ':' + preview + '|'
                if (notifier.item) { notifier.item.arrived(chat_id, chat_name, sender, preview, picture) }
            }
            onMessage_restated: {
                if (notifier.item) { notifier.item.restated(chat_id, chat_name, sender, preview, unread) }
            }
        }
        Loader { id: notifier }
        Connections {
            target: core
            onCore_event: {
                if (context_id === 0 && kind === 'WebxdcInstanceDeleted') {
                    marked = JSON.parse(payload_json).msgId
                }
                chats.handle_event(context_id, kind, payload_json)
            }
            onStatus_changed: {
                if (core.status === 'ready') { chats.reload() }
            }
        }
        function notify(url) {
            notifier.setSource(url, { appActive: false })
            return notifier.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function loaded() { return chats.count > 0 ? 'yes' : 'no' }
        function got() { return '' + marked }
        function heard() { return announced }
        // One chat's notification: up, banners popped.
        function note(chatId) {
            var note = notifier.item.notes[chatId]
            return note ? note.isPublished + '/' + note.bannerCount : 'none'
        }
        function said(chatId) {
            var note = notifier.item.notes[chatId]
            return note ? note.body + '|' + note.previewBody : 'none'
        }
    }
";

/// What a test does, in order.
#[derive(Clone, Copy)]
enum Do {
    /// Script lines for fake, last `mark N` (N from 1, one per `Script`); waits for marker.
    Script(&'static str),
    /// List's row reads answered only once released.
    Hold,
    /// Waits till that read is in, answer held.
    Held,
    Release,
    /// `look` once all is quiet.
    Look,
}

fn play(name: &str, steps: &[Do], look: impl Fn(&dyn Fn(&str, &[QVariant]) -> String) + 'static) {
    let temp = common::temp_tree(name);
    let script = temp.join("script");
    let gate = temp.join("gate");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_SCRIPT", &script);
        std::env::set_var("PIIRIT_FAKE_ITEMS_GATE", &gate);
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: steps fire inside `exec()`; engine outlives it.
    let call = move |name: &str, args: &[QVariant]| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), args))
            .map(|text| text.to_string())
            .unwrap_or_default()
    };
    let look = std::rc::Rc::new(look);

    let mut plan = common::Plan::default();
    plan.until(1, 30, move |_| call("loaded", &[]) == "yes");
    plan.after(0, move || {
        let url = QString::from(common::component_url("Notifier.qml"));
        assert_eq!(
            call("notify", &[url.into()]),
            "ok",
            "Notifier.qml did not load."
        );
    });
    let mut marks = 0;
    for &step in steps {
        match step {
            Do::Script(lines) => {
                marks += 1;
                let at = script.clone();
                plan.after_busy(0, move || {
                    let beside = at.with_extension("next");
                    std::fs::write(&beside, lines).expect("write the script");
                    std::fs::rename(&beside, &at).expect("hand the script over");
                });
                let mark = marks.to_string();
                plan.until(1, 30, move |_| call("got", &[]) == mark);
            }
            Do::Hold => {
                let at = gate.clone();
                plan.after(0, move || std::fs::write(&at, b"").expect("close the gate"));
            }
            Do::Held => {
                let held = gate.with_extension("held");
                plan.until(1, 30, move |_| held.exists());
            }
            Do::Release => {
                let at = gate.clone();
                plan.after_busy(0, move || std::fs::remove_file(&at).expect("open the gate"));
            }
            Do::Look => {
                let look = std::rc::Rc::clone(&look);
                plan.after(0, move || look(&call));
            }
        }
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
}

#[test]
fn arrivals_in_one_burst_are_each_announced_with_their_own_newest_message() {
    let heard = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let keep = std::rc::Rc::clone(&heard);
    // One batch: chat 5 (new) starts refresh; chat 2's arrival lands while it is out.
    play(
        "list-announces-burst",
        &[Do::Script("arrive 5\narrive 2\nmark 1\n"), Do::Look],
        move |call| *keep.borrow_mut() = call("heard", &[]),
    );

    let heard = heard.borrow();
    let mut announced: Vec<&str> = heard.split('|').filter(|part| !part.is_empty()).collect();
    announced.sort_unstable();
    assert_eq!(
        announced,
        vec!["2:Ada Lovelace:message 102", "5::message 101"],
        "two chats got a message in one burst and were not each announced once, saying that \
         message (chat 2 held `message 10` before)."
    );
}

#[test]
fn a_chat_read_before_its_rows_are_raises_no_banner_and_its_notification_goes() {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let keep = std::rc::Rc::clone(&seen);
    // Chat 4 notified; then, while chat 5's arrival is being read, chat 4 gets one more and is
    // read on another device: refresh after reads it with nothing unread.
    play(
        "list-announces-read",
        &[
            Do::Script("arrive 4\nmark 1\n"),
            Do::Look,
            Do::Script("arrive 5\narrive 4\nread 4\nmark 2\n"),
            Do::Look,
        ],
        move |call| {
            keep.borrow_mut().push((
                call("note", &[QVariant::from(4)]),
                call("note", &[QVariant::from(5)]),
                call("heard", &[]),
            ));
        },
    );

    let seen = seen.borrow();
    let context = format!("chat 4, chat 5, announced, after each batch: {seen:?}");
    assert_eq!(
        seen.first().map(|(four, _, _)| four.as_str()),
        Some("true/1"),
        "chat 4's first arrival raised no notification, so this proves nothing. {context}"
    );
    assert_eq!(
        seen.get(1)
            .map(|(four, five, _)| (four.as_str(), five.as_str())),
        Some(("false/1", "true/1")),
        "chat 4, read before the list read its row, popped a banner or kept its notification \
         (or chat 5 got none). {context}"
    );
}

#[test]
fn a_chat_read_while_its_row_is_on_the_way_raises_no_banner_but_its_next_message_does() {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let keep = std::rc::Rc::clone(&seen);
    // Chat 4's row read with its message unread; read on another device before that answer
    // lands. Then a new message: that one is announced.
    play(
        "list-announces-held",
        &[
            Do::Hold,
            Do::Script("arrive 4\nmark 1\n"),
            Do::Held,
            Do::Script("read 4\nmark 2\n"),
            Do::Release,
            Do::Look,
            Do::Script("arrive 4\nmark 3\n"),
            Do::Look,
        ],
        move |call| keep.borrow_mut().push(call("note", &[QVariant::from(4)])),
    );

    let seen = seen.borrow();
    assert_eq!(
        seen.first().map(String::as_str),
        Some("none"),
        "chat 4, read while the list's answer with its unread message was on the way, raised a \
         notification. After each look: {seen:?}"
    );
    assert_eq!(
        seen.get(1).map(String::as_str),
        Some("true/1"),
        "chat 4's next message, after the read, raised no notification. After each look: \
         {seen:?}"
    );
}

#[test]
fn a_reply_opening_with_quote_lines_is_announced_by_its_own_words() {
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let keep = std::rc::Rc::clone(&seen);
    // Bot's reply repeats the quote as Markdown above its words (core keeps such text); then edits
    // it. Chat 5 one to one, message 101.
    play(
        "list-announces-quote",
        &[
            Do::Script(
                "arrive 5 > ORIGINAL quoted text\\n> its second line\\n\\nACTUAL new reply\nmark 1\n",
            ),
            Do::Look,
            Do::Script("edit 101 > ORIGINAL quoted text\\n\\nEDITED reply\nmark 2\n"),
            Do::Look,
        ],
        move |call| keep.borrow_mut().push(call("said", &[QVariant::from(5)])),
    );

    let seen = seen.borrow();
    assert_eq!(
        seen.first().map(String::as_str),
        Some("ACTUAL new reply|ACTUAL new reply"),
        "the notification for a reply opening with quote lines did not lead with its new words. \
         After each look: {seen:?}"
    );
    assert_eq!(
        seen.get(1).map(String::as_str),
        // Restated in place: no banner text.
        Some("EDITED reply|"),
        "the edited reply's notification did not say its new words. After each look: {seen:?}"
    );
}
