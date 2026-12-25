//! Reader at newest message keeps it in view when keyboard, bar or error text takes room, and is
//! followed however they got there.

// Qt harness: see qml_conversation_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Real list over plain rows. `phase` walks on conditions; `said` is what test reads.
const LIST_QML: &str = r"
    import QtQuick 2.0
    Item {
        id: probe
        width: 540
        height: 960
        ListModel { id: rows }
        property int keyboard: 0
        Loader { id: loader; width: parent.width; height: parent.height - probe.keyboard }
        property string script: ''
        property string said: ''
        property bool done: false
        function load(url, script) {
            for (var i = 1; i <= 60; i++) { append(i) }
            probe.script = script
            loader.setSource(url, { model: rows, messageCount: rows.count })
            loader.item.messageCount = Qt.binding(function() { return rows.count })
        }
        function append(i) {
            rows.append({ message_id: i, text: 'message ' + i, is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000000 + i, day_number: 19675, sender_name: 'Ada',
                sender_color: '#00875a', quote_text: '', quote_author: '', file_path: '',
                file_name: '', view_type: 'Text', image_width: 0, image_height: 0 })
        }
        function hidden() {
            var list = loader.item
            return Math.round(list.contentHeight + list.originY - list.contentY - list.height)
        }
        function note(label) {
            said += label + ': hidden ' + hidden() + ', following ' + loader.item.following + '; '
        }
        // Reader drags up into history and lets go.
        function scrollUp() {
            var list = loader.item
            list.movementStarted()
            list.positionViewAtBeginning()
            list.movementEnded()
        }
        // Silica's arrow: animates `contentY`, no drag, so no `movementEnded`.
        NumberAnimation {
            id: arrow
            target: loader.item; property: 'contentY'; duration: 300
            onStopped: probe.phase = 'arrived'
        }
        function takeArrow(to) { arrow.to = to; arrow.start(); probe.phase = 'arrow' }
        function end() {
            var list = loader.item
            return list.originY + list.contentHeight - list.height
        }
        property string phase: 'opening'
        property int ticks: 0
        function next(phase) { probe.phase = phase; probe.ticks = 0 }
        Timer {
            interval: 300; running: loader.status === Loader.Ready && !probe.done; repeat: true
            onTriggered: { probe.ticks++; probe[probe.script]() }
        }

        function keyboardUp() {
            if (phase === 'opening' && ticks === 3) {
                note('open'); probe.keyboard = 400; next('up')
            } else if (phase === 'up' && ticks === 2) {
                note('up'); probe.keyboard = 0; next('down')
            } else if (phase === 'down' && ticks === 2) {
                note('down'); scrollUp(); probe.keyboard = 400; next('history')
            } else if (phase === 'history' && ticks === 2) {
                // Reader in history: view stays.
                said += 'history: moved ' + Math.round(loader.item.contentY - loader.item.originY)
                done = true
            }
        }
        function quote() {
            if (phase === 'opening' && ticks === 3) {
                loader.item.holdAt(rows.count - 2)
                said += 'held: following ' + loader.item.following + '; '
                next('held')
            } else if (phase === 'held' && loader.item.pendingRow < 0) {
                note('released'); append(61); next('arrival')
            } else if (phase === 'arrival' && ticks === 2) {
                note('arrival'); done = true
            }
        }
        function quoteThenMenu() {
            if (phase === 'opening' && ticks === 3) {
                loader.item.holdAt(rows.count - 2)
                // Long press before hold ran out.
                var row = loader.item.itemOf(rows.count - 1)
                row.openMenu(); row.closeMenu()
                next('menu')
            } else if (phase === 'menu' && ticks === 2) {
                note('menu'); done = true
            }
        }
        /// Content before arrival: grows once its row is laid out.
        property real before: 0
        // Next step once this holds; `ticks` end the wait if it never does.
        function once(there) { return there || ticks === 20 }
        function arrowDown() { arrowBy(function () { takeArrow(end()) }) }
        // Slow phone: long way in two frames, view near newest only with the last.
        function arrowInTwoFrames() {
            arrowBy(function () { loader.item.contentY = end() / 2; next('halfway') })
            if (phase === 'halfway' && ticks === 1) {
                loader.item.contentY = end(); next('arrived')
            }
        }
        function arrowBy(move) {
            if (phase === 'opening' && once(loader.item.reachedEnd && hidden() === 0)) {
                scrollUp(); move()
            } else if (phase === 'arrived') {
                next('rest')
            } else if (phase === 'rest' && once(loader.item.following)) {
                said += 'arrow: following ' + loader.item.following + '; '
                probe.before = loader.item.contentHeight
                append(61); next('arrival')
            } else if (phase === 'arrival'
                       && once(loader.item.contentHeight > probe.before && hidden() === 0)) {
                note('arrival'); done = true
            }
        }
        function arrowMidway() {
            if (phase === 'opening' && ticks === 3) {
                scrollUp(); takeArrow(end() - 1500)
            } else if (phase === 'arrived') {
                next('rest')
            } else if (phase === 'rest' && ticks === 2) {
                said += 'midway: following ' + loader.item.following
                done = true
            }
        }
        function verdict() { return done ? said : '' }
    }
";

