//! Window's half of cover quick actions: whether cover may offer them, and where a tap goes.
//!
//! Not before a chat list exists, nor while a page that must not be jumped away from is up
//! (backup, restore, code shown or read), anywhere in stack. Tap is read against settings
//! and handed to chat list with what it needs (camera action: whether that side sends at
//! once). Unknown kind: goes nowhere. Notification tap: window's adaptor hands chat to list.
//! Bus name taken only once share target's objects are up (share sheet starts app, #373).

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Window, loaded as `qml_last_profile` loads it, components dir imported for settings.
fn probe_qml(components: &std::path::Path) -> String {
    PROBE_QML.replace("__COMPONENTS__", &components.display().to_string())
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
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
            property string pushed: ''
            property bool busy: false
            function push(url) {
                pushed += ('' + url).split('/').pop().replace('.qml', '') + ';'
                return null
            }
            function find(func) {
                var pages = held.pages
                for (var i = 0; i < pages.length; i++) {
                    if (func(pages[i])) { return pages[i] }
                }
                return null
            }
        }
        QtObject { id: backup; objectName: 'backup'; property bool pausesQuickActions: true }
        QtObject {
            id: conversation
            objectName: 'conversation'
            property bool needsQuiet: false
        }
        function recording(on) { conversation.needsQuiet = on === 'true'; return 'ok' }
        QtObject { id: chats; objectName: 'chats' }
        QtObject { id: camera; property bool takesCamera: true }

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
        function part(name) {
            var kids = loader.item.data
            for (var i = 0; i < kids.length; i++) {
                if (kids[i].objectName === name) { return kids[i] }
            }
            return null
        }
        // Parts of the call handed to each other.
        function stageWired() {
            var stage = part('callStage')
            return '' + (stage.center === part('callCenter') && stage.stack === pageStack
                         && stage.below[0] === pageStack
                         && stage.below[1] === loader.item.indicatorParentItem)
        }
        function ring() {
            part('callCenter').call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: 90, chat_id: 1, place_call_info: 'v=0', has_video: false
            }))
            return callSays()
        }
        function cameraOn() {
            part('callCenter').call.set_camera(true)
            return '' + loader.item.cameraFree
        }
        function answer() { part('callCenter').call.answer(); return callSays() }
        function hangUp() { part('callCenter').call.hang_up(); return callSays() }
        // Share taken; what its turn brought up, call page left aside.
        function share(words) { loader.item.shareInto('', words); return pickers() }
        function pickers() {
            return pageStack.pushed.split(';').filter(function (one) { return one === 'ChatPickerPage' })
                    .length + (loader.item.shareWaiting ? ' waits' : '')
                    + (part('shareLater').running ? ' soon' : '')
        }
        function turn(moving) {
            pageStack.busy = moving
            part('shareLater').triggered()
            pageStack.busy = false
            return pickers()
        }
        // Call page still there after the call, then gone.
        Item { id: callPage; property int status: PageStatus.Active }
        function callPageUp(on) { part('callCenter').page = on ? callPage : null; return turn(false) }
        function profile() { loader.item.accountId = 1; return 'ok' }
        // Line whole, over a notch of 60.
        function covers() {
            Screen.topCutout = Qt.rect(0, 0, 100, 60)
            part('callStage').lineTime = 0
            part('callStage').lineShare = 1
            return '' + loader.item.callLineCovers
        }
        function callSays() {
            var window = loader.item
            return (window.quiet ? 'quiet ' : '') + (window.callBusy ? 'busy ' : '')
                    + (window.callRinging ? 'ringing ' : '')
                    + (part('callCenter').cameraLent ? 'lent ' : '') + playing()
                    + ' said ' + part('noSound').shown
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
        // Voice message started in a chat; is it still there?
        function play() {
            loader.item.sounds.toggle(1, 7, '/tmp/voice.aac', fakeList)
            return playing()
        }
        function playing() { return '' + (loader.item.sounds.key !== '') }
        // What is on the stack, top first, by name; `leaving` is popped
        // page still current, as Silica has it mid-pop.
        function stack(names, leaving) {
            var byName = { camera: camera, backup: backup, conversation: conversation, chats: chats }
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

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));

    piirit_shim::register_qml_types();
    common::register_cover_enum();
    common::register_dbus_enum();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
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
    macro_rules! record {
        ($label:expr, $value:expr) => {
            steps_handle.push(($label, $value))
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

    plan.after(1, move || {
        record!("room-for-two", call!("count", 2));
        record!("set-left", set!("left", "search", 0, 0));
        record!("set-right", set!("right", "chat", 2, 7));
        record!("load", call!("load", QString::from(root.clone())));
        record!("call-wired", call!("callWired"));
    });
    // Share target loads in background; bus name waits for it.
    plan.until(1, 30, move |last| {
        let claims = call!("busClaims");
        if claims.is_empty() && !last {
            return false;
        }
        record!("bus-claims", claims);
        true
    });
    plan.after(0, move || {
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
        record!("play", call!("play"));
        call!("recording", QString::from("true"));
        record!("play-recording", call!("playing"));
        record!("play-while-recording", call!("play"));
        call!("recording", QString::from("false"));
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
        // Shared into over the QR page, say.
        record!("play-over-paused", call!("play"));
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

        // Call: no sound of ours till it is over, wherever its page is.
        record!("stage-wired", call!("stageWired"));
        call!("stack", QString::from("chats"), QString::from(""));
        record!("play-before-call", call!("play"));
        record!("call-rings", call!("ring"));
        record!("call-answered", call!("answer"));
        call!("stack", QString::from("camera,chats"), QString::from(""));
        record!("call-camera", call!("callSays"));
        record!("call-camera-free", call!("cameraOn"));
        call!("stack", QString::from("chats"), QString::from(""));
        call!("play");
        record!("call-play", call!("callSays"));
        record!("call-over", call!("hangUp"));

        // Share while a call rings: after its answer, or once declined and its page gone.
        call!("profile");
        call!("ring");
        record!("share-ringing", call!("share", QString::from("a link")));
        call!("answer");
        record!("share-answered", call!("pickers"));
        record!("share-moving", call!("turn", true));
        record!("share-asked", call!("turn", false));
        record!("share-in-call", call!("share", QString::from("another")));
        call!("hangUp");
        call!("ring");
        call!("share", QString::from("a third"));
        call!("hangUp");
        record!("share-declined", call!("callPageUp", true));
        record!("share-after", call!("callPageUp", false));
        record!("line-covers", call!("covers"));

        // List going takes actions with it.
        record!("unland", call!("land", QString::from("false")));
        record!("unlisted", call!("allowed"));
        engine_handle.quit();
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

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
    for (label, said) in [
        ("stage-wired", "true"),
        ("play-before-call", "true"),
        ("call-rings", "quiet busy ringing false said 0"),
        ("call-answered", "quiet busy false said 0"),
        ("call-camera", "quiet busy lent false said 0"),
        ("call-camera-free", "false"),
        ("call-play", "quiet busy lent false said 1"),
        ("call-over", "lent false said 1"),
        ("share-ringing", "0 waits"),
        ("share-answered", "0 waits soon"),
        ("share-moving", "0 waits soon"),
        ("share-asked", "1"),
        ("share-in-call", "2"),
        ("share-declined", "2 waits soon"),
        ("share-after", "3"),
        ("line-covers", "60"),
    ] {
        assert_eq!(value(label), said, "{label}. {context}");
    }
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
        ["play", "play-recording", "play-while-recording"].map(value),
        ["true", "false", "false"],
        "a voice message plays on into a recording or a call. {context}"
    );
    assert_eq!(
        value("play-over-paused"),
        "true",
        "no voice message plays in a chat over the QR page. {context}"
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
