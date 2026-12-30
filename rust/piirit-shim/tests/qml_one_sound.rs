//! Voice message plays on when its row is scrolled away, one at a time, till its list goes.

// Qt harness: see qml_conversation_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// 80 messages, 41st and 43rd voice.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        id: probe
        width: 540
        height: 960
        property string asked: ''
        QtObject {
            id: facts
            signal known(int account_id, int message_id, string bars, int duration_ms, bool heard)
            signal gone(int account_id, int message_id)
            function look(accountId, messageId, path, sent) {
                asked += messageId + ' ' + path.split('/').pop() + ' ' + sent + ';'
                known(accountId, messageId, 'o', 0, false)
            }
            function mark_heard(accountId, messageId) {}
        }
        property bool followedUnseen: true
        property string note: ''
        // Whether position was followed in background, then not-heard marks, own message second.
        function marks() {
            note = followedUnseen + ' ' + asked + [41, 43].map(function (id) {
                return find(kidOf(row(id)), 'unheardDot').visible
            }).join()
        }
        function goesOn() { sounds.item.player.position += 5000 }
        ListModel { id: rows }
        Loader { id: sounds }
        Loader { id: loader; anchors.fill: parent }
        function open(list, player) {
            for (var i = 1; i <= 80; i++) {
                var voice = i === 41 || i === 43
                rows.append({ message_id: i, text: voice ? '' : 'message ' + i,
                    is_outgoing: i === 43, is_info: false, state: 16, timestamp: 1700000000 + i,
                    day_number: 19675, sender_name: 'Ada', sender_color: '#00875a',
                    quote_text: '', quote_author: '',
                    file_path: voice ? '/tmp/piirit-fake/' + i + '.aac' : '', file_name: '',
                    view_type: voice ? 'Voice' : 'Text', image_width: 0, image_height: 0 })
            }
            sounds.setSource(player)
            // No window here: app counts as in background, where position isn't followed.
            followedUnseen = sounds.item.watched
            sounds.item.watched = true
            sounds.item.facts = facts
            loader.setSource(list, { model: rows, sounds: sounds.item })
            loader.item.messageCount = 80
        }
        function find(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            for (var i = 0; node.children && i < node.children.length; i++) {
                var hit = find(node.children[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                   ? find(node.contentItem, name) : null
        }
        function row(id) {
            var kids = loader.item.contentItem.children
            for (var i = 0; i < kids.length; i++) {
                var body = find(kids[i], 'attachment')
                if (body && body.messageId === id) { return body }
            }
            return null
        }
        // Row's own item: length stands in footer, beside attachment.
        function kidOf(body) {
            while (body.parent !== loader.item.contentItem) { body = body.parent }
            return body
        }
        function toVoice() {
            loader.item.stickToBottom = false
            loader.item.positionViewAtIndex(41, ListView.Center)
        }
        function scrollOn() { loader.item.positionViewAtIndex(79, ListView.End) }
        function playFirst() {
            find(row(41), 'audioPlayButton').clicked()
            sounds.item.player.duration = 60000
            sounds.item.player.position = 12000
        }
        function playSecond() { find(row(43), 'audioPlayButton').clicked() }
        function jumpSecond() { find(row(43), 'audioWave').jumped(0.5) }
        function endFirst() { sounds.item.player.status = 7 }
        function breakFirst() { sounds.item.player.status = 8 }
        function dropOther() { sounds.item.dropMessage(41) }
        function dropIt() { sounds.item.dropMessage(43) }
        function leave() { loader.setSource('') }
        function record() { sounds.item.blocked = true }
        function recorded() { sounds.item.blocked = false }
        function unwait() { findData(sounds.item, 'teardown').stop() }
        function quiet() {
            var timer = findData(sounds.item, 'teardown')
            timer.stop()
            timer.triggered()
        }
        function findData(node, name) {
            for (var i = 0; i < node.data.length; i++) {
                if (node.data[i].objectName === name) { return node.data[i] }
            }
            return null
        }
        // Players done with, and whether they wait for `quiet`; none, nothing.
        function players() {
            var states = []
            if (sounds.item.ended.length === 0) {
                return sounds.item.children.length > (sounds.item.player ? 1 : 0) ? ' leaked' : ''
            }
            for (var i = 0; i < sounds.item.children.length; i++) {
                states.push(sounds.item.children[i].player.playbackState)
            }
            return ' players:' + states.join(',')
                    + (findData(sounds.item, 'teardown').running ? ' waiting' : '')
        }
        function heard() {
            var player = sounds.item.player
            return player ? (player.playbackState === 1 ? 'playing ' : 'paused ')
                            + ('' + player.source).split('/').pop()
                          : 'nothing'
        }
        function report() {
            if (note) { return note }
            var said = heard()
            if (!loader.item) { return said + players() }
            for (var id = 41; id <= 43; id += 2) {
                var body = row(id)
                said += ' ' + id + ':'
                        + (body ? find(kidOf(body), 'audioTime').text + '|'
                                  + (find(body, 'audioPlayButton').icon.source + '').split('-').pop()
                                : 'away')
            }
            return said + players()
        }
    }
";

fn run(steps: &[&'static str]) -> Vec<String> {
    // SAFETY: single-threaded; set pre-Qt.
    unsafe { std::env::set_var("QT_QPA_PLATFORM", "offscreen") };
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let reports: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    let mut plan = common::Plan::default();
    plan.after(0, move || unsafe {
        let list = QString::from(common::component_url("ConversationList.qml"));
        let player = QString::from(common::component_url("SoundPlayer.qml"));
        (*engine_ptr).invoke_method("open".into(), &[list.into(), player.into()]);
    });
    for step in std::iter::once("toVoice").chain(steps.iter().copied()) {
        let reports = reports.clone();
        plan.after(1, move || unsafe {
            (*engine_ptr).invoke_method(step.into(), &[]);
        });
        plan.after(0, move || unsafe {
            let report = (*engine_ptr).invoke_method("report".into(), &[]);
            let report = QString::from_qvariant(report).unwrap_or_default();
            reports.borrow_mut().push(format!("{step}: {report}"));
        });
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    let reports = reports.borrow().clone();
    reports
}

#[test]
fn a_voice_message_plays_on_while_its_row_is_away() {
    let mut reports = run(&["playFirst", "goesOn", "scrollOn", "toVoice", "playFirst"]);
    // Position followed by now, or not yet.
    reports.remove(2);
    assert_eq!(
        reports,
        [
            "toVoice: nothing 41:|play 43:|play",
            "playFirst: playing 41.aac 41:0:12 / 1:00|pause 43:|play",
            "scrollOn: playing 41.aac 41:away 43:away",
            "toVoice: playing 41.aac 41:0:17 / 1:00|pause 43:|play",
            "playFirst: paused 41.aac 41:0:17 / 1:00|play 43:|play",
        ]
    );
}

#[test]
fn a_second_voice_message_ends_the_first() {
    assert_eq!(
        run(&["playFirst", "playSecond"])[2],
        "playSecond: playing 43.aac 41:|play 43:0:00|pause players:2,1 waiting"
    );
}

/// Taken down while the phone's sound service is busy, a player freezes the app.
#[test]
fn a_player_done_with_is_paused_and_taken_down_only_once_all_is_quiet() {
    assert_eq!(
        run(&[
            "playFirst",
            "playSecond",
            "unwait",
            "playSecond",
            "unwait",
            "jumpSecond",
            "quiet",
            "dropIt",
            "quiet"
        ])[2..],
        [
            "playSecond: playing 43.aac 41:|play 43:0:00|pause players:2,1 waiting",
            "unwait: playing 43.aac 41:|play 43:0:00|pause players:2,1",
            "playSecond: paused 43.aac 41:|play 43:0:00|play players:2,2 waiting",
            "unwait: paused 43.aac 41:|play 43:0:00|play players:2,2",
            "jumpSecond: playing 43.aac 41:|play 43:0:00|pause players:2,1 waiting",
            "quiet: playing 43.aac 41:|play 43:0:00|pause",
            "dropIt: nothing 41:|play 43:|play players:2 waiting",
            "quiet: nothing 41:|play 43:|play",
        ]
    );
}

/// Qt reports it as playing (1) still; paused (2), it would load the file again.
#[test]
fn a_sound_at_its_end_or_broken_is_not_paused() {
    assert_eq!(
        run(&["playFirst", "endFirst", "quiet", "playFirst", "breakFirst"])[2..],
        [
            "endFirst: nothing 41:|play 43:|play players:1 waiting",
            "quiet: nothing 41:|play 43:|play",
            "playFirst: playing 41.aac 41:0:12 / 1:00|pause 43:|play",
            "breakFirst: nothing 41:|play 43:|play players:1 waiting",
        ]
    );
}

#[test]
fn a_player_done_with_is_not_taken_down_during_a_recording_or_right_after_it() {
    let after = [
        "record: nothing 41:|play 43:|play players:2",
        "recorded: nothing 41:|play 43:|play players:2 waiting",
    ];
    assert_eq!(run(&["playFirst", "record", "recorded"])[2..], after);
    // Sound over already.
    assert_eq!(
        run(&["playFirst", "dropOther", "record", "recorded"])[3..],
        after
    );
}

#[test]
fn a_sound_ends_with_its_message_or_its_list() {
    let reports = run(&["playSecond", "dropOther", "dropIt", "playSecond", "leave"]);
    assert_eq!(
        reports[2..],
        [
            "dropOther: playing 43.aac 41:|play 43:0:00|pause",
            "dropIt: nothing 41:|play 43:|play players:2 waiting",
            "playSecond: playing 43.aac 41:|play 43:0:00|pause players:2,1 waiting",
            "leave: nothing players:2,2 waiting",
        ]
    );
}

#[test]
fn a_voice_message_not_played_yet_is_marked_unless_it_is_ones_own() {
    let marks = run(&["marks"]).pop().expect("marks");
    assert!(
        marks.starts_with("marks: false ") && marks.ends_with(";true,false"),
        "{marks}"
    );
    for asked in ["41 41.aac 1700000041;", "43 43.aac 1700000043;"] {
        assert!(marks.contains(asked), "{marks}");
    }
}

/// Page over fake core; message 2 played, then deleted.
const PAGE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: appWindow
        width: 540
        height: 960
        property QtObject sounds: player.item
        property QtObject transcriber: null
        property QtObject pageStack: QtObject {
            function push(page, properties) { return null }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        Loader { id: player }
        Loader { id: loader; anchors.fill: parent }
        function find(node, fits) {
            if (!node) { return null }
            if (fits(node)) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = find(kids[i], fits)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                   ? find(node.contentItem, fits) : null
        }
        function open(page, sound) {
            player.setSource(sound)
            loader.setSource(page, { accountId: 1, chatId: 1, chatName: 'Ada',
                                     status: PageStatus.Active })
        }
        function play() {
            var list = find(loader.item, function(node) { return node.firstShown !== undefined })
            sounds.toggle(1, 2, 'file:///nowhere/2.aac', list)
        }
        function drop(id) {
            var messages = find(loader.item, function(node) {
                return node.objectName === 'messages'
            })
            messages.delete_message(id)
        }
        function heard() { return sounds.key }
    }
";

#[test]
fn deleting_the_message_that_plays_ends_its_sound() {
    let temp = common::temp_tree("one-sound");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();
    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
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
    let heard: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    let mut plan = common::Plan::default();
    // SAFETY for every block: fire only inside `exec()` on this thread; engine outlives it.
    plan.after(1, move || unsafe {
        let page = QString::from(common::page_url_in(&tree, "ConversationPage.qml"));
        let sound = QString::from(common::component_url("SoundPlayer.qml"));
        (*engine_ptr).invoke_method("open".into(), &[page.into(), sound.into()]);
    });
    plan.after(1, move || unsafe {
        (*engine_ptr).invoke_method("play".into(), &[]);
    });
    for id in [1_u32, 2] {
        plan.after(0, move || unsafe {
            (*engine_ptr).invoke_method("drop".into(), &[id.into()]);
        });
        let heard = heard.clone();
        plan.after(1, move || unsafe {
            let key = (*engine_ptr).invoke_method("heard".into(), &[]);
            let key = QString::from_qvariant(key).unwrap_or_default();
            heard.borrow_mut().push(key.to_string());
        });
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    assert_eq!(*heard.borrow(), ["1/2/file:///nowhere/2.aac", ""]);
}
