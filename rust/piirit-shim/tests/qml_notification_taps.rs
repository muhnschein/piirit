//! Where a tapped notification leads when a page is open. Its own chat, open already: back to
//! that page, photo on its bar and all, at newest message (#551). Over QR code page: chat opens, page left; while
//! that page is joining a chat, tap waits till list is back (#552).
//!
//! Page stack is a stand-in destroying popped pages, as Silica does.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        // List, a page over it, one more over that.
        property QtObject pageStack: QtObject {
            property var pages: [list.item, middle.item, upper].filter(function (page) { return !!page })
            readonly property var currentPage: pages[pages.length - 1]
            property int depth: pages.length
            property string log: ''
            function push(page, properties) {
                log += 'push:' + ('' + page).split('/').pop() + ' ' + properties.chatId + '|'
                return null
            }
            function pop(target) {
                log += target === list.item ? 'pop to list|' : 'pop to chat|'
                probe.upper = null
                if (target === list.item) { back() }
            }
            function find(test) {
                for (var i = pages.length - 1; i >= 0; i--) {
                    if (test(pages[i])) { return pages[i] }
                }
                return null
            }
            function pushAttached() { return null }
            function nextPage() { return null }
        }
        property QtObject appWindow: QtObject {
            property int accountId: 1
            property Item chatList: null
            property bool callBusy: false
            property bool callRinging: false
            function showCall() { pageStack.log += 'show call|' }
            // As piirit.qml: any page up that says so.
            readonly property bool quickActionsPaused:
                pageStack.find(function (page) { return page.pausesQuickActions === true }) !== null
            function activate() {}
        }
        property var upper: null
        Item { id: picker }
        Loader { id: list }
        Loader { id: middle }
        function load(url, properties) {
            var into = list.item ? middle : list
            into.setSource(url, JSON.parse(properties))
            if (into.status !== Loader.Ready) { return 'load-failed' }
            into.item.status = PageStatus.Active
            return 'ok'
        }
        function attach(photo) { middle.item.attach(photo); return middle.item.attachmentPath }
        function cover() {
            probe.upper = picker
            middle.item.status = PageStatus.Inactive
            return 'ok'
        }
        // Back on it, its animation over.
        function land() { middle.item.status = PageStatus.Active; return 'ok' }
        function listOf(node) {
            if (!node || node.jumpToNewest !== undefined) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = listOf(kids[i])
                if (hit) { return hit }
            }
            return null
        }
        // Reader up in the history.
        function scrollUp() { listOf(middle.item).stickToBottom = false; return 'ok' }
        function up() {
            var messages = listOf(middle.item)
            return messages && !messages.stickToBottom ? 'scrolled up' : ''
        }
        function inCall(ringing) {
            appWindow.callBusy = true
            appWindow.callRinging = ringing
            return 'ok'
        }
        function join() { middle.item.joining = true; return 'ok' }
        // As piirit.qml hands a notification's tap on, and a cover action.
        function tap(chatId) { appWindow.chatList.showChat(1, chatId); return 'ok' }
        function act(chatId) { appWindow.chatList.quickAction('chat', 1, chatId); return 'ok' }
        // Reader leaves for the list.
        function back() {
            middle.setSource('', {})
            list.item.status = PageStatus.Inactive
            list.item.status = PageStatus.Active
            return 'ok'
        }
        function moves() { var log = pageStack.log; pageStack.log = ''; return log }
    }
";

type Call<'a> = &'a dyn Fn(&str, &[QVariant]) -> String;
type Step = Box<dyn Fn(Call)>;

