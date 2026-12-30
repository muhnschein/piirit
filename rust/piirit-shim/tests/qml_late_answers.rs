//! Core answers late: reader went on meanwhile. Answer ends only what was asked: that edit, that
//! reply, that text's draft; message core took isn't offered again.

// Qt harness: see qml_conversation_open.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property QtObject pageStack: QtObject {
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        // Stands in for window, as in `qml_share.rs`.
        Item {
            id: appWindow
            property Item chatList: null
            property var sounds: null
            property var leftInChats: ({})
        }
        Loader { id: loader }
        property int before: 0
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
        function messages() { return findIn(loader.item, 'messages') }
        function field() { return findIn(loader.item, 'messageField') }
        function open(url) {
            probe.url = url
            loader.setSource(url, { accountId: 1, chatId: 1, status: PageStatus.Active })
        }
        function leave() {
            loader.item.status = PageStatus.Deactivating
            loader.setSource('', {})
        }
        function reply(id, body) {
            messages().quoted_message_id = id
            loader.item.replyBody = body
        }
        function submit(text) { field().text = text; loader.item.sendCurrentText() }
        function count() { return '' + messages().count }

        function replyOne() { reply(1, 'A'); submit('to A') }
        function replyTwo() { reply(2, 'B') }
        function replyState() {
            return loader.item.replyBody + '|' + messages().quoted_message_id
        }
        function sendPicture(path) {
            probe.before = messages().count
            loader.item.attach(path)
            submit('look')
        }
        function pictureState() {
            return 'field ' + field().text + ', bar ' + loader.item.attachmentPath + ', error '
                   + loader.item.errorMessage + ', new rows ' + (messages().count - probe.before)
        }
        function sendText() { submit('hello there') }
        function typeDraft() { field().text = 'hello there'; loader.item.storeDraft() }
        function leaveNow() { leave() }
        property string url: ''
        function leaveAndOpen() { leave(); open(url) }
        function refuseEarlierOne() { messages().given_back('refused before') }
        function typeOnStored() {
            field().text = 'hello there and more'
            loader.item.storeDraft()
        }
        // Run while core is gone; asking it anything ends it.
        property var onceAway: null
        Connections {
            target: core
            onStatus_changed: {
                if (probe.onceAway && core.status === 'reconnecting') {
                    probe.onceAway()
                    probe.onceAway = null
                }
            }
        }
        // Left again before core has said what the draft is.
        function reopenTypeAndLeave() {
            leaveAndOpen()
            field().text = 'typed at once'
            leave()
        }
        function reopenTypeTwice() {
            leaveAndOpen()
            field().text = 'typed at once'
            leaveAndOpen()
            field().text += ' and more'
            loader.item.storeDraft()
        }
        function shareAndLeave() {
            leave()
            loader.setSource('', {})
            loader.setSource(url, { accountId: 1, chatId: 1, sharedText: 'a shared note',
                                    status: PageStatus.Active })
            leave()
        }
        // Not stored: answer comes first.
        function reopenAndType() {
            leaveAndOpen()
            field().text = 'typed at once'
            field().cursorPosition = 5
        }
        // Send tapped the instant the old draft lands.
        function reopenTypeAndTap() { typeAnew(); messages().draft_more.connect(tap) }
        function reopenAttachAndTap() {
            leaveAndOpen()
            loader.item.attach('/nowhere/look.jpg')
            messages().draft_more.connect(tap)
        }
        // Draft out of sight, as in `reopenSmallAndTapTwice`.
        function reopenSmallAttachAndTapLater() {
            typeAnew()
            field().text = ''
            loader.item.height = 150
            loader.item.attach('/nowhere/look.jpg')
            messages().draft_more.connect(tapLater)
        }
        // Finger down before the draft lands, up long after.
        function reopenTypeAndPress() {
            typeAnew()
            findIn(loader.item, 'sendButton').pressed = true
            messages().draft_more.connect(tapLater)
        }
        // Old draft on screen for a while: part of the message.
        function reopenTypeAndTapLater() {
            typeAnew()
            messages().draft_more.connect(tapLater)
        }
        // Longer than field shows: old draft is out of sight below.
        function reopenTypeLongAndTap() {
            typeAnew()
            field().text = 'one\ntwo\nthree\nfour\nfive\nsix\nseven\neight'
            messages().draft_more.connect(tapLater)
        }
        function typeAnew() {
            leaveAndOpen()
            loader.item.height = 900
            loader.item.inFront = true
            field().text = 'on my way'
        }
        // Less than a line: draft fits not even alone. Tapped as it lands, and later.
        function reopenSmallAndTapTwice() {
            typeAnew()
            loader.item.height = 150
            messages().draft_more.connect(function () { tap(); tapLater() })
        }
        // Photo left on bar, its caption the draft.
        function leavePhotoReopenAndTap() {
            loader.item.attach('/nowhere/look.jpg')
            leaveAndOpen()
            messages().draft_more.connect(tap)
        }
        // As `reopenSmallAttachAndTapLater`, left in between, `words` typed as caption.
        function leaveUnseenAndTap(words) {
            typeAnew()
            field().text = words
            loader.item.height = 150
            loader.item.attach('/nowhere/look.jpg')
            messages().draft_more.connect(function () {
                loader.item.storeDraft()
                Qt.callLater(function () {
                    leaveAndOpen()
                    // Words not at core yet are there at once.
                    if (field().text.length > 0) { tap() } else { messages().draft_more.connect(tap) }
                })
            })
        }
        function leaveUnseenDraftAndTap() { leaveUnseenAndTap('') }
        function leaveUnseenBelowCaptionAndTap() { leaveUnseenAndTap('on my way') }
        // Reopened and left before the draft landed.
        function leavePhotoTwiceReopenAndTap() {
            loader.item.attach('/nowhere/look.jpg')
            leaveAndOpen()
            leaveAndOpen()
            messages().draft_more.connect(tap)
        }
        // While a send is out: next photo and its caption.
        function nextPhotoLeaveAndOpen() {
            field().text += '\nnext one'
            loader.item.attach('/nowhere/look.jpg')
            loader.item.storeDraft()
            leaveAndOpen()
        }
        // Left before the draft landed.
        function leavePhotoAtOnceAndTap() {
            leaveAndOpen()
            loader.item.attach('/nowhere/look.jpg')
            leaveAndOpen()
            messages().draft_more.connect(tap)
        }
        function reopenTypeShareAndTap() {
            typeAnew()
            messages().draft_more.connect(function () {
                loader.item.addShared('', 'a link')
                tap()
            })
        }
        // As field never stores it: from elsewhere.
        function storeOddDraft() { messages().save_draft('old\u00a0words\r\nbelow') }
        function openTypeAndTap() {
            loader.setSource('', {})
            open(url)
            field().text = 'on my way'
            messages().draft_more.connect(tap)
        }
        function reopenTypeBehindAndTapLater() {
            typeAnew()
            loader.item.inFront = false
            messages().draft_more.connect(tapLater)
        }
        // Button once words are out and old draft stands alone, and later.
        property string looks: ''
        function reopenTypeTapAndLook() {
            typeAnew()
            messages().draft_more.connect(tap)
            messages().sent.connect(function () { look(); waiting = 'yes'; lookLater.start() })
        }
        function look() { looks += loader.item.hasSomethingToSend + ' ' }
        Timer { id: lookLater; interval: 3000; onTriggered: { look(); waiting = '' } }
        function lookedAt() { return looks }
        function tapLater() { waiting = 'yes'; later.start() }
        // Longer than `lateDraftSeen`.
        Timer { id: later; interval: 3000; onTriggered: tap() }
        property string waiting: ''
        function isWaiting() { return waiting }
        function tap() {
            waiting = ''
            findIn(loader.item, 'sendButton').pressed = false
            findIn(loader.item, 'sendButton').clicked()
        }
        function fieldAndCursor() { return field().text + '|' + field().cursorPosition }
        function typeEditAndLeave() {
            field().text = 'hello there'
            loader.item.beginEdit(1, 'first')
            leave()
        }
        function leaveOnceAway() {
            onceAway = leave
            typeOnStored()
        }
        function reopenOnceAway() {
            onceAway = function () { leave(); openSoon.start() }
            typeOnStored()
        }
        // Old page gone by then, as after its slide; core is not back.
        Timer { id: openSoon; interval: 100; onTriggered: open(url) }
        function leaveThenOpenOnceAway() {
            onceAway = function () { openSoon.start() }
            messages().reload()
            leave()
        }
        // Chat opened anew, `typed` in it; left unless told to stay.
        function inNewPageOnceAway(typed, stay) {
            onceAway = function () {
                leaveAndOpen()
                typed.forEach(function (text) {
                    field().text = text
                    loader.item.storeDraft()
                })
                if (!stay) { leave() }
            }
            messages().reload()
        }
        function typeUnsavedOnceAway() {
            onceAway = function () { leaveAndOpen(); field().text = 'typed at once' }
            messages().reload()
        }
        function typeInNewPageOnceAway() { inNewPageOnceAway(['typed while away'], false) }
        function typeAndStayOnceAway() { inNewPageOnceAway(['typed while away'], true) }
        function typeAndClearOnceAway() { inNewPageOnceAway(['typed', ''], false) }
        function typeOnLeaveAndOpen() { typeOnAndLeave(); open(url) }
        function editNow() { loader.item.beginEdit(1, 'first'); loader.item.storeDraft() }
        function typeOnAndLeave() { field().text = 'hello there and more'; leave() }
        function editAndLeave() {
            field().text = 'hello there and more'
            loader.item.beginEdit(1, 'first')
            leave()
        }
        function fieldText() { return field() ? field().text : '' }
        // Edit of message 1 over words not sent yet, submitted.
        function submitEdit() {
            field().text = 'draft'
            loader.item.beginEdit(1, 'first')
            submit('corrected')
        }
        function cancelAndType() { loader.item.cancelEdit(); field().text = 'another draft' }
        function cancelAndEditOther() {
            loader.item.cancelEdit()
            loader.item.beginEdit(2, 'second')
            field().text = 'second, changed'
        }
        function typeOn() { field().text = 'corrected twice' }
        function submitAgain() { loader.item.sendCurrentText() }
        function otherError() { messages().send_voice('') }
        function editState() {
            return loader.item.editingMessageId + '|' + loader.item.editingBody + '|' + field().text
        }
    }
