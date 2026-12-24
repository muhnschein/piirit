//! Window's half of cover quick actions: whether cover may offer them, and where a tap goes.
//!
//! Not before a chat list exists, nor while a page that must not be jumped away from is up
//! (backup, restore, code shown or read), anywhere in stack. Tap is read against settings
//! and handed to chat list with what it needs (camera action: whether that side sends at
//! once). Unknown kind: goes nowhere. Notification tap: window's adaptor hands chat to list.
//! Share into chat that is open below: that page takes it.
//! Bus name taken only once share target's objects are up (share sheet starts app, #373).

// Qt harness: see qml_startup.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Window, loaded as `qml_last_profile` loads it, components dir imported for settings.
fn probe_qml(components: &std::path::Path) -> String {
    PROBE_QML.replace("__COMPONENTS__", &components.display().to_string())
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Nemo.DBus 2.0
    import 'file://__COMPONENTS__'
    Item {
        id: probe

        // The stack as Silica has it: pages top first, in plain JS (no change
        // signal); current page apart, mid-pop the one leaving, already off.
        property QtObject pageStack: QtObject {
            property var currentPage: null
            property int depth: 0
            readonly property var held: ({ pages: [] })
            function previousPage(page) {
                var pages = held.pages
                var at = pages.indexOf(page)
                if (at < 0) {
                    throw new Error('Cannot find previousPage for argument not present in stack')
                }
                return at + 1 < pages.length ? pages[at + 1] : null
            }
            function find(func) {
                var pages = held.pages
                for (var i = 0; i < pages.length; i++) {
                    if (func(pages[i])) { return pages[i] }
                }
                return null
            }
            property string moves: ''
            function pop(page) { moves += 'pop:' + page.objectName + ';' }
            function replace(url, properties) { moves += 'replace:' + properties.chatId + ';' }
        }
        // Conversation's half of a share: `ConversationPage.addShared`.
        QtObject {
            id: openChat
            property int accountId: 1
            property int chatId: 7
            objectName: 'openChat'
            function addShared(file, text) { pageStack.moves += file + '|' + text + ';' }
        }
        function share(accountId, chatId) {
            pageStack.held.pages = [backup, openChat, chats]
            pageStack.moves = ''
            loader.item.accountId = accountId
            loader.item.openShared(chatId, 'chat', '/tmp/a.png', 'look')
            return pageStack.moves
        }
        QtObject { id: backup; objectName: 'backup'; property bool pausesQuickActions: true }
        QtObject { id: conversation; objectName: 'conversation' }
        QtObject { id: chats; objectName: 'chats' }

        // Where the window hands a tap: what the chat list was asked to do.
        Item {
            id: fakeList
            property string asked: ''
            property string shown: ''
            function quickAction(kind, accountId, chatId, sendNow) {
                asked += kind + '|' + accountId + '|' + chatId + '|' + sendNow + ';'
            }
            function showChat(accountId, chatId) { shown += accountId + '|' + chatId + ';' }
        }

        Loader { id: loader }
        property var cover: null
        function load(url) {
            loader.setSource(url, {})
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            cover = loader.item.cover.createObject(probe, { width: 240, height: 360 })
            return cover ? 'ok' : 'no-cover'
        }
        function allowed() { return '' + cover.quickActionsAllowed }
        // Whether the cover is handed the window's call, which it shows
        // while one is up.
        function callWired() {
            var kids = loader.item.data
            for (var i = 0; i < kids.length; i++) {
                if (kids[i].objectName === 'callCenter') {
                    return '' + (cover.call !== null && cover.call === kids[i].call)
                }
            }
            return 'no-call-center'
        }
        function taps() {
            var kids = loader.item.data
            for (var i = 0; i < kids.length; i++) {
                if (kids[i].objectName === 'notifierTaps') { return kids[i].item }
            }
            return null
        }
        // Lipstick's call for a tapped chat notification.
        function notificationTap(accountId, chatId) {
            var adaptor = taps()
            if (!adaptor) { return 'no-taps' }
            adaptor.openChat(accountId, chatId)
            return fakeList.shown
        }
        // Same, for a notification an older version posted: chat id only.
        function oldNotificationTap(chatId) {
            var adaptor = taps()
            if (!adaptor) { return 'no-taps' }
            fakeList.shown = ''
            adaptor.showChat(chatId)
            return fakeList.shown
        }
        /// Bus names taken, each with the object paths already there.
        function busClaims() { return StubBus.claims.join(';') }
        function land(there) {
            loader.item.chatList = there === 'true' ? fakeList : null
            return 'ok'
        }
        function count(n) { Settings.quickActionCount = n; return 'ok' }
        function set(side, kind, account, chat) {
            var prefix = side === 'right' ? 'quickActionRight' : 'quickActionLeft'
            Settings[prefix] = kind
            Settings[prefix + 'Account'] = account
            Settings[prefix + 'Chat'] = chat
            return 'ok'
        }
        function sendNow(side, on) {
            Settings[side === 'right' ? 'quickActionRightSendNow'
                                      : 'quickActionLeftSendNow'] = on === 'true'
            return 'ok'
        }
        function tap(side) {
            loader.item.quickAction(side)
            return fakeList.asked
        }
        // A tap on the cover itself, which the window is listening to.
        function tapCover(side) {
            cover.quickAction(side)
            return fakeList.asked
        }
        // What is on the stack, top first, by name; `leaving` is popped
        // page still current, as Silica has it mid-pop.
        function stack(names, leaving) {
            var byName = { backup: backup, conversation: conversation, chats: chats }
            var list = names.length > 0 ? names.split(',') : []
            var pages = list.map(function (name) { return byName[name] })
            pageStack.held.pages = pages
            pageStack.depth = pages.length
            var current = leaving ? byName[leaving] : (pages.length > 0 ? pages[0] : null)
            // `var` signals on every write; Silica's only when page changes.
            if (pageStack.currentPage !== current) { pageStack.currentPage = current }
            return '' + loader.item.quickActionsPaused + '|' + cover.quickActionsAllowed
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn the_window_offers_quick_actions_when_it_can_take_them_and_passes_them_on() {
    let temp = std::env::temp_dir().join(format!("piirit-qml-quick-window-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // `EnterKey` has no stub; see common::qml_tree_without_enter_key.
    let tree = common::qml_tree_without_enter_key();

    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }

    piirit_shim::register_qml_types();
    common::register_cover_enum();
    common::register_dbus_enum();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    // Real one handed in by main.rs; window starts core with it.
    engine.set_property(
        "rpcServerPath".into(),
        QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    engine.load_data(QByteArray::from(
        probe_qml(&tree.join("components")).as_str(),
    ));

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
    macro_rules! set {
        ($side:expr, $kind:expr, $account:expr, $chat:expr) => {
            call!(
                "set",
                QString::from($side),
                QString::from($kind),
                $account,
                $chat
            )
        };
    }

    let root = format!("file://{}", tree.join("piirit.qml").display());

    let mut plan = common::Plan::default();

    // SAFETY: callbacks run only inside `exec()` on this thread.
    plan.after(1, move || unsafe {
        record!("room-for-two", call!("count", 2));
        record!("set-left", set!("left", "search", 0, 0));
        record!("set-right", set!("right", "chat", 2, 7));
        record!("load", call!("load", QString::from(root.clone())));
        record!("call-wired", call!("callWired"));
    });
    // Share target loads in background; bus name waits for it.
    plan.until(1, 30, move |last| unsafe {
        let claims = call!("busClaims");
        if claims.is_empty() && !last {
            return false;
        }
        record!("bus-claims", claims);
        true
    });
    // SAFETY: as above.
    plan.after(0, move || unsafe {
        // Nothing to land on yet: phone still on way to profile.
        record!("no-list", call!("allowed"));
        record!("no-list-tap", call!("tap", QString::from("left")));
        record!("no-list-notification", call!("notificationTap", 2, 7));

        record!("land", call!("land", QString::from("true")));
        record!("listed", call!("allowed"));
        record!("tap-left", call!("tap", QString::from("left")));
        record!("tap-right", call!("tap", QString::from("right")));
        record!("tap-cover", call!("tapCover", QString::from("left")));
        record!("notification-tap", call!("notificationTap", 2, 7));
        record!("old-notification-tap", call!("oldNotificationTap", 7));

        // Room for one: right one not there to tap.
        record!("room-for-one", call!("count", 1));
        record!("tap-held", call!("tap", QString::from("right")));
        record!("back-to-two", call!("count", 2));

        record!("share-open", call!("share", 1, 7));
        record!("share-other", call!("share", 1, 8));
        record!("share-profile", call!("share", 2, 7));

        // Unknown kind: goes nowhere.
        record!("set-odd", set!("left", "teapot", 0, 0));
        record!("tap-odd", call!("tap", QString::from("left")));

        // Camera action handed over with whether it sends at once;
        // other side's setting is not this side's.
        record!("set-camera", set!("left", "selfie-video", 0, 0));
        record!("tap-camera", call!("tap", QString::from("left")));
        record!(
            "send-now",
            call!("sendNow", QString::from("left"), QString::from("true"))
        );
        record!("tap-camera-now", call!("tap", QString::from("left")));
        record!("set-right-camera", set!("right", "photo", 0, 0));
        record!("tap-right-not-now", call!("tap", QString::from("right")));

        // Stack decides, wherever the pausing page is.
        record!(
            "plain",
            call!(
                "stack",
                QString::from("conversation,chats"),
                QString::from("")
            )
        );
        record!(
            "paused-top",
            call!("stack", QString::from("backup,chats"), QString::from(""))
        );
        record!(
            "paused-below",
            call!(
                "stack",
                QString::from("conversation,backup,chats"),
                QString::from("")
            )
        );
        record!(
            "resumed",
            call!("stack", QString::from("chats"), QString::from(""))
        );
        // Back swipe off backup: mid-pop, backup still current but off stack.
        record!(
            "paused-again",
            call!("stack", QString::from("backup,chats"), QString::from(""))
        );
        record!(
            "popping",
            call!("stack", QString::from("chats"), QString::from("backup"))
        );

        // List going takes actions with it.
        record!("unland", call!("land", QString::from("false")));
        record!("unlisted", call!("allowed"));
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

    assert_eq!(
        value("load"),
        "ok",
        "the window or its cover did not load. {context}"
    );
    assert_eq!(
        value("call-wired"),
        "true",
        "the cover is not handed the window's call. {context}"
    );
    // Share sheet that started app calls `/share/files` once name is owned (#373).
    assert_eq!(
        value("bus-claims"),
        "piirit.piirit with /,/call,/share/files,/share/text",
        "the window took its bus name before the share target's objects \
         were on the bus, or took it twice. {context}"
    );
    assert_eq!(
        value("no-list"),
        "false",
        "the cover offers quick actions with no chat list to land on. {context}"
    );
    assert_eq!(
        value("no-list-tap"),
        "",
        "a tap with no chat list went somewhere. {context}"
    );
    assert_eq!(
        value("listed"),
        "true",
        "the cover offers no quick actions with a chat list there. {context}"
    );
    assert_eq!(
        value("no-list-notification"),
        "",
        "a notification tap with no chat list went somewhere. {context}"
    );
    assert_eq!(
        value("notification-tap"),
        "2|7;",
        "a notification tap is not handed to the window's chat list with its profile. {context}"
    );
    assert_eq!(
        value("old-notification-tap"),
        "0|7;",
        "a tap on an older version's notification, which names no profile, went nowhere. \
         {context}"
    );
    assert_eq!(
        value("tap-left"),
        "search|0|0|false;",
        "the left action is not handed to the chat list. {context}"
    );
    assert_eq!(
        value("tap-right"),
        "search|0|0|false;chat|2|7|false;",
        "a chat's action is not handed over with its profile and chat. \
         {context}"
    );
    assert_eq!(
        value("tap-cover"),
        "search|0|0|false;chat|2|7|false;search|0|0|false;",
        "the window does not act on a tap on the cover. {context}"
    );
    assert_eq!(
        value("tap-held"),
        "search|0|0|false;chat|2|7|false;search|0|0|false;",
        "the right action was handed on with room for one. {context}"
    );
    assert_eq!(
        value("tap-odd"),
        "search|0|0|false;chat|2|7|false;search|0|0|false;",
        "an action of a kind this version does not know was handed on. \
         {context}"
    );
    let before_camera = "search|0|0|false;chat|2|7|false;search|0|0|false;";
    assert_eq!(
        value("tap-camera"),
        format!("{before_camera}selfie-video|0|0|false;"),
        "a camera's action is not handed to the chat list, or sends at once \
         without being asked to. {context}"
    );
    assert_eq!(
        value("tap-camera-now"),
        format!("{before_camera}selfie-video|0|0|false;selfie-video|0|0|true;"),
        "a camera's action set to send at once is not handed over so. {context}"
    );
    assert_eq!(
        value("tap-right-not-now"),
        format!("{before_camera}selfie-video|0|0|false;selfie-video|0|0|true;photo|0|0|false;"),
        "one side's send-at-once reached the other side's action. {context}"
    );
    assert_eq!(
        (
            value("share-open"),
            value("share-other"),
            value("share-profile")
        ),
        (
            "/tmp/a.png|look;pop:openChat;".to_string(),
            "replace:8;".to_string(),
            "replace:7;".to_string()
        ),
        "a share into the chat that is open below did not go to its page, or one into another \
         chat did. {context}"
    );
    assert_eq!(
        value("plain"),
        "false|true",
        "an ordinary stack pauses the quick actions. {context}"
    );
    assert_eq!(
        value("paused-top"),
        "true|false",
        "a page that pauses the quick actions does not, on top. {context}"
    );
    assert_eq!(
        value("paused-below"),
        "true|false",
        "a page that pauses the quick actions does not, under another. \
         {context}"
    );
    assert_eq!(
        value("resumed"),
        "false|true",
        "the quick actions do not come back once the page has gone. {context}"
    );
    assert_eq!(
        value("paused-again"),
        "true|false",
        "a pausing page on top does not pause the quick actions. {context}"
    );
    assert_eq!(
        value("popping"),
        "false|true",
        "mid back swipe, the window looked for the leaving page in the stack \
         and stuck. {context}"
    );
    assert_eq!(
        value("unlisted"),
        "false",
        "the cover still offers quick actions once the chat list has gone. \
         {context}"
    );
}