/// `middle` over chat list, then `steps`, a second apart; answers page moves of each, and
/// whether `photo` on chat's bar is still there.
fn play(name: &str, middle: &str, photo: Option<&'static str>, steps: Vec<Step>) -> Vec<String> {
    let temp = common::temp_tree(name);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let captures = temp.join("cache/piirit/piirit/captures");
    std::fs::create_dir_all(&captures).expect("create the captures directory");
    let tree = common::qml_tree_without_enter_key();
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let engine_handle = engine.handle();
    let call = move |name: &str, args: &[QVariant]| {
        QString::from_qvariant(engine_handle.invoke_method(name.into(), args))
            .map(|text| text.to_string())
            .unwrap_or_default()
    };
    let text = |value: &str| QVariant::from(QString::from(value));

    let moves = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut plan = common::Plan::default();
    let pages = ["ChatListPage.qml", middle].map(|page| text(&common::page_url_in(&tree, page)));
    let properties = [
        text(r#"{"accountId":1}"#),
        text(r#"{"accountId":1,"chatId":2}"#),
    ];
    // As if chat's camera just took it.
    let photo = photo.map(|name| captures.join(name));
    let taken = photo.clone();
    plan.after(1, move || {
        for (page, given) in pages.iter().zip(&properties) {
            assert_eq!(call("load", &[page.clone(), given.clone()]), "ok");
        }
        if let Some(photo) = &photo {
            std::fs::write(photo, b"made here").expect("write the photo");
            let path = photo.display().to_string();
            assert_eq!(call("attach", &[text(&path)]), path, "photo not on the bar");
        }
        call("moves", &[]);
    });
    for step in steps {
        let keep = std::rc::Rc::clone(&moves);
        let photo = taken.clone();
        plan.after(1, move || step(&call));
        plan.after(1, move || {
            let lost = photo.as_ref().is_some_and(|photo| !photo.exists());
            let lost = if lost { "photo lost" } else { "" };
            keep.borrow_mut()
                .push(call("moves", &[]) + &call("up", &[]) + lost);
        });
    }
    plan.after(0, move || engine_handle.quit());
    plan.run();
    engine.exec();
    moves.take()
}

fn step(name: &'static str, args: &'static [i32]) -> Step {
    Box::new(move |call| {
        let args: Vec<QVariant> = args.iter().map(|arg| (*arg).into()).collect();
        call(name, &args);
    })
}

#[test]
fn a_tap_for_the_open_chat_keeps_what_waits_in_it() {
    let moves = play(
        "tap-open-chat",
        "ConversationPage.qml",
        Some("photo.jpg"),
        vec![
            step("scrollUp", &[]),
            step("tap", &[2]),
            // Cover's button says nothing of a message.
            Box::new(|call| {
                call("scrollUp", &[]);
                call("act", &[2.into()]);
            }),
            // Attachment picker over the chat.
            Box::new(|call| {
                call("cover", &[]);
                call("tap", &[2.into()]);
            }),
            step("land", &[]),
        ],
    );
    assert_eq!(
        moves,
        [
            "scrolled up",
            "",
            "scrolled up",
            "pop to chat|scrolled up",
            ""
        ]
    );
}

#[test]
fn a_tap_for_another_chat_opens_that_one() {
    let moves = play(
        "tap-other-chat",
        "ConversationPage.qml",
        None,
        vec![step("tap", &[1])],
    );
    assert_eq!(moves, ["pop to list|push:ConversationPage.qml 1|"]);
}

#[test]
fn a_tap_during_a_call_opens_its_chat_unless_the_call_still_rings() {
    let moves = play(
        "tap-in-call",
        "ConversationPage.qml",
        None,
        vec![
            Box::new(|call| {
                call("inCall", &[true.into()]);
                call("tap", &[1.into()]);
            }),
            Box::new(|call| {
                call("inCall", &[false.into()]);
                call("tap", &[1.into()]);
            }),
        ],
    );
    assert_eq!(
        moves,
        ["show call|", "pop to list|push:ConversationPage.qml 1|"]
    );
}

#[test]
fn a_tap_over_the_qr_code_page_opens_its_chat() {
    let moves = play("tap-on-qr", "QrPage.qml", None, vec![step("tap", &[2])]);
    assert_eq!(moves, ["pop to list|push:ConversationPage.qml 2|"]);
}

#[test]
fn a_tap_waits_while_the_qr_code_page_is_joining() {
    let moves = play(
        "tap-on-qr-joining",
        "QrPage.qml",
        None,
        vec![
            Box::new(|call| {
                call("join", &[]);
                call("tap", &[2.into()]);
                // Cover's, meant for before: dropped, as always here.
                call("act", &[1.into()]);
            }),
            step("back", &[]),
            // Once only.
            step("back", &[]),
        ],
    );
    assert_eq!(moves, ["", "push:ConversationPage.qml 2|", ""]);
}