";

/// What becomes of the request held.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Taken,
    Refused,
    /// Refused while core still writes the words typed after it.
    RefusedBeforeDraft,
    /// Taken; then core fails to read message back.
    ReadBackFails,
    /// Core dies with it, on next request; a new one starts, without old drafts (fake's).
    CoreDies,
    /// New one has a draft, "old words".
    CoreDiesOldDraft,
}

struct Case {
    name: &'static str,
    /// Probe function that asks core.
    first: &'static str,
    /// Its request, held.
    held: &'static str,
    /// Probe functions while it is.
    meanwhile: &'static [&'static str],
    answer: Answer,
    /// Probe functions after the answer.
    after: &'static [&'static str],
    /// Chat opened anew then.
    reopened: bool,
    /// Probe function that reads the page.
    state: &'static str,
}

/// Page after late answer; journal.
#[allow(clippy::too_many_lines)]
fn run(case: &Case) -> (String, Vec<(String, serde_json::Value)>) {
    let answer = case.answer;
    let temp = common::temp_tree(&format!("late-answers-{}", case.name));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let picture = temp.join("picture.jpg");
    std::fs::write(&picture, b"not really a jpeg").expect("write picture");
    let gate = temp.join("hold");
    std::fs::write(&gate, case.held).expect("write hold");
    let fail = temp.join("fail-once");
    if matches!(answer, Answer::Refused | Answer::RefusedBeforeDraft) {
        std::fs::write(&fail, case.held).expect("write fail-once");
    }
    let draft_gate = temp.join("draft-gate");
    if answer == Answer::RefusedBeforeDraft {
        std::fs::write(&draft_gate, "").expect("write draft gate");
    }
    let exit = temp.join("exit-once");
    let slow = temp.join("slow-once");
    let old = temp.join("old-draft");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_HOLD", &gate);
        std::env::set_var("PIIRIT_FAKE_FAIL_ONCE", &fail);
        std::env::set_var("PIIRIT_FAKE_EXIT_ONCE", &exit);
        std::env::set_var("PIIRIT_FAKE_SLOW_ONCE", &slow);
        std::env::set_var("PIIRIT_FAKE_DRAFT", &old);
        std::env::set_var("PIIRIT_FAKE_DRAFT_GATE", &draft_gate);
    }
    let tree = common::qml_tree_without_enter_key();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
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
    let state: std::rc::Rc<std::cell::RefCell<String>> = std::rc::Rc::default();
    let call = move |name: &str, args: &[QVariant]| unsafe {
        let answer = (*engine_ptr).invoke_method(name.into(), args);
        QString::from_qvariant(answer)
            .map(|value| value.to_string())
            .unwrap_or_default()
    };
    let mut plan = common::Plan::default();
    let page = url.clone();
    plan.after(1, move || {
        call("open", &[QString::from(page).into()]);
    });
    let (first, method, meanwhile) = (case.first, case.held, case.meanwhile);
    plan.until(1, 10, move |last| {
        let ready = call("count", &[]).parse::<u32>().unwrap_or_default() > 1;
        if ready {
            let path = QString::from(picture.to_string_lossy().into_owned());
            let mut args: Vec<QVariant> = Vec::new();
            if first == "sendPicture" {
                args.push(path.into());
            }
            call(first, &args);
        }
        ready || last
    });
    let seen = journal.clone();
    plan.until(1, 10, move |last| {
        let asked = common::methods(&seen).iter().any(|name| name == method);
        if asked {
            match answer {
                Answer::ReadBackFails => {
                    std::fs::write(&fail, "\"get_messages\"").expect("write fail-once");
                }
                Answer::CoreDies => std::fs::write(&exit, "").expect("write exit-once"),
                Answer::CoreDiesOldDraft => {
                    std::fs::write(&old, "old words").expect("write a draft");
                    std::fs::write(&exit, "").expect("write exit-once");
                }
                Answer::Taken | Answer::Refused | Answer::RefusedBeforeDraft => {}
            }
            for step in meanwhile {
                call(step, &[]);
            }
        }
        asked || last
    });
    // Words typed after it with core, chat opened again: refusal overtakes the draft's read.
    if meanwhile == ["typeOnStored"] {
        let held = gate.clone();
        let seen = journal.clone();
        plan.until(1, 10, move |last| {
            asked(&common::calls(&seen), "misc_set_draft") > 0 || last
        });
        plan.after_busy(1, move || {
            std::fs::write(&slow, "\"get_draft\"").expect("write slow-once");
            call("leaveAndOpen", &[]);
            std::fs::remove_file(&held).expect("let answer go");
        });
    }
    // Chat opened again meanwhile: once it has read the draft, or its words are on their way.
    let seen = journal.clone();
    let opened = meanwhile.iter().any(|step| step.ends_with("AndOpen"));
    let typed = meanwhile == ["typeOnLeaveAndOpen"] || meanwhile == ["nextPhotoLeaveAndOpen"];
    plan.until(1, 10, move |last| {
        let (method, times) = if typed {
            ("misc_set_draft", 1)
        } else {
            ("get_draft", 2)
        };
        let ready = !opened || asked(&common::calls(&seen), method) >= times;
        if ready && answer != Answer::CoreDies {
            // Gone already: step before let it go.
            std::fs::remove_file(&gate).ok();
        }
        ready || last
    });
    if answer == Answer::RefusedBeforeDraft {
        plan.after_busy(1, move || {
            std::fs::remove_file(&draft_gate).expect("let draft go");
        });
    }
    let after = case.after;
    plan.after(1, move || {
        for step in after {
            call(step, &[]);
        }
    });
    if case.reopened {
        plan.after(1, move || {
            call("open", &[QString::from(url).into()]);
        });
    }
    // Answers in, a late tap (`tapLater`) done.
    plan.after(0, || ());
    plan.until(1, 10, move |last| call("isWaiting", &[]).is_empty() || last);
    let (read, said) = (case.state, state.clone());
    plan.after(1, move || {
        *said.borrow_mut() = call(read, &[]);
        unsafe { (*engine_ptr).quit() };
    });
    plan.run();
    engine.exec();
    let said = state.borrow().clone();
    (said, common::calls(&journal))
}

