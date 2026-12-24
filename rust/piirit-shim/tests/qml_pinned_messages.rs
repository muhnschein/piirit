//! Pinned messages on real conversation page, fake core: row menu pins and unpins after the
//! question, bar over messages shows pinned one, tap on bar goes to it and moves bar on, other
//! end's pin reaches bar. As reference clients.
//!
//! Page loaded from QML tree copy with `EnterKey` taken out; see
//! `common::qml_tree_without_enter_key`. Stub Silica has no layout: where bar sits is unproven.

// Qt harness: see qml_chat_info_attached.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Piirit 1.0
    Item {
        // Dialog a push answers with, as Silica: new one each time; test accepts latest.
        Component {
            id: dialog
            QtObject { signal accepted() }
        }
        property QtObject question: null
        // Silica's `pageStack`, recorded not performed.
        property QtObject pageStack: QtObject {
            property string log: ''
            function push(page, properties) {
                log += ('' + page).split('/').pop() + '(pinning=' + properties.pinning + ')|'
                question = dialog.createObject(null)
                return question
            }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, {
                accountId: 1,
                chatId: 1,
                chatName: 'chat 1',
                status: PageStatus.Activating
            })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.status = PageStatus.Active
            return 'ok'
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
        function findAll(node, name, out) {
            if (!node) { return out }
            if (node.objectName === name) { out.push(node) }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                findAll(kids[i], name, out)
            }
            if (node.contentItem && node.contentItem !== node) {
                findAll(node.contentItem, name, out)
            }
            return out
        }
        // Built message showing `text`; null while unfetched or off screen.
        function bubble(text) {
            var found = findAll(loader.item, 'messageDelegate', [])
            for (var i = 0; i < found.length; i++) {
                if (found[i].messageText === text) { return found[i] }
            }
            return null
        }
        // Row's menu; row known by its bubble.
        function menuOf(text) {
            var rows = findAll(loader.item, 'messageRow', [])
            for (var i = 0; i < rows.length; i++) {
                var shown = findIn(rows[i], 'messageDelegate')
                if (shown && shown.messageText === text) {
                    return rows[i].menu
                }
            }
            return null
        }
        function pickPin(text) {
            var menu = menuOf(text)
            menu.tap(findIn(menu, 'pinItem') || findIn(menu, 'unpinItem'))
        }
        function offer(text) {
            var menu = menuOf(text)
            var names = ['pinItem', 'unpinItem']
            return names.filter(function(name) { return findIn(menu, name) !== null }).join()
        }
        function bar() {
            var strip = findIn(loader.item, 'pinnedBar')
            if (!strip) { return 'missing:pinnedBar' }
            var place = findIn(strip, 'pinnedPlace')
            return strip.shown + ':' + (strip.height > 0) + ':'
                   + findIn(strip, 'pinnedLabel').text + ':' + (place.visible ? place.text : '')
        }

        property string phase: 'start'
        property var steps: ({})
        /// What other end does next (`pin ID`, `unpin ID`); test drops it for fake core.
        property string wanted: ''
        function wants() { var asked = wanted; wanted = ''; return asked }
        function note(label, value) { steps[label] = '' + value }
        function isFinished() { return '' + (phase === 'done') }
        function stepsJson() { steps.phase = phase; return JSON.stringify(steps) }

        Timer {
            interval: 100; running: true; repeat: true
            onTriggered: {
                var page = loader.item
                var messages = page ? findIn(page, 'messages') : null
                if (!messages || !messages.loaded) { return }
                var list = findIn(page, 'messageList')
                var strip = findIn(page, 'pinnedBar')
                if (phase === 'start') {
                    if (!menuOf('message 120')) { return }
                    note('bar-at-open', bar())
                    note('offer', offer('message 120'))
                    note('can-edit', list.canEdit)
                    note('oldest-built-at-open', bubble('message 1') !== null)
                    pickPin('message 120')
                    phase = 'asked'
                } else if (phase === 'asked') {
                    // Nothing pinned before the answer.
                    note('asked', pageStack.log)
                    note('asked-bar', bar())
                    question.accepted()
                    phase = 'pinned'
                } else if (phase === 'pinned') {
                    var newest = bubble('message 120')
                    if (!strip.shown || !newest || !newest.isPinned
                            || !menuOf('You pinned a message.')) { return }
                    note('pinned-bar', bar())
                    note('pinned-footer',
                         findIn(newest, 'footerLabel').text.indexOf('📌') === 0)
                    note('pinned-offer', offer('message 120'))
                    note('notice-offer', offer('You pinned a message.'))
                    // Other end pins the oldest, an unfetched row far up.
                    wanted = 'pin 1'
                    phase = 'peer'
                } else if (phase === 'peer') {
                    if (bar().indexOf('1/2') < 0) { return }
                    note('peer-bar', bar())
                    strip.clicked()
                    phase = 'jumped'
                } else if (phase === 'jumped') {
                    var oldest = bubble('message 1')
                    if (!oldest || !oldest.isFound || bar().indexOf('2/2') < 0) { return }
                    note('jumped-lit', oldest.isFound)
                    note('jumped-following', list.stickToBottom)
                    note('jumped-bar', bar())
                    // Unpin the newest from its menu; back at it first, as reader would be.
                    strip.clicked()
                    phase = 'back'
                } else if (phase === 'back') {
                    var again = bubble('message 120')
                    // Row is lit at once, bar's text comes from core.
                    if (!again || !again.isFound || !menuOf('message 120')
                            || bar().indexOf('1/2') < 0) { return }
                    note('back-bar', bar())
                    pageStack.log = ''
                    pickPin('message 120')
                    note('unpin-asked', pageStack.log)
                    question.accepted()
                    phase = 'unpinned'
                } else if (phase === 'unpinned') {
                    var freed = bubble('message 120')
                    if (!freed || freed.isPinned || bar().indexOf('/') >= 0) { return }
                    note('unpinned-bar', bar())
                    note('unpinned-offer', offer('message 120'))
                    wanted = 'unpin 1'
                    phase = 'gone'
                } else if (phase === 'gone') {
                    if (strip.shown) { return }
                    note('gone-bar', bar())
                    // Chat that takes no sends: no offer.
                    list.canPin = false
                    note('cannot-offer', offer('message 120'))
                    phase = 'done'
                }
            }
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_message_is_pinned_from_its_menu_and_the_bar_goes_to_it() {
    let temp = common::temp_tree("qml-pinned");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();
    let peer = temp.join("peer-pins");

    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        // Past first page: oldest is a placeholder until gone to.
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "120");
        std::env::set_var("PIIRIT_FAKE_PEER_PINS", &peer);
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
    let mut loaded = String::new();
    let loaded_ptr: *mut String = std::ptr::addr_of_mut!(loaded);
    let mut steps = String::new();
    let steps_ptr: *mut String = std::ptr::addr_of_mut!(steps);
    let staged = temp.join("peer-pins.new");

    let mut plan = common::Plan::default();

    let url = common::page_url_in(&tree, "ConversationPage.qml");
    plan.after(1, move || unsafe {
        *loaded_ptr = QString::from_qvariant(
            (*engine_ptr)
                .invoke_method("load".into(), &[QVariant::from(QString::from(url.clone()))]),
        )
        .map(|value| value.to_string())
        .unwrap_or_default();
    });

    plan.until(1, 60, move |last| unsafe {
        let ask = |method: &str| {
            QString::from_qvariant((*engine_ptr).invoke_method(method.into(), &[]))
                .map(|value| value.to_string())
                .unwrap_or_default()
        };
        let wanted = ask("wants");
        if !wanted.is_empty() {
            // Renamed into place: fake core never reads half a file.
            std::fs::write(&staged, wanted).expect("write the other end's pin");
            std::fs::rename(&staged, &peer).expect("drop the other end's pin");
        }
        if ask("isFinished") != "true" && !last {
            return false;
        }
        *steps_ptr = ask("stepsJson");
        (*engine_ptr).quit();
        true
    });

    plan.run();
    engine.exec();

    assert_eq!(loaded, "ok", "the conversation page did not load");
    let steps: serde_json::Value = serde_json::from_str(&steps).unwrap_or_default();
    let step = |label: &str| {
        steps
            .get(label)
            .and_then(serde_json::Value::as_str)
            .unwrap_or("<step did not run>")
            .to_string()
    };
    let context = format!("steps: {steps}");

    assert_eq!(step("phase"), "done", "the probe never finished. {context}");
    for (label, expected, complaint) in [
        (
            "bar-at-open",
            "false:false::",
            "a chat with nothing pinned shows the bar, or keeps room for it",
        ),
        (
            "offer",
            "pinItem",
            "a message in a chat one can write to does not offer Pin",
        ),
        (
            "can-edit",
            "true",
            "a chat one can write to does not offer Edit",
        ),
        (
            "oldest-built-at-open",
            "false",
            "the oldest message was built at open, so the bar's jump to it proves no older rows \
             are filled",
        ),
        (
            "asked",
            "PinMessageDialog.qml(pinning=true)|",
            "Pin did not ask first, as pinning for everyone",
        ),
        (
            "asked-bar",
            "false:false::",
            "the message was pinned before the question was answered",
        ),
        (
            "pinned-bar",
            "true:true:message 120:",
            "the pinned message is not on the bar, or one pinned message shows a place",
        ),
        (
            "pinned-footer",
            "true",
            "the pinned message's own row does not mark it",
        ),
        (
            "pinned-offer",
            "unpinItem",
            "a pinned message does not offer Unpin",
        ),
        (
            "notice-offer",
            "",
            "the core's notice offers Pin, which the core refuses",
        ),
        (
            "peer-bar",
            "true:true:message 1:1/2",
            "a message pinned by the other end is not the one the bar shows, first of two",
        ),
        (
            "jumped-lit",
            "true",
            "a tap on the bar did not fetch and light the pinned message far up the chat",
        ),
        (
            "jumped-following",
            "false",
            "the view still follows newest, so the next arrival undoes the jump",
        ),
        (
            "jumped-bar",
            "true:true:message 120:2/2",
            "after the tap the bar did not move on to the other pinned message",
        ),
        (
            "back-bar",
            "true:true:message 1:1/2",
            "a second tap did not move the bar on again",
        ),
        (
            "unpin-asked",
            "PinMessageDialog.qml(pinning=false)|",
            "Unpin did not ask first, as unpinning for everyone",
        ),
        (
            "unpinned-bar",
            "true:true:message 1:",
            "unpinning did not leave the bar on the one message still pinned",
        ),
        (
            "unpinned-offer",
            "pinItem",
            "an unpinned message does not offer Pin again",
        ),
        (
            "gone-bar",
            "false:false::",
            "the bar outlived the last pinned message, unpinned by the other end",
        ),
        (
            "cannot-offer",
            "",
            "a chat that cannot be written to offers Pin",
        ),
    ] {
        assert_eq!(step(label), expected, "{complaint}. {context}");
    }

    let pins: Vec<String> = common::calls(&journal)
        .iter()
        .filter(|(method, _)| method == "set_pinned_message_state")
        .map(|(_, params)| params.to_string())
        .collect();
    assert_eq!(
        pins,
        ["[1,120,true]", "[1,120,false]"],
        "the menu's pin and unpin did not reach the core once each"
    );
}
