//! Pinned messages, model to core: pin and unpin go out as `set_pinned_message_state`, bar's
//! content follows core's list and events, whoever pinned.
//!
//! As reference clients (core's `src/pinned_messages.rs`, deltachat-desktop's
//! `usePinnedMessages`): bar opens on newest pinned, a new pin is shown at once, next goes
//! older and wraps, unpinned or deleted one leaves bar, last one gone empties it. Other end's
//! pins arrive as events only: fake core takes them from a file (`PIIRIT_FAKE_PEER_PINS`).

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages {
            id: chat; account_id: 1; chat_id: 1
            onError: refused = message
        }
        PinnedMessages { id: pins; account_id: 1; chat_id: 1 }
        // Another chat's bar: this chat's pins are not its.
        PinnedMessages { id: other; account_id: 1; chat_id: 2 }
        Repeater {
            id: rows
            model: chat.rows
            Item {
                property int mid: model.message_id
                property bool pinned: model.is_pinned
                property bool filled: model.loaded
                property string words: model.text
            }
        }
        Connections {
            target: core
            onCore_event: {
                chat.handle_event(context_id, kind, payload_json)
                pins.handle_event(context_id, kind, payload_json)
                other.handle_event(context_id, kind, payload_json)
            }
        }
        property string refused: ''

        /// Count, place, message and words, as bar gets them.
        function bar() {
            return pins.count + ' ' + pins.position + ' ' + pins.message_id + ' ' + pins.text
        }
        function rowOf(messageId) {
            for (var i = 0; i < rows.count; i++) {
                if (rows.itemAt(i).mid === messageId) { return rows.itemAt(i) }
            }
            return null
        }
        function rowPinned(messageId) {
            var row = rowOf(messageId)
            return row && row.filled ? '' + row.pinned : 'unfilled'
        }
        function lastWords() {
            var row = rows.count > 0 ? rows.itemAt(rows.count - 1) : null
            return row && row.filled ? row.words : 'unfilled'
        }
        function lastId() {
            return rows.count > 0 ? rows.itemAt(rows.count - 1).mid : 0
        }

        property string phase: 'open'
        property var steps: ({})
        /// What other end does next (`pin ID`, `unpin ID`); test drops it for fake core.
        property string wanted: ''
        function wants() { var asked = wanted; wanted = ''; return asked }
        function note(label, value) { steps[label] = '' + value }
        function isFinished() { return '' + (phase === 'done') }
        function stepsJson() { steps.phase = phase; return JSON.stringify(steps) }

        Timer {
            interval: 50; running: true; repeat: true
            onTriggered: {
                if (!chat.loaded) { return }
                if (phase === 'open') {
                    note('empty', bar())
                    // Rows the test pins, read as reader scrolled to them.
                    chat.hydrate(0, 20)
                    phase = 'filled'
                } else if (phase === 'filled') {
                    if (rowPinned(5) === 'unfilled' || rowPinned(9) === 'unfilled') { return }
                    note('unpinned-row', rowPinned(5))
                    chat.pin_message(5, true)
                    phase = 'first'
                } else if (phase === 'first') {
                    if (pins.count !== 1 || rowPinned(5) !== 'true'
                            || rows.count !== 31 || lastWords() === 'unfilled') { return }
                    note('first', bar())
                    note('first-notice', lastWords())
                    note('other-chat', other.count)
                    chat.pin_message(9, true)
                    phase = 'second'
                } else if (phase === 'second') {
                    if (pins.count !== 2 || pins.message_id !== 9) { return }
                    note('second', bar())
                    pins.show_next()
                    phase = 'older'
                } else if (phase === 'older') {
                    if (pins.message_id !== 5) { return }
                    note('older', bar())
                    pins.show_next()
                    phase = 'wrapped'
                } else if (phase === 'wrapped') {
                    if (pins.message_id !== 9) { return }
                    note('wrapped', bar())
                    wanted = 'pin 3'
                    phase = 'peer-pinned'
                } else if (phase === 'peer-pinned') {
                    if (pins.count !== 3 || rowPinned(3) !== 'true') { return }
                    note('peer-pinned', bar())
                    wanted = 'unpin 3'
                    phase = 'peer-unpinned'
                } else if (phase === 'peer-unpinned') {
                    if (pins.count !== 2 || rowPinned(3) !== 'false'
                            || rows.count !== 34 || lastWords() === 'unfilled') { return }
                    note('peer-unpinned', bar())
                    note('peer-notice', lastWords())
                    chat.pin_message(9, false)
                    phase = 'unpinned'
                } else if (phase === 'unpinned') {
                    if (pins.count !== 1 || rowPinned(9) !== 'false'
                            || rows.count !== 35 || lastWords() === 'unfilled') { return }
                    note('unpinned', bar())
                    note('unpinned-notice', lastWords())
                    // Core refuses its own notices.
                    chat.pin_message(lastId(), true)
                    phase = 'refused'
                } else if (phase === 'refused') {
                    if (refused.length === 0) { return }
                    note('refused', refused)
                    note('refused-bar', bar())
                    chat.edit_message(5, 'message 5, changed')
                    phase = 'edited'
                } else if (phase === 'edited') {
                    if (pins.text === 'message 5') { return }
                    note('edited', bar())
                    chat.delete_message(5)
                    phase = 'deleted'
                } else if (phase === 'deleted') {
                    if (pins.count !== 0) { return }
                    note('deleted', bar())
                    phase = 'done'
                }
            }
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn the_bar_follows_pins_from_here_and_from_the_other_end() {
    let temp = common::temp_tree("pinned-messages");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let peer = temp.join("peer-pins");

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "30");
        std::env::set_var("PIIRIT_FAKE_PEER_PINS", &peer);
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let core_ptr = std::ptr::addr_of!(core_box);
    let mut steps = String::new();
    let steps_ptr: *mut String = std::ptr::addr_of_mut!(steps);
    let staged = temp.join("peer-pins.new");

    let mut plan = common::Plan::default();
    plan.until(1, 30, move |_| unsafe { common::ready(&*core_ptr) });
    plan.after(0, move || unsafe {
        (*engine_ptr).load_data(QByteArray::from(PROBE_QML));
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
        ("empty", "0 0 0 ", "a chat with nothing pinned has a bar"),
        (
            "unpinned-row",
            "false",
            "a message nobody pinned reads as pinned",
        ),
        (
            "first",
            "1 1 5 message 5",
            "the bar does not show the one pinned message, by the core's summary",
        ),
        (
            "first-notice",
            "You pinned a message.",
            "pinning left no notice at the end of the chat",
        ),
        ("other-chat", "0", "another chat's bar took this chat's pin"),
        (
            "second",
            "2 2 9 message 9",
            "a newly pinned message is not the one shown, or not counted as second of two",
        ),
        (
            "older",
            "2 1 5 message 5",
            "next did not go to the older pinned message",
        ),
        (
            "wrapped",
            "2 2 9 message 9",
            "next after the oldest did not wrap to the newest",
        ),
        (
            "peer-pinned",
            "3 1 3 message 3",
            "a message the other end pinned did not reach the bar",
        ),
        (
            "peer-unpinned",
            "2 2 9 message 9",
            "the shown message, unpinned by the other end, did not give way to the newest",
        ),
        (
            "peer-notice",
            "Message unpinned by Ada Lovelace.",
            "the other end's unpin left no notice",
        ),
        (
            "unpinned",
            "1 1 5 message 5",
            "unpinning here did not leave the bar on what is still pinned",
        ),
        (
            "unpinned-notice",
            "You unpinned a message.",
            "unpinning left no notice",
        ),
        (
            "refused",
            "deltachat-rpc-server returned an error (-32000): Message is not pinnable.",
            "the core's refusal to pin was not reported",
        ),
        (
            "refused-bar",
            "1 1 5 message 5",
            "a refused pin changed the bar",
        ),
        (
            "edited",
            "1 1 5 message 5, changed",
            "the bar kept the words of a message that was edited",
        ),
        (
            "deleted",
            "0 0 0 ",
            "the last pinned message, deleted, is still on the bar",
        ),
    ] {
        assert_eq!(step(label), expected, "{complaint}. {context}");
    }

    let calls = common::calls(&journal);
    let pins: Vec<String> = calls
        .iter()
        .filter(|(method, _)| method == "set_pinned_message_state")
        .map(|(_, params)| params.to_string())
        .collect();
    assert_eq!(
        pins[..3],
        ["[1,5,true]", "[1,9,true]", "[1,9,false]"],
        "pin and unpin did not reach the core as account, message, state"
    );
    assert!(
        calls.iter().any(|(method, params)| {
            method == "get_message_summary_text"
                && *params == serde_json::json!([1, 5, false, true, 100])
        }),
        "the bar's words were not asked as one line without the forwarded hint: {calls:?}"
    );
}