/// Text of the last draft core was given.
fn last_stored(calls: &[(String, serde_json::Value)]) -> Option<String> {
    let stored = calls
        .iter()
        .rev()
        .find(|(name, _)| name == "misc_set_draft");
    stored.map(|(_, params)| params[2].as_str().unwrap_or_default().to_string())
}

fn asked(calls: &[(String, serde_json::Value)], method: &str) -> usize {
    calls.iter().filter(|(name, _)| name == method).count()
}

#[test]
fn a_reply_picked_while_another_goes_stays() {
    let (state, _) = run(&Case {
        name: "reply",
        first: "replyOne",
        held: "misc_send_msg",
        meanwhile: &["replyTwo"],
        answer: Answer::Taken,
        after: &[],
        reopened: false,
        state: "replyState",
    });
    assert_eq!(state, "B|2", "the first reply's answer took the second one");
}

#[test]
fn a_picture_core_took_is_not_offered_again_when_reading_it_back_fails() {
    let (state, calls) = run(&Case {
        name: "picture",
        first: "sendPicture",
        held: "send_msg",
        meanwhile: &[],
        answer: Answer::ReadBackFails,
        after: &[],
        reopened: false,
        state: "pictureState",
    });
    assert_eq!(asked(&calls, "send_msg"), 1, "one picture");
    assert_eq!(state, "field , bar , error , new rows 1");
}

