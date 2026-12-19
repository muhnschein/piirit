//! Arrival landing while list's refresh is out is announced from rows read after it, not from
//! that refresh's: notification said chat's previous message, or nothing for a new chat. One
//! read before its rows are, nothing unread left: no banner, older notification withdrawn.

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
    }
";

/// Each batch of script lines, ending `mark N` (N counting from 1), handed over once the one
/// before reached the list; `look` runs once its marker is in.
fn play(
    name: &str,
    batches: &[&'static str],
    look: impl Fn(usize, &dyn Fn(&str, &[QVariant]) -> String) + 'static,
) {
    let temp = common::temp_tree(name);
    let script = temp.join("script");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_SCRIPT", &script);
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
    for (index, &batch) in batches.iter().enumerate() {
        let at = script.clone();
        plan.after(0, move || {
            let beside = at.with_extension("next");
            std::fs::write(&beside, batch).expect("write the script");
            std::fs::rename(&beside, &at).expect("hand the script over");
        });
        let mark = (index + 1).to_string();
        plan.until(1, 30, move |_| call("got", &[]) == mark);
        let look = std::rc::Rc::clone(&look);
        plan.after(0, move || look(index, &call));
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
        &["arrive 5\narrive 2\nmark 1\n"],
        move |_, call| *keep.borrow_mut() = call("heard", &[]),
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
        &["arrive 4\nmark 1\n", "arrive 5\narrive 4\nread 4\nmark 2\n"],
        move |_, call| {
            keep.borrow_mut().push((
                call("note", &[4.into()]),
                call("note", &[5.into()]),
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
