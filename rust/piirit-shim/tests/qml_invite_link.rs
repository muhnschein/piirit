//! Invite link tapped in a message, plain or labelled: core reads it, app asks with name of
//! contact, group or channel, joins on accept; chat opens over page tapped on, browser never.
//! Refused, or own invite: page says so. Declined, or chat's own invite: nothing opens. Other
//! links on invite site stay web pages (#527). In conversation and on message page.
//!
//! Conversation loaded from QML tree copy with `EnterKey` taken out; see
//! `common::qml_tree_without_enter_key`. Steps wait on core's answers, not on time.

// Qt harness: see qml_open_link.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::sync::Mutex;

use piirit_shim::DeltaChatCore;
use qmetaobject::log::{install_message_handler, QMessageLogContext, QtMsgType};
use qmetaobject::*;

mod common;

/// Addresses handed to browser: offscreen platform opens nothing, logs what it was asked.
static OPENED: Mutex<Vec<String>> = Mutex::new(Vec::new());

extern "C" fn keep_message(_: QtMsgType, _: &QMessageLogContext, message: &QString) {
    let message = message.to_string();
    if let Some(rest) = message.split("openUrl() for '").nth(1) {
        if let Ok(mut opened) = OPENED.lock() {
            opened.push(rest.split('\'').next().unwrap_or_default().to_string());
        }
    }
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        // Silica's `pageStack`: dialog made for real, else push recorded.
        property QtObject pageStack: QtObject {
            property string log: ''
            function push(page, properties) {
                var name = ('' + page).split('/').pop()
                if (name === 'InviteDialog.qml') {
                    dialog.setSource(page, properties)
                    log += 'ask:' + findIn(dialog.item, 'inviteQuestion').name + '|'
                    return dialog.item
                }
                log += name + '(account=' + properties.accountId
                       + ',opened=' + (properties.chatId > 0)
                       + ',name=' + properties.chatName + ')|'
                lastChat = properties.chatId
                return null
            }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        property int lastChat: 0
        function pushed() { var was = pageStack.log; pageStack.log = ''; return was }
        function said() { return pageStack.log + loader.item.errorMessage }
        Loader { id: loader; width: 540; height: 960 }
        Loader { id: dialog; width: 540; height: 960 }
        function load(url, properties) {
            loader.setSource(url, JSON.parse(properties))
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
        function has(name) { return '' + (findIn(loader.item, name) !== null) }
        // Tap on link: message page's label reports it, bubble finds it under finger.
        function tap(name, link) {
            var item = findIn(loader.item, name)
            if (item.followLink) { item.followLink(link) } else { item.linkActivated(link) }
            return 'ok'
        }
        // Page under dialog; accepted, back on screen.
        function accept() {
            loader.item.status = PageStatus.Inactive
            dialog.item.accepted()
            return 'ok'
        }
        function back() { loader.item.status = PageStatus.Active; return 'ok' }
        function failure() { return loader.item.errorMessage }
        // Next chat fake core makes: page's own, never pushed.
        function onNextChat() { lastChat += 1; loader.item.chatId = lastChat; return 'ok' }
    }
";

const INVITE: &str = "https://i.delta.chat/#ABCDEF&a=ada%40example.org&n=Ada";
/// Invites, and what reader is asked. Contact's name from core, group's with its emoji.
const ASKED: [(&str, &str); 3] = [
    (INVITE, "ask:Chat with ada?|"),
    (
        "https://i.delta.chat/#ABCDEF&a=ada%40example.org&g=Boat&x=1",
        "ask:Do you want to join the group \"Boat 🌻\"?|",
    ),
    (
        "https://i.delta.chat/#ABCDEF&a=ada%40example.org&b=News",
        "ask:Do you want to join the channel \"News\"?|",
    ),
];
const OWN: &str = "https://i.delta.chat/#ABCDEF&a=me%40example.org&n=Me";
/// Form of an invite, fake core can't read it.
const REFUSED: &str = "https://i.delta.chat/#broken";
/// No invite in them. Core knows site in lower case only.
const WEB: [&str; 5] = [
    "https://I.DELTA.CHAT/#ABCDEF",
    "https://i.delta.chat/",
    "https://i.delta.chat/#",
    "https://i.delta.chat.evil.example/#ABCDEF",
    "https://evil.example/?https://i.delta.chat/#ABCDEF",
];

#[test]
#[allow(clippy::too_many_lines)]
fn an_invite_link_in_a_message_is_asked_about_and_followed_in_the_app() {
    let temp = common::temp_tree("invite-link");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    install_message_handler(Some(keep_message));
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
    let mut steps: Vec<(String, String)> = Vec::new();
    let steps_ptr: *mut Vec<(String, String)> = std::ptr::addr_of_mut!(steps);
    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from(QString::from($arg))),*],
            );
            QString::from_qvariant(result).map(|value| value.to_string()).unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label.to_string(), $value))
        };
    }
    let joins = move || {
        common::calls(&journal)
            .iter()
            .filter(|(method, _)| method == "secure_join")
            // Profile 1's.
            .filter(|(_, params)| params[0] == 1)
            .map(|(_, params)| params[1].as_str().unwrap_or_default().to_string())
            .collect::<Vec<_>>()
            .join("|")
    };

    let mut plan = common::Plan::default();
    for (turn, page, label, url, properties) in [
        (
            1,
            "chat",
            "messageDelegate",
            common::page_url_in(&tree, "ConversationPage.qml"),
            r#"{"accountId": 1, "chatId": 1, "chatName": "chat 1"}"#,
        ),
        (
            2,
            "message",
            "bodyLabel",
            common::page_url("MessagePage.qml"),
            r#"{"accountId": 1, "messageId": 11, "senderName": "Ada"}"#,
        ),
    ] {
        plan.after(1, move || unsafe {
            record!(
                format!("{page}-load"),
                call!("load", url.as_str(), properties)
            );
        });
        plan.until(1, 30, move |last| unsafe {
            last || call!("has", label) == "true"
        });
        plan.after(0, move || unsafe {
            for web in WEB {
                call!("tap", label, web);
            }
            record!(format!("{page}-web"), call!("pushed"));
        });
        // Asked, and left at that. Last one labelled: address without its mark.
        for (index, (invite, _)) in ASKED.into_iter().enumerate() {
            plan.after(0, move || unsafe {
                call!(
                    "tap",
                    label,
                    if index == 2 {
                        format!("piirit-ask:{invite}")
                    } else {
                        invite.to_string()
                    }
                );
                // Second tap while core reads first: one question.
                call!("tap", label, invite);
            });
            plan.until(1, 30, move |last| unsafe {
                let ready = !call!("said").is_empty() && piirit_shim::core_settled();
                if ready || last {
                    record!(format!("{page}-asked{index}"), call!("pushed"));
                }
                ready
            });
        }
        let joined = joins.clone();
        plan.after(0, move || unsafe {
            record!(format!("{page}-declined"), joined());
            call!("accept");
        });
        let joined = joins.clone();
        plan.until(1, 30, move |last| unsafe {
            if !last && (joined().split('|').count() < turn || !piirit_shim::core_settled()) {
                return false;
            }
            record!(format!("{page}-joined"), joined());
            // Dialog still leaving: Silica would drop push.
            record!(format!("{page}-under-dialog"), call!("pushed"));
            call!("back");
            record!(format!("{page}-opened"), call!("pushed"));
            true
        });
        for (step, link) in [
            ("refused", REFUSED),
            ("own-invite", OWN),
            ("again", REFUSED),
        ] {
            plan.after(0, move || unsafe {
                call!("tap", label, link);
                record!(format!("{page}-{step}-cleared"), call!("failure"));
            });
            plan.until(1, 30, move |last| unsafe {
                let ready = !call!("said").is_empty();
                if ready || last {
                    record!(format!("{page}-{step}"), call!("said"));
                    call!("pushed");
                }
                ready
            });
        }
    }
    // Chat's own invite, in that chat and on a message of it.
    for (joins_then, page, label, url, properties) in [
        (
            3,
            "chat",
            "messageDelegate",
            common::page_url_in(&tree, "ConversationPage.qml"),
            r#"{"accountId": 1, "chatId": 1, "chatName": "chat 1"}"#,
        ),
        (
            4,
            "message",
            "bodyLabel",
            common::page_url("MessagePage.qml"),
            r#"{"accountId": 1, "chatId": 1, "messageId": 11}"#,
        ),
    ] {
        plan.after(1, move || unsafe {
            call!("load", url.as_str(), properties);
        });
        plan.until(1, 30, move |last| unsafe {
            last || call!("has", label) == "true"
        });
        plan.after(0, move || unsafe {
            call!("onNextChat");
            call!("tap", label, INVITE);
        });
        plan.until(1, 30, move |last| unsafe {
            let asked = !call!("said").is_empty();
            if asked || last {
                call!("accept");
                call!("back");
            }
            asked
        });
        let joined = joins.clone();
        plan.until(1, 30, move |last| unsafe {
            let count = joined().split('|').count();
            if !last && (count < joins_then || !piirit_shim::core_settled()) {
                return false;
            }
            record!(format!("own-{page}-joined"), count.to_string());
            record!(format!("own-{page}"), call!("pushed"));
            true
        });
    }
    plan.after(0, move || unsafe {
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let context = format!("steps: {steps:?}");
    let value = |label: String| common::value_of(&steps, &label).to_string();
    let (channel, _) = ASKED[2];
    for (page, joined) in [
        ("chat", channel.to_string()),
        ("message", format!("{channel}|{channel}")),
    ] {
        let step = |label: &str| value(format!("{page}-{label}"));
        assert_eq!(step("load"), "ok", "{context}");
        assert_eq!(
            step("web"),
            "",
            "a web page's link was asked about. {context}"
        );
        for (index, (_, question)) in ASKED.into_iter().enumerate() {
            assert_eq!(
                step(&format!("asked{index}")),
                question,
                "an invite was not asked about once, by name. {context}"
            );
        }
        assert_eq!(
            step("declined"),
            joined.rsplit_once('|').map_or("", |(before, _)| before),
            "an invite was followed before it was accepted. {context}"
        );
        assert_eq!(
            step("joined"),
            joined,
            "an accepted invite was not followed. {context}"
        );
        assert_eq!(
            (step("under-dialog").as_str(), step("opened").as_str()),
            ("", "ConversationPage.qml(account=1,opened=true,name=News)|"),
            "the invite's chat did not open once the page was back. {context}"
        );
        for label in ["refused", "again"] {
            assert_eq!(
                step(label),
                "that link is not a contact, group or channel invite (failed to decode)",
                "{context}"
            );
        }
        assert_eq!(
            step("own-invite-cleared"),
            "",
            "an old failure stayed. {context}"
        );
        assert_eq!(
            step("own-invite"),
            "This is your own invite link.",
            "{context}"
        );
    }
    for (page, joins_then) in [("chat", "3"), ("message", "4")] {
        assert_eq!(
            (
                value(format!("own-{page}-joined")),
                value(format!("own-{page}"))
            ),
            (joins_then.to_string(), ASKED[0].1.to_string()),
            "a chat's own invite opened it a second time. {context}"
        );
    }
    let opened = OPENED.lock().map(|list| list.clone()).unwrap_or_default();
    // Qt lower-cases the site.
    let web = WEB.map(|link| link.replace("I.DELTA.CHAT", "i.delta.chat"));
    assert_eq!(
        opened,
        [&web[..], &web[..]].concat(),
        "what went to the browser. {context}"
    );
}