/// Field of chat left and opened again.
fn draft_after(
    name: &'static str,
    meanwhile: &'static [&'static str],
    answer: Answer,
    after: &'static [&'static str],
) -> String {
    run(&Case {
        name,
        first: "sendText",
        held: "misc_send_msg",
        meanwhile,
        answer,
        after,
        reopened: true,
        state: "fieldText",
    })
    .0
}

#[test]
fn a_chat_left_while_a_text_goes_does_not_bring_it_back_as_draft() {
    let draft = draft_after("left", &["leaveNow"], Answer::Taken, &[]);
    assert_eq!(draft, "");
}

#[test]
fn a_chat_left_while_a_text_goes_keeps_what_was_typed_after_it() {
    let draft = draft_after("left-typed", &["typeOnAndLeave"], Answer::Taken, &[]);
    assert_eq!(draft, "and more");
}

#[test]
fn a_chat_left_in_an_edit_while_a_text_goes_keeps_what_was_typed_after_it() {
    let draft = draft_after("left-edit", &["editAndLeave"], Answer::Taken, &[]);
    assert_eq!(draft, "and more");
}

#[test]
fn a_text_refused_after_its_chat_was_left_is_the_draft_again() {
    let draft = draft_after("refused", &["leaveNow"], Answer::Refused, &[]);
    assert_eq!(draft, "hello there");
}

