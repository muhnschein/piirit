//! Message for the open chat while another page (picture, contact) covers it: notified, and up
//! till reader is back at the chat itself (#614).
//!
//! Page stack is a stand-in: only its `currentPage`.

#![allow(clippy::expect_used)]

mod common;

use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Nemo.Notifications 1.0
    Item {
        property QtObject pageStack: QtObject {
            property var currentPage: null
            property bool busy: false
            function push() { return null }
        }
        Loader { id: loader }
        Notification { id: phone }
        // Last script marker core's events carried here.
        property string marked: ''
        Connections {
            target: core
            onCore_event: {
                if (context_id === 0) { marked = '' + JSON.parse(payload_json).msgId }
            }
        }
        function notifier() {
            for (var i = 0; i < loader.item.data.length; i++) {
                if (loader.item.data[i].objectName === 'notifier') { return loader.item.data[i] }
            }
            return null
        }
        function load(url) {
            loader.setSource(url, { accountId: 1 })
            pageStack.currentPage = loader.item
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function front(on) { notifier().appActive = on; return 'ok' }
        // Row tapped; chat's page comes once loaded.
        function tapRow(chatId) { loader.item.openChat(chatId, '', 0); return 'ok' }
        // Chat's page comes on top, or reader is back at it: page says so itself.
        function chat(accountId, chatId) {
            pageStack.currentPage = { holdsChat: true, accountId: accountId, chatId: chatId }
            if (accountId === 1) { loader.item.chatOnScreen(chatId) }
            return 'ok'
        }
        // As media, contact pages: they name the chat too.
        function cover(chatId) {
            pageStack.currentPage = { accountId: 1, chatId: chatId }
            return 'ok'
        }
        // List on top, still sliding in.
        function list() { pageStack.currentPage = loader.item; return 'ok' }
        function got() { return marked }
        function held() {
            return phone.notifications().map(function (note) { return note.body }).join(' | ')
        }
    }
";

enum Do {
    /// Message for chat, with that text; waits till app got it.
    Arrive(u32, &'static str),
    /// Probe call.
    Move(fn(&Qml) -> String),
    /// Notifications up.
    Look,
}

/// Plays steps over chat list, app in front; answers each `Look`.
fn looks(name: &str, steps: Vec<Do>) -> Vec<String> {
    let mut probe = Probe::new(name);
    let script = probe.temp().join("script");
    probe = probe
        .env("PIIRIT_FAKE_SCRIPT", &script)
        .core()
        .stubs()
        .load(PROBE_QML)
        .start();
    probe.until(1, 20, |qml, _| common::ready(qml.core()));
    probe.after(0, |qml| {
        assert_eq!(
            call!(qml, "load", common::page_url("ChatListPage.qml")),
            "ok"
        );
        call!(qml, "front", true);
    });
    let mut marks = 0_u32;
    for step in steps {
        match step {
            Do::Arrive(chat, text) => {
                marks = marks.saturating_add(1);
                let (at, mark) = (script.clone(), marks.to_string());
                let lines = format!("arrive {chat} {text}\nmark {mark}\n");
                probe.after(0, move |_| {
                    let beside = at.with_extension("next");
                    std::fs::write(&beside, lines).expect("write the script");
                    std::fs::rename(&beside, &at).expect("hand the script over");
                });
                probe.until(1, 30, move |qml, _| call!(qml, "got") == mark);
            }
            Do::Move(step) => probe.after(0, move |qml| assert_eq!(step(qml), "ok")),
            Do::Look => probe.after(0, |qml| qml.record("held", call!(qml, "held"))),
        }
    }
    probe.run();
    probe.steps().into_iter().map(|(_, held)| held).collect()
}

#[test]
fn a_message_under_another_page_is_notified_till_reader_is_back() {
    let seen = looks(
        "notification-covered",
        vec![
            Do::Move(|qml| call!(qml, "chat", 1, 4)),
            Do::Arrive(4, "In sight"),
            Do::Look,
            Do::Move(|qml| call!(qml, "cover", 4)),
            Do::Arrive(4, "Under picture"),
            Do::Look,
            Do::Move(|qml| call!(qml, "front", false)),
            Do::Arrive(4, "Away"),
            Do::Move(|qml| call!(qml, "front", true)),
            Do::Look,
            Do::Move(|qml| call!(qml, "chat", 1, 4)),
            Do::Look,
            Do::Arrive(4, "In sight again"),
            Do::Look,
            // Chat itself on top, app away and back.
            Do::Move(|qml| call!(qml, "front", false)),
            Do::Arrive(4, "Away again"),
            Do::Look,
            Do::Move(|qml| call!(qml, "front", true)),
            Do::Look,
        ],
    );
    assert_eq!(
        seen,
        ["", "Under picture", "Away", "", "", "Away again", ""]
    );
}

#[test]
fn leaving_past_the_chat_keeps_its_notification() {
    let seen = looks(
        "notification-past-chat",
        vec![
            Do::Move(|qml| call!(qml, "chat", 1, 4)),
            Do::Move(|qml| call!(qml, "cover", 4)),
            Do::Arrive(4, "Under picture"),
            Do::Move(|qml| call!(qml, "list")),
            Do::Look,
        ],
    );
    assert_eq!(seen, ["Under picture"]);
}

#[test]
fn a_message_for_a_chat_just_opening_is_not_notified() {
    let seen = looks(
        "notification-opening",
        vec![
            Do::Move(|qml| call!(qml, "tapRow", 4)),
            Do::Arrive(4, "As it opens"),
            Do::Arrive(2, "Another chat"),
            Do::Look,
        ],
    );
    assert_eq!(seen, ["Ada Lovelace: Another chat"]);
}

#[test]
fn another_profiles_chat_of_the_same_number_hides_nothing() {
    let seen = looks(
        "notification-other-profile",
        vec![
            Do::Move(|qml| call!(qml, "chat", 1, 4)),
            Do::Move(|qml| call!(qml, "chat", 2, 4)),
            Do::Arrive(4, "First profile's"),
            Do::Look,
        ],
    );
    assert_eq!(seen, ["First profile's"]);
}
