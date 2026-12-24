//! Quick action from cover lands: chat list comes front, doing what action asks.
//!
//! Search empties and asks for keyboard. QR opens on named side. Chat is looked up first:
//! deleted since, it is "gone", not opened empty. Chat in another profile replaces the
//! whole stack with that profile's list, then opens from it.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Probe, components dir filled in; see `qml_chat_list.rs`.
fn probe_qml() -> String {
    let components =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components");
    PROBE_QML.replace("__COMPONENTS__", &components.display().to_string())
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import 'file://__COMPONENTS__'
    Item {
        id: probe

        // The page stack and the window, as far as the chat list reads
        // them. Each move is logged with what it was handed.
        property QtObject pageStack: QtObject {
            property var currentPage: null
            property string log: ''
            function name(page) { return ('' + page).split('/').pop() }
            function push(page, properties) {
                log += 'push:' + name(page) + ':' + JSON.stringify(properties) + '|'
                return null
            }
            property var target: null
            function replaceAbove(above, page, properties) {
                target = above
                log += 'replaceAbove:' + name(page) + ':' + JSON.stringify(properties) + '|'
            }
            function pop() { log += 'pop|' }
            // No chat open.
            function find(test) { return null }
        }
        property QtObject appWindow: QtObject {
            property int accountId: 0
            property Item chatList: null
            property int raised: 0
            // A page up that must not be jumped away from.
            property bool quickActionsPaused: false
            function activate() { raised += 1 }
        }

        Loader { id: loader }
        // A list attached beside a finished backup, as BackupPage puts it.
        Loader { id: attachedLoader }
        function attach(properties) {
            attachedLoader.setSource(Qt.resolvedUrl(loader.source), JSON.parse(properties))
            return attachedLoader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function detach() { attachedLoader.setSource('', {}); return 'ok' }
        function paused(on) { appWindow.quickActionsPaused = on === 'true'; return 'ok' }
        function load(url, properties) {
            loader.setSource('', {})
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
            return null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        // The list is the page on top, or something else is.
        function onTop(itIs) {
            pageStack.currentPage = itIs === 'true' ? loader.item : probe
            return 'ok'
        }
        function registered() {
            return appWindow.chatList === loader.item ? 'registered' : 'not registered'
        }
        function raised() { return '' + appWindow.raised }
        function act(kind, accountId, chatId) {
            loader.item.quickAction(kind, accountId, chatId)
            return 'ok'
        }
        // Notification tapped, as the window hands it on.
        function tapped(accountId, chatId) {
            loader.item.showChat(accountId, chatId)
            return 'ok'
        }
        function type(text) { findIn(loader.item, 'chatSearchField').text = text; return 'ok' }
        // The keyboard is on its way to the field: asked for, or given.
        function searchAsked() {
            var field = findIn(loader.item, 'chatSearchField')
            return loader.item.searchWanted || field.focus ? 'asked' : 'not asked'
        }
        function stackLog() {
            var log = pageStack.log
            pageStack.log = ''
            return log
        }
        function openAbove(chatId, chatName) {
            loader.item.openChatAbove(chatId, chatName)
            return 'ok'
        }
        function shareAbove(chatId, chatName, file, text) {
            loader.item.openChatAbove(chatId, chatName, file, text)
            return 'ok'
        }
        function openAboveAt(chatId, messageId) {
            loader.item.openChatAbove(chatId, '', '', '', messageId)
            return 'ok'
        }
        // Chat page opened around the list (new chat, QR, share) says it is on screen, then
        // gone: which of an arrival there and one elsewhere are announced.
        function onScreen(chatId, otherId) {
            var notifier = findIn(loader.item, 'notifier')
            notifier.appActive = true
            notifier.clearAll()
            loader.item.chatOnScreen(chatId)
            notifier.arrived(chatId, 'here', '', 'hi', '')
            var shown = '' + notifier.publishedCount()
            notifier.arrived(otherId, 'there', '', 'hi', '')
            shown += ',' + notifier.publishedCount()
            // Another chat's page gone: this one still on screen.
            loader.item.chatGone(otherId)
            notifier.arrived(chatId, 'here', '', 'hi', '')
            shown += ',' + notifier.publishedCount()
            loader.item.chatGone(chatId)
            notifier.arrived(chatId, 'here', '', 'hi', '')
            return shown + ',' + notifier.publishedCount()
        }
        function aboveWhom() {
            return pageStack.target === loader.item ? 'list' : '' + pageStack.target
        }
        function deleteChat(chatId) {
            findIn(loader.item, 'chats').delete_chat(chatId)
            return 'ok'
        }
        // The page arriving on screen, as a stack puts it there.
        function arrive() {
            loader.item.status = PageStatus.Inactive
            loader.item.status = PageStatus.Active
            return '' + loader.item.arrivingChatId
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_quick_action_lands_on_the_chat_list_and_does_what_it_says() {
    let temp = std::env::temp_dir().join(format!("piirit-qml-quick-land-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt and server start. Two profiles: chat can be in other.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1,2");
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(probe_qml().as_str()));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }
    macro_rules! act {
        ($kind:expr, $account:expr, $chat:expr) => {
            call!("act", QString::from($kind), $account, $chat)
        };
    }

    let list = common::page_url("ChatListPage.qml");
    let other = list.clone();

    let mut plan = common::Plan::default();

    // SAFETY: callbacks run only inside `exec()` on this thread.
    plan.after(1, move || unsafe {
        record!(
            "load",
            call!(
                "load",
                QString::from(list.clone()),
                QString::from(r#"{"accountId": 1}"#)
            )
        );
        record!("registered", call!("registered"));
        // Its notifications name its profile when tapped.
        record!(
            "notifier-profile",
            call!("get", QString::from("notifier"), QString::from("accountId"))
        );
        record!("on-top", call!("onTop", QString::from("true")));

        // Search: emptied, keyboard asked for.
        record!("typed", call!("type", QString::from("half a word")));
        record!("search", act!("search", 0, 0));
        record!(
            "search-text",
            call!(
                "get",
                QString::from("chatSearchField"),
                QString::from("text")
            )
        );
        record!("search-asked", call!("searchAsked"));
        record!("search-raised", call!("raised"));
        record!("search-stack", call!("stackLog"));

        // QR on the side the action names.
        record!("qr", act!("qr", 0, 0));
        record!("qr-stack", call!("stackLog"));
        record!("scan", act!("scan", 0, 0));
        record!("scan-stack", call!("stackLog"));

        // Profiles, as pull-down opens them.
        record!("profiles", act!("profiles", 0, 0));
        record!("profiles-stack", call!("stackLog"));

        // Over another page: that page goes first.
        record!("covered", call!("onTop", QString::from("false")));
        record!("qr-over", act!("qr", 0, 0));
        record!("qr-over-stack", call!("stackLog"));
        record!("uncovered", call!("onTop", QString::from("true")));

        // Chat of this profile: looked up, then opened.
        record!("chat", act!("chat", 1, 2));
    });

    plan.after(2, move || unsafe {
        record!("chat-stack", call!("stackLog"));
        // Notification of this profile's chat; then one an older version posted, no profile.
        record!("tapped-here", call!("tapped", 1, 2));
    });

    plan.after(2, move || unsafe {
        record!("tapped-here-stack", call!("stackLog"));
        record!("tapped-old", call!("tapped", 0, 2));
    });

    plan.after(2, move || unsafe {
        record!("tapped-old-stack", call!("stackLog"));
        record!("delete", call!("deleteChat", 1));
    });

    // Chat deleted since: said, not opened.
    plan.after(1, move || unsafe {
        record!("gone", act!("chat", 1, 1));
    });

    plan.after(1, move || unsafe {
        record!("gone-stack", call!("stackLog"));
        record!(
            "gone-notice",
            call!(
                "get",
                QString::from("goneNotice"),
                QString::from("shownText")
            )
        );
        // Chat of the other profile.
        record!("elsewhere", act!("chat", 2, 2));
    });

    plan.after(1, move || unsafe {
        record!("elsewhere-stack", call!("stackLog"));
        // Notification of the other profile's chat: same way there.
        record!("tapped-elsewhere", call!("tapped", 2, 2));
    });

    plan.after(1, move || unsafe {
        record!("tapped-elsewhere-stack", call!("stackLog"));
        // List that replaced stack, arriving with chat to open.
        record!(
            "arrived-load",
            call!(
                "load",
                QString::from(other.clone()),
                QString::from(
                    r#"{"accountId": 2, "arrivingChatId": 2, "arrivingChatName": "chat 2"}"#
                )
            )
        );
        record!("arrived-on-top", call!("onTop", QString::from("true")));
        record!("arrived", call!("arrive"));
    });

    plan.after(2, move || unsafe {
        record!("arrived-stack", call!("stackLog"));

        // Page up mid-work (backup being written) under a tap: app comes forward; nothing popped.
        call!("onTop", QString::from("false"));
        call!("paused", QString::from("true"));
        record!("paused-raised-before", call!("raised"));
        record!("paused", act!("qr", 0, 0));
        record!("paused-raised", call!("raised"));
        record!("paused-stack", call!("stackLog"));
        call!("paused", QString::from("false"));
        call!("onTop", QString::from("true"));

        // List attached beside finished backup: swipe back takes it; one under it stays.
        record!(
            "attach",
            call!(
                "attach",
                QString::from(r#"{"accountId": 2, "attached": true}"#)
            )
        );
        record!("attached-registered", call!("registered"));
        call!("detach");
    });

    plan.after(1, move || unsafe {
        record!("detached-registered", call!("registered"));

        // replaceAbove sets the open chat, as openChatAbove does.
        call!("stackLog");
        record!("above", call!("openAbove", 5, QString::from("chat 5")));
        record!("above-stack", call!("stackLog"));
        record!("above-whom", call!("aboveWhom"));
        record!(
            "above-viewing",
            call!(
                "get",
                QString::from("notifier"),
                QString::from("viewingChatId")
            )
        );
        // Contact page's Share: same landing, with what is shared.
        call!(
            "shareAbove",
            6,
            QString::from("chat 6"),
            QString::from("/tmp/contact.vcf"),
            QString::from("")
        );
        record!("shared-file-stack", call!("stackLog"));
        call!(
            "shareAbove",
            6,
            QString::from("chat 6"),
            QString::from(""),
            QString::from("ada@example.org")
        );
        record!("shared-text-stack", call!("stackLog"));
        // Media page's Show in chat with no conversation of that chat below: opens at message.
        call!("openAboveAt", 7, 15);
        record!("at-message-stack", call!("stackLog"));
        record!(
            "at-message-viewing",
            call!(
                "get",
                QString::from("notifier"),
                QString::from("viewingChatId")
            )
        );
        record!("on-screen", call!("onScreen", 8, 9));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(value("load"), "ok", "the chat list did not load. {context}");
    assert_eq!(
        value("paused-stack"),
        "",
        "a tap popped a page that was in the middle of something. {context}"
    );
    let raised_before: u32 = value("paused-raised-before").parse().unwrap_or_default();
    assert_eq!(
        value("paused-raised"),
        (raised_before + 1).to_string(),
        "the app did not come forward onto the page it kept. {context}"
    );
    assert_eq!(value("attach"), "ok", "{context}");
    assert_eq!(
        (
            value("attached-registered").as_str(),
            value("detached-registered").as_str()
        ),
        ("registered", "registered"),
        "a chat list attached beside a finished backup took the window's \
         quick actions, and left it with none once it went. {context}"
    );
    assert_eq!(
        value("registered"),
        "registered",
        "the chat list does not tell the window it is where quick actions \
         land. {context}"
    );
    assert_eq!(
        value("search-text"),
        "",
        "the search does not start empty. {context}"
    );
    assert_eq!(
        value("search-asked"),
        "asked",
        "the search field is not given the keyboard. {context}"
    );
    assert_eq!(
        value("search-raised"),
        "1",
        "the window is not brought up for a quick action. {context}"
    );
    assert_eq!(
        value("search-stack"),
        "",
        "the search moved the stack, with the list already on top. {context}"
    );
    assert_eq!(
        value("qr-stack"),
        r#"push:QrPage.qml:{"accountId":1,"mode":0}|"#,
        "the QR code action does not open this profile's code. {context}"
    );
    assert_eq!(
        value("scan-stack"),
        r#"push:QrPage.qml:{"accountId":1,"mode":1}|"#,
        "the scan action does not open the scanner. {context}"
    );
    assert_eq!(
        value("profiles-stack"),
        r#"push:ProfilesPage.qml:{"currentAccountId":1}|"#,
        "the profiles action does not open the profiles page. {context}"
    );
    assert_eq!(
        value("qr-over-stack"),
        r#"pop|push:QrPage.qml:{"accountId":1,"mode":0}|"#,
        "what was open over the list is not cleared first. {context}"
    );
    let chat = value("chat-stack");
    assert!(
        chat.starts_with("push:ConversationPage.qml:")
            && chat.contains(r#""accountId":1"#)
            && chat.contains(r#""chatId":2"#)
            && chat.contains(r#""chatName":"chat 2""#),
        "the chat is not opened by name in this profile: {chat}. {context}"
    );
    assert_eq!(
        value("notifier-profile"),
        "1",
        "the list's notifier does not know its profile, so a tap can't name it. {context}"
    );
    for label in ["tapped-here-stack", "tapped-old-stack"] {
        let tapped = value(label);
        assert!(
            tapped.starts_with("push:ConversationPage.qml:")
                && tapped.contains(r#""accountId":1"#)
                && tapped.contains(r#""chatId":2"#),
            "a tapped notification of this profile's chat does not open it ({label}): \
             {tapped}. {context}"
        );
    }
    assert_eq!(
        value("gone-stack"),
        "",
        "a deleted chat was opened. {context}"
    );
    assert_eq!(
        value("gone-notice"),
        "That chat no longer exists.",
        "a deleted chat is not said to be gone. {context}"
    );
    assert_eq!(
        value("elsewhere-stack"),
        r#"replaceAbove:ChatListPage.qml:{"accountId":2,"arrivingChatId":2,"arrivingChatName":"chat 2"}|"#,
        "another profile's chat does not bring that profile's list. {context}"
    );
    assert_eq!(
        value("tapped-elsewhere-stack"),
        value("elsewhere-stack"),
        "a tapped notification of another profile's chat does not bring that profile's list, \
         as its quick action does: chat ids are per profile. {context}"
    );
    assert_eq!(
        value("arrived"),
        "0",
        "the arriving chat is still waiting once the list is on screen. \
         {context}"
    );
    assert_eq!(
        (
            value("above"),
            value("above-stack"),
            value("above-whom"),
            value("above-viewing")
        ),
        (
            "ok".to_string(),
            r#"replaceAbove:ConversationPage.qml:{"accountId":2,"chatId":5,"chatName":"chat 5"}|"#
                .to_string(),
            "list".to_string(),
            "5".to_string()
        ),
        "a chat in common does not open in place of the pages over the list, \
         or the list does not count it as the open chat. {context}"
    );
    assert_eq!(
        (value("shared-file-stack"), value("shared-text-stack")),
        (
            r#"replaceAbove:ConversationPage.qml:{"accountId":2,"chatId":6,"chatName":"chat 6","sharedFile":"/tmp/contact.vcf"}|"#
                .to_string(),
            r#"replaceAbove:ConversationPage.qml:{"accountId":2,"chatId":6,"chatName":"chat 6","sharedText":"ada@example.org"}|"#
                .to_string()
        ),
        "a contact shared from its page does not reach the picked chat's bar or field. {context}"
    );
    assert_eq!(
        (value("at-message-stack"), value("at-message-viewing")),
        (
            r#"replaceAbove:ConversationPage.qml:{"accountId":2,"chatId":7,"chatName":"","findMessageId":15}|"#
                .to_string(),
            "7".to_string()
        ),
        "Show in chat from a media page with no conversation below does not open that chat \
         at the message, or the list does not count it as the open chat. {context}"
    );
    assert_eq!(
        value("on-screen"),
        "0,1,1,2",
        "a chat page opened around the list did not keep its arrivals quiet, or another \
         chat's did, or once it was gone its arrivals stayed quiet. {context}"
    );
    let arrived = value("arrived-stack");
    assert!(
        arrived.starts_with("push:ConversationPage.qml:")
            && arrived.contains(r#""accountId":2"#)
            && arrived.contains(r#""chatId":2"#)
            && arrived.contains(r#""chatName":"chat 2""#),
        "the other profile's list does not open the chat it came for: \
         {arrived}. {context}"
    );
}

/// Tap on another profile's notification (or missed call) that started the app: core not up
/// yet. Chat opened once it is, not dropped.
#[test]
fn a_chat_tapped_before_the_core_is_up_opens_once_it_is() {
    let temp = std::env::temp_dir().join(format!("piirit-qml-quick-cold-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1,2");
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(probe_qml().as_str()));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let core_ptr = std::ptr::addr_of!(core_box);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let list = common::page_url("ChatListPage.qml");
    let mut plan = common::Plan::default();

    // SAFETY: callbacks run only inside `exec()` on this thread; all they point at outlives it.
    plan.after(1, move || unsafe {
        (*steps_ptr).push((
            "load",
            call!(
                "load",
                QString::from(list.clone()),
                QString::from(r#"{"accountId": 1}"#)
            ),
        ));
        call!("onTop", QString::from("true"));
        call!("stackLog");
        call!("tapped", 2, 2);
        (*steps_ptr).push(("before-core", call!("stackLog")));
        (*core_ptr)
            .pinned()
            .borrow_mut()
            .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    });

    plan.until(1, 20, move |last| unsafe {
        let log = call!("stackLog");
        if log.is_empty() && !last {
            return false;
        }
        (*steps_ptr).push(("after-core", log));
        (*engine_ptr).quit();
        true
    });

    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");
    assert_eq!(value("load"), "ok", "the chat list did not load. {context}");
    assert_eq!(
        value("before-core"),
        "",
        "a chat was opened before the core was up to look it up. {context}"
    );
    assert_eq!(
        value("after-core"),
        r#"replaceAbove:ChatListPage.qml:{"accountId":2,"arrivingChatId":2,"arrivingChatName":"chat 2"}|"#,
        "a tap on another profile's chat that started the app was dropped, not opened once \
         the core was up. {context}"
    );
}