/// Field and stored draft of a chat left and opened again before core refuses the text.
fn opened_again(name: &'static str, meanwhile: &'static str, answer: Answer) -> (String, bool) {
    let (field, calls) = run(&Case {
        name,
        first: "sendText",
        held: "misc_send_msg",
        meanwhile: match meanwhile {
            "leaveAndOpen" => &["leaveAndOpen"],
            _ => &["typeOnLeaveAndOpen"],
        },
        answer,
        after: &[],
        reopened: false,
        state: "fieldText",
    });
    let stored = last_stored(&calls);
    let same = stored.as_ref() == Some(&field);
    (field, same)
}

/// Its page has read the draft: core's would be written over by what is typed next.
#[test]
fn a_text_refused_after_its_chat_was_opened_again_is_in_its_field() {
    let (field, stored) = opened_again("open", "leaveAndOpen", Answer::Refused);
    assert_eq!((field.as_str(), stored), ("hello there", true));
}

#[test]
fn a_text_refused_after_its_chat_was_opened_again_goes_before_the_draft() {
    let (field, stored) = opened_again("open-typed", "typeOnLeaveAndOpen", Answer::Refused);
    assert_eq!((field.as_str(), stored), ("hello there\nand more", true));
}

#[test]
fn a_text_refused_before_the_draft_is_read_goes_before_it() {
    let (field, stored) = opened_again(
        "open-slow",
        "typeOnLeaveAndOpen",
        Answer::RefusedBeforeDraft,
    );
    assert_eq!((field.as_str(), stored), ("hello there\nand more", true));
}

#[test]
fn a_text_refused_after_its_chat_was_left_goes_before_what_was_typed_after_it() {
    let draft = draft_after("refused-typed", &["typeOnAndLeave"], Answer::Refused, &[]);
    assert_eq!(draft, "hello there\nand more");
}

/// Text sent by the page itself is out as the one from before is refused.
#[test]
fn a_text_refused_while_another_goes_does_not_keep_that_one_in_the_field() {
    let (field, _) = run(&Case {
        name: "refused-other",
        first: "sendText",
        held: "misc_send_msg",
        meanwhile: &["refuseEarlierOne"],
        answer: Answer::Taken,
        after: &[],
        reopened: false,
        state: "fieldText",
    });
    assert_eq!(field, "refused before");
}

#[test]
fn a_text_refused_during_an_edit_is_the_draft_again() {
    let draft = draft_after("refused-edit", &["editNow"], Answer::Refused, &["leaveNow"]);
    assert_eq!(draft, "hello there");
}

#[test]
fn a_text_core_died_with_after_its_chat_was_left_is_the_draft_again() {
    let draft = draft_after("core-died", &["typeOnAndLeave"], Answer::CoreDies, &[]);
    assert_eq!(one_line(&draft), "hello there and more");
}

/// Answer before page went: page's own field, else text given back on a line of its own.
fn one_line(draft: &str) -> String {
    draft.replace('\n', " ")
}

#[test]
fn a_chat_left_while_core_is_away_keeps_its_words() {
    let draft = draft_after("away", &["leaveOnceAway"], Answer::CoreDies, &[]);
    assert_eq!(one_line(&draft), "hello there and more");
}

#[test]
fn a_chat_left_and_opened_again_while_core_is_away_shows_its_words() {
    let (field, _) = run(&Case {
        name: "away-open",
        first: "sendText",
        held: "misc_send_msg",
        meanwhile: &["reopenOnceAway"],
        answer: Answer::CoreDies,
        after: &[],
        reopened: false,
        state: "fieldText",
    });
    assert!(
        field.contains("hello there") && field.contains("and more"),
        "{field:?}"
    );
}

/// Text on its way back into the draft: page opened meanwhile reads it once core is there.
#[test]
fn a_chat_opened_while_core_is_away_shows_its_draft_afterwards() {
    let (field, _) = run(&Case {
        name: "away-later",
        first: "sendText",
        held: "misc_send_msg",
        meanwhile: &["leaveThenOpenOnceAway"],
        answer: Answer::CoreDies,
        after: &[],
        reopened: false,
        state: "fieldText",
    });
    assert_eq!(field, "hello there");
}