fn list(script: &'static str) -> String {
    // SAFETY: single-threaded; set before Qt starts.
    unsafe { std::env::set_var("QT_QPA_PLATFORM", "offscreen") };
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(LIST_QML));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut plan = common::Plan::default();
    plan.after(0, move || unsafe {
        let url = QString::from(common::component_url("ConversationList.qml"));
        (*engine_ptr).invoke_method("load".into(), &[url.into(), QString::from(script).into()]);
    });
    let seen = verdict(&mut plan, engine_ptr);
    plan.run();
    engine.exec();
    let said = seen.borrow().clone();
    said
}

/// Last step: what probe says once it is done.
fn verdict(
    plan: &mut common::Plan,
    engine_ptr: *mut QmlEngine,
) -> std::rc::Rc<std::cell::RefCell<String>> {
    let seen: std::rc::Rc<std::cell::RefCell<String>> = std::rc::Rc::default();
    let said = seen.clone();
    plan.until(1, 40, move |last| unsafe {
        let answer = (*engine_ptr).invoke_method("verdict".into(), &[]);
        *said.borrow_mut() = QString::from_qvariant(answer)
            .map(|value| value.to_string())
            .unwrap_or_default();
        let done = !said.borrow().is_empty() || last;
        if done {
            (*engine_ptr).quit();
        }
        done
    });
    seen
}

#[test]
fn the_newest_message_stays_in_view_when_the_keyboard_comes_up() {
    assert_eq!(
        list("keyboardUp"),
        "open: hidden 0, following true; up: hidden 0, following true; \
         down: hidden 0, following true; history: moved 0",
        "the newest messages slid under the keyboard, or a reader in history was moved"
    );
}

#[test]
fn a_tap_on_a_quote_near_the_end_does_not_stop_following() {
    assert_eq!(
        list("quote"),
        "held: following false; released: hidden 0, following true; \
         arrival: hidden 0, following true; ",
        "after the hold the reader is at the newest message, and the next one stays out of view"
    );
}

#[test]
fn a_menu_opened_during_the_hold_does_not_stop_following() {
    assert_eq!(
        list("quoteThenMenu"),
        "menu: hidden 0, following true; ",
        "the menu ended the hold and nothing switched following on again"
    );
}

#[test]
fn silicas_arrow_down_to_the_newest_message_follows_again() {
    for script in ["arrowDown", "arrowInTwoFrames"] {
        assert_eq!(
            list(script),
            "arrow: following true; arrival: hidden 0, following true; ",
            "{script}: the arrow led to the newest message, and the next one stays out of view"
        );
    }
}

#[test]
fn a_view_that_comes_to_rest_in_history_does_not_follow() {
    assert_eq!(list("arrowMidway"), "midway: following false");
}

/// Real page around the list.
const PAGE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        width: 540
        height: 960
        property QtObject pageStack: QtObject {
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        Loader { id: loader; anchors.fill: parent }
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
        property string said: ''
        property bool done: false
        property int ticks: 0
        property string script: ''
        function load(url, script) {
            probe.script = script
            loader.setSource(url, { accountId: 1, chatId: 1, chatName: 'chat 1',
                                    width: 540, height: 960, status: PageStatus.Active })
        }
        function hidden() {
            var list = findIn(loader.item, 'messageList')
            return Math.round(list.contentHeight + list.originY - list.contentY - list.height)
        }
        Timer {
            interval: 300; repeat: true
            running: loader.item && findIn(loader.item, 'messageList').count > 30 && !probe.done
            onTriggered: {
                probe.ticks++
                probe[probe.script]()
            }
        }
        function errorShown() {
            if (probe.ticks === 3) {
                said = 'open: ' + hidden()
                loader.item.errorMessage = 'Lost the connection to the Delta Chat core.'
            } else if (probe.ticks === 5) {
                var banner = findIn(loader.item, 'errorBanner')
                said += ', error: ' + hidden() + ', shown ' + (banner.height > 0)
                done = true
            }
        }
        // As a hold that ran out near the end.
        function arrive() {
            if (probe.ticks === 3) {
                findIn(loader.item, 'messageList').arrivedAtNewest()
                said = 'arrived'
            } else if (probe.ticks === 5) {
                done = true
            }
        }
        function verdict() { return done ? said : '' }
    }
";

#[test]
fn error_text_over_the_field_does_not_hide_the_newest_message() {
    let (said, _) = page("errorShown");
    assert_eq!(said, "open: 0, error: 0, shown true");
}

#[test]
fn a_chat_out_of_sight_at_its_newest_message_is_not_marked_read() {
    // Headless app is never in front, as minimised.
    let (said, calls) = page("arrive");
    assert_eq!(said, "arrived");
    assert!(
        !calls.iter().any(|(name, _)| name == "markseen_msgs"),
        "the sender got a read receipt while nobody was looking"
    );
}

/// What probe says of real page after `script`; journal.
fn page(script: &'static str) -> (String, Vec<(String, serde_json::Value)>) {
    let temp = common::temp_tree(&format!("newest-in-view-{script}"));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "40");
    }
    let tree = common::qml_tree_without_enter_key();
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PAGE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut plan = common::Plan::default();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
    plan.after(1, move || unsafe {
        (*engine_ptr).invoke_method(
            "load".into(),
            &[QString::from(url).into(), QString::from(script).into()],
        );
    });
    let seen = verdict(&mut plan, engine_ptr);
    plan.run();
    engine.exec();
    let said = seen.borrow().clone();
    (said, common::calls(&journal))
}
