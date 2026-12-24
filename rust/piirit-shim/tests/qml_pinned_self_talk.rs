//! "Saved messages": pinning asks nothing, as reference clients: nobody else in chat to pin for.
//! Row menu's Pin goes straight to core. Asking first elsewhere: `qml_pinned_messages`.
//!
//! Also: bar coming or going resizes view; one at newest stays at newest.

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

        // How far view's lower edge is from chat's end.
        function endGap(list) {
            return Math.round(list.contentHeight + list.originY - list.contentY - list.height)
        }

        property string phase: 'start'
        property var steps: ({})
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
                    if (!menuOf('message 30')) { return }
                    note('self-talk', messages.is_self_talk)
                    note('offer', offer('message 30'))
                    pickPin('message 30')
                    phase = 'pinned'
                } else if (phase === 'pinned') {
                    if (bar().indexOf('message 30') < 0) { return }
                    note('pinned-bar', bar())
                    note('asked', pageStack.log)
                    phase = 'settled'
                } else if (phase === 'settled') {
                    // Bar coming and going without an arrival, as when chat opens with a pin.
                    if (endGap(list) !== 0) { return }
                    note('with-bar', list.height)
                    strip.count = 0
                    phase = 'hidden'
                } else if (phase === 'hidden') {
                    if (endGap(list) !== 0) { return }
                    note('without-bar', list.height)
                    strip.count = 1
                    phase = 'reshown'
                } else if (phase === 'reshown') {
                    if (endGap(list) !== 0) { return }
                    note('reshown', list.height)
                    page.attach('/tmp/a file.pdf')
                    phase = 'attached'
                } else if (phase === 'attached') {
                    if (endGap(list) !== 0) { return }
                    note('attached', list.height)
                    phase = 'done'
                }
            }
        }
    }
";

#[test]
fn saved_messages_pin_without_a_question() {
    let temp = common::temp_tree("qml-pinned-self");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();

    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "30");
        std::env::set_var("PIIRIT_FAKE_SELF_TALK", "1");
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
    assert_eq!(
        step("self-talk"),
        "true",
        "the chat is not the reader's own, so this run says nothing about it. {context}"
    );
    assert_eq!(
        step("offer"),
        "pinItem",
        "a saved message does not offer Pin. {context}"
    );
    assert_eq!(
        step("pinned-bar"),
        "true:true:message 30:",
        "the saved message, pinned, is not on the bar. {context}"
    );
    assert_eq!(
        step("asked"),
        "",
        "pinning a saved message asked about everyone in a chat of one. {context}"
    );
    // View at newest each time (probe waits on it): bar or file card taking room must not push newest under
    // the edge. Heights show room was taken at all.
    let height = |label: &str| step(label).parse::<f64>().unwrap_or(0.0);
    assert!(
        height("with-bar") > 0.0
            && height("without-bar") > height("with-bar")
            && height("reshown") < height("without-bar")
            && (1.0..height("reshown")).contains(&height("attached")),
        "a bar or a picked file's card takes no room, so this run says nothing about the view \
         keeping its place. {context}"
    );
    let pins: Vec<String> = common::calls(&journal)
        .iter()
        .filter(|(method, _)| method == "set_pinned_message_state")
        .map(|(_, params)| params.to_string())
        .collect();
    assert_eq!(pins, ["[1,30,true]"], "the pin did not reach the core once");
}