#[test]
fn words_kept_while_core_is_away_go_to_it_without_the_chat_opened_again() {
    let (_, calls) = run(&Case {
        name: "away-written",
        first: "sendText",
        held: "misc_send_msg",
        meanwhile: &["leaveOnceAway"],
        answer: Answer::CoreDies,
        after: &[],
        reopened: false,
        state: "fieldText",
    });
    let stored = last_stored(&calls);
    assert!(
        stored
            .as_deref()
            .is_some_and(|text| text.contains("hello there") && text.contains("and more")),
        "the draft: {stored:?}"
    );
}

/// Page left and opened anew while core is away, which has "old words" when it is back.
fn typed_while_away(name: &'static str, step: &'static [&'static str], reopened: bool) -> String {
    run(&Case {
        name,
        first: "fieldText",
        held: "get_fresh_msg_cnt",
        meanwhile: step,
        answer: Answer::CoreDiesOldDraft,
        after: &[],
        reopened,
        state: "fieldText",
    })
    .0
}

#[test]
fn words_not_saved_yet_when_core_comes_back_are_joined_by_its_draft() {
    assert_eq!(
        typed_while_away("away-unsaved", &["typeUnsavedOnceAway"], false),
        "typed at once\nold words"
    );
}

/// Core's draft was not on screen: not written over.
#[test]
fn words_typed_in_a_chat_opened_while_core_is_away_leave_its_draft() {
    assert_eq!(
        typed_while_away("away-typed", &["typeInNewPageOnceAway"], true),
        "typed while away\nold words"
    );
}

#[test]
fn a_draft_core_kept_joins_what_was_typed_while_it_was_away() {
    assert_eq!(
        typed_while_away("away-stay", &["typeAndStayOnceAway"], false),
        "typed while away\nold words"
    );
}

#[test]
fn a_field_cleared_while_core_is_away_leaves_its_draft() {
    assert_eq!(
        typed_while_away("away-clear", &["typeAndClearOnceAway"], true),
        "old words"
    );
}

#[test]
fn a_text_refused_before_the_draft_is_read_leaves_the_words_typed_after_it() {
    let (field, calls) = run(&Case {
        name: "refused-first",
        first: "sendText",
        held: "misc_send_msg",
        meanwhile: &["typeOnStored"],
        answer: Answer::Refused,
        after: &[],
        reopened: false,
        state: "fieldText",
    });
    assert_eq!(
        asked(&calls, "get_draft"),
        2,
        "the draft was not read again"
    );
    assert_eq!(field, "hello there\nand more");
}

#[test]
fn a_draft_core_did_not_take_is_stored_on_leaving() {
    let (_, calls) = run(&Case {
        name: "draft-refused",
        first: "typeDraft",
        held: "misc_set_draft",
        meanwhile: &[],
        answer: Answer::Refused,
        after: &["leaveNow"],
        reopened: true,
        state: "fieldText",
    });
    // Fake core stores it even as it says no: asked again is what counts.
    assert_eq!(asked(&calls, "misc_set_draft"), 2);
}

/// Draft "hello there" stored; `after` runs while its read is out.
fn stored_before_the_draft_is_read(
    name: &'static str,
    after: &'static [&'static str],
) -> Option<String> {
    let (_, calls) = run(&Case {
        name,
        first: "typeDraft",
        held: "misc_set_draft",
        meanwhile: &[],
        answer: Answer::Taken,
        after,
        reopened: false,
        state: "fieldText",
    });
    last_stored(&calls)
}

#[test]
fn words_typed_before_the_draft_is_read_leave_it() {
    assert_eq!(
        stored_before_the_draft_is_read("draft-overtaken", &["reopenTypeAndLeave"]).as_deref(),
        Some("typed at once\nhello there")
    );
}

#[test]
fn words_left_before_the_draft_is_read_are_there_when_the_chat_opens_again() {
    assert_eq!(
        stored_before_the_draft_is_read("draft-overtaken-twice", &["reopenTypeTwice"]).as_deref(),
        Some("typed at once and more\nhello there")
    );
}

#[test]
fn text_shared_into_a_chat_left_before_the_draft_is_read_stays() {
    assert_eq!(
        stored_before_the_draft_is_read("shared-left", &["shareAndLeave"]).as_deref(),
        Some("a shared note\nhello there")
    );
}

#[test]
fn words_typed_as_the_draft_is_read_are_joined_by_it() {
    let (field, calls) = run(&Case {
        name: "draft-late",
        first: "typeDraft",
        held: "misc_set_draft",
        meanwhile: &[],
        answer: Answer::Taken,
        after: &["reopenAndType"],
        reopened: false,
        state: "fieldAndCursor",
    });
    assert_eq!(field, "typed at once\nhello there|5");
    assert_eq!(
        last_stored(&calls).as_deref(),
        Some("typed at once\nhello there")
    );
}

/// What is sent, and field after it, where draft "hello there" lands late.
fn sent_as_the_draft_lands(
    name: &'static str,
    after: &'static [&'static str],
) -> (Vec<String>, String, Option<String>) {
    let (field, calls) = run(&Case {
        name,
        first: "typeDraft",
        held: "misc_set_draft",
        meanwhile: &[],
        answer: Answer::Taken,
        after,
        reopened: false,
        state: "fieldText",
    });
    (texts_sent(&calls), field, last_stored(&calls))
}

fn texts_sent(calls: &[(String, serde_json::Value)]) -> Vec<String> {
    calls
        .iter()
        .filter_map(|(name, params)| match name.as_str() {
            "misc_send_msg" => Some(&params[2]),
            "send_msg" => Some(&params[2]["text"]),
            _ => None,
        })
        .map(|text| text.as_str().unwrap_or("none").to_string())
        .collect()
}

const KEPT: Option<&str> = Some("hello there");

#[test]
fn a_tap_on_send_as_the_draft_lands_leaves_the_draft() {
    let (sent, field, stored) = sent_as_the_draft_lands("late-tap", &["reopenTypeAndTap"]);
    assert_eq!(sent, ["on my way"]);
    assert_eq!((field.as_str(), stored.as_deref()), ("hello there", KEPT));
}

#[test]
fn a_draft_left_alone_can_be_sent_once_it_was_seen() {
    let (looks, _) = run(&Case {
        name: "late-alone",
        first: "typeDraft",
        held: "misc_set_draft",
        meanwhile: &[],
        answer: Answer::Taken,
        after: &["reopenTypeTapAndLook"],
        reopened: false,
        state: "lookedAt",
    });
    assert_eq!(
        looks, "false true ",
        "button lit but dead, or dead for good"
    );
}

#[test]
fn a_finger_on_send_before_the_draft_lands_leaves_the_draft() {
    let (sent, _, stored) = sent_as_the_draft_lands("late-press", &["reopenTypeAndPress"]);
    assert_eq!(sent, ["on my way"]);
    assert_eq!(stored.as_deref(), KEPT);
}

#[test]
fn a_file_sent_as_the_draft_lands_does_not_take_it_along() {
    let (sent, field, stored) = sent_as_the_draft_lands("late-file", &["reopenAttachAndTap"]);
    assert_eq!(sent, ["none"]);
    assert_eq!((field.as_str(), stored.as_deref()), ("hello there", KEPT));
}

#[test]
fn a_draft_out_of_sight_does_not_become_a_files_caption_with_time() {
    let (sent, field, stored) =
        sent_as_the_draft_lands("late-file-long", &["reopenSmallAttachAndTapLater"]);
    assert_eq!(sent, ["none"]);
    assert_eq!((field.as_str(), stored.as_deref()), ("hello there", KEPT));
}

#[test]
fn a_draft_not_seen_is_no_caption_after_leaving_the_chat_either() {
    let (sent, field, stored) =
        sent_as_the_draft_lands("late-file-left", &["leaveUnseenDraftAndTap"]);
    assert_eq!(sent, ["none"]);
    assert_eq!((field.as_str(), stored.as_deref()), ("hello there", KEPT));
}

#[test]
fn a_draft_not_seen_stays_apart_from_the_caption_after_leaving_the_chat() {
    let (sent, field, stored) =
        sent_as_the_draft_lands("late-below-left", &["leaveUnseenBelowCaptionAndTap"]);
    assert_eq!(sent, ["on my way"]);
    assert_eq!((field.as_str(), stored.as_deref()), ("hello there", KEPT));
}

#[test]
fn a_draft_is_no_caption_of_a_file_left_before_it_landed() {
    let (sent, field, stored) =
        sent_as_the_draft_lands("late-file-at-once", &["leavePhotoAtOnceAndTap"]);
    assert_eq!(sent, ["none"]);
    assert_eq!((field.as_str(), stored.as_deref()), ("hello there", KEPT));
}

#[test]
fn a_draft_below_what_the_field_shows_is_not_sent_along() {
    let (sent, _, stored) = sent_as_the_draft_lands("late-long", &["reopenTypeLongAndTap"]);
    assert_eq!(sent, ["one\ntwo\nthree\nfour\nfive\nsix\nseven\neight"]);
    assert_eq!(stored.as_deref(), KEPT);
}

#[test]
fn a_draft_too_long_for_the_field_can_be_sent_once_it_stands_alone() {
    let (sent, field, _) = sent_as_the_draft_lands("late-small", &["reopenSmallAndTapTwice"]);
    assert_eq!(sent, ["on my way", "hello there"]);
    assert_eq!(field, "");
}

#[test]
fn a_photo_left_in_a_chat_is_sent_with_its_caption() {
    let (sent, field, _) = sent_as_the_draft_lands("late-caption", &["leavePhotoReopenAndTap"]);
    assert_eq!(sent, ["hello there"]);
    assert_eq!(field, "");
}

#[test]
fn a_photo_left_twice_is_sent_with_its_caption() {
    let (sent, field, _) =
        sent_as_the_draft_lands("late-caption-twice", &["leavePhotoTwiceReopenAndTap"]);
    assert_eq!(sent, ["hello there"]);
    assert_eq!(field, "");
}

#[test]
fn a_photo_left_while_a_send_is_out_is_sent_with_its_caption() {
    let (field, calls) = run(&Case {
        name: "caption-behind-send",
        first: "sendText",
        held: "misc_send_msg",
        meanwhile: &["nextPhotoLeaveAndOpen"],
        answer: Answer::Taken,
        after: &["tap"],
        reopened: false,
        state: "fieldText",
    });
    assert_eq!(texts_sent(&calls), ["hello there", "next one"]);
    assert_eq!(field, "");
}

#[test]
fn text_shared_as_the_draft_lands_is_sent_without_the_draft() {
    let (sent, field, stored) = sent_as_the_draft_lands("late-share", &["reopenTypeShareAndTap"]);
    assert_eq!(sent, ["on my way\na link"]);
    assert_eq!((field.as_str(), stored.as_deref()), ("hello there", KEPT));
}

#[test]
fn a_draft_the_field_writes_otherwise_is_not_sent_along() {
    let (field, calls) = run(&Case {
        name: "late-odd",
        first: "storeOddDraft",
        held: "misc_set_draft",
        meanwhile: &[],
        answer: Answer::Taken,
        after: &["openTypeAndTap"],
        reopened: false,
        state: "fieldText",
    });
    assert_eq!(texts_sent(&calls), ["on my way"]);
    assert_eq!(field, "old words\nbelow");
}

#[test]
fn a_draft_that_lands_while_the_app_is_behind_is_not_sent_along() {
    let (sent, _, stored) =
        sent_as_the_draft_lands("late-behind", &["reopenTypeBehindAndTapLater"]);
    assert_eq!(sent, ["on my way"]);
    assert_eq!(stored.as_deref(), KEPT);
}

#[test]
fn a_draft_that_was_on_screen_is_sent_with_the_words_above_it() {
    let (sent, field, _) = sent_as_the_draft_lands("late-seen", &["reopenTypeAndTapLater"]);
    assert_eq!(sent, ["on my way\nhello there"]);
    assert_eq!(field, "");
}

#[test]
fn a_chat_left_in_an_edit_keeps_what_was_typed_before_it() {
    let (draft, _) = run(&Case {
        name: "edit-left",
        first: "fieldText",
        held: "get_fresh_msg_cnt",
        meanwhile: &[],
        answer: Answer::Taken,
        after: &["typeEditAndLeave"],
        reopened: true,
        state: "fieldText",
    });
    assert_eq!(draft, "hello there");
}

fn edit_after(
    name: &'static str,
    meanwhile: &'static [&'static str],
    state: &'static str,
) -> (String, usize) {
    let (state, calls) = run(&Case {
        name,
        first: "submitEdit",
        held: "send_edit_request",
        meanwhile,
        answer: Answer::Taken,
        after: &[],
        reopened: false,
        state,
    });
    (state, asked(&calls, "send_edit_request"))
}

#[test]
fn a_late_answer_to_a_cancelled_edit_leaves_the_field_alone() {
    assert_eq!(
        edit_after("edit-cancelled", &["cancelAndType"], "editState").0,
        "0||another draft"
    );
}

#[test]
fn a_late_answer_to_one_edit_leaves_another_open() {
    assert_eq!(
        edit_after("edit-other", &["cancelAndEditOther"], "editState").0,
        "2|second|second, changed"
    );
}

#[test]
fn an_edit_changed_after_it_was_sent_goes_on() {
    assert_eq!(
        edit_after("edit-changed", &["typeOn"], "editState").0,
        "1|corrected|corrected twice"
    );
}

#[test]
fn an_edit_is_sent_once_and_gives_the_draft_back() {
    assert_eq!(
        edit_after("edit-twice", &["submitAgain"], "editState"),
        ("0||draft".to_string(), 1)
    );
}

#[test]
fn another_error_while_an_edit_goes_does_not_keep_it_open() {
    assert_eq!(
        edit_after("edit-error", &["otherError"], "editState").0,
        "0||draft"
    );
}
