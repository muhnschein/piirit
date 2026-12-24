//! Core answers late: reader went on meanwhile. Answer ends only what was asked: that edit, that
//! reply, that text's draft; message core took isn't offered again.

// Qt harness: see qml_conversation_open.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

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
        function typeOnLeaveAndOpen() { typeOnAndLeave(); open(url) }
        function editNow() { loader.item.beginEdit(1, 'first'); loader.item.storeDraft() }
        function typeOnAndLeave() { field().text = 'hello there and more'; leave() }
        function editAndLeave() {
            field().text = 'hello there and more'
            loader.item.beginEdit(1, 'first')
            leave()
        }
        function fieldText() { return field().text }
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
    /// Refused; draft still being written, so page opened again has not read it.
    RefusedBeforeDraft,
    /// Taken; then core fails to read message back.
    ReadBackFails,
    /// Core dies with it, on next request; a new one starts, without old drafts (fake's).
    CoreDies,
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
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_HOLD", &gate);
        std::env::set_var("PIIRIT_FAKE_FAIL_ONCE", &fail);
        std::env::set_var("PIIRIT_FAKE_EXIT_ONCE", &exit);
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
                Answer::Taken | Answer::Refused | Answer::RefusedBeforeDraft => {}
            }
            for step in meanwhile {
                call(step, &[]);
            }
        }
        asked || last
    });
    // Chat opened again meanwhile: once it has read the draft, or waits for its writing.
    let seen = journal.clone();
    let opened = meanwhile.iter().any(|step| step.ends_with("AndOpen"));
    plan.until(1, 10, move |last| {
        let (method, times) = match answer {
            Answer::RefusedBeforeDraft => ("misc_set_draft", 1),
            _ => ("get_draft", 2),
        };
        let ready = !opened || asked(&common::calls(&seen), method) >= times;
        if ready && answer != Answer::CoreDies {
            std::fs::remove_file(&gate).expect("let answer go");
        }
        ready || last
    });
    if answer == Answer::RefusedBeforeDraft {
        plan.after(1, move || {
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
    let stored = calls
        .iter()
        .rev()
        .find(|(name, _)| name == "misc_set_draft")
        .and_then(|(_, params)| params.get(2)?.as_str().map(str::to_owned));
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

#[test]
fn a_text_refused_during_an_edit_is_the_draft_again() {
    let draft = draft_after("refused-edit", &["editNow"], Answer::Refused, &["leaveNow"]);
    assert_eq!(draft, "hello there");
}

#[test]
fn a_text_core_died_with_after_its_chat_was_left_is_the_draft_again() {
    let draft = draft_after("core-died", &["typeOnAndLeave"], Answer::CoreDies, &[]);
    assert_eq!(draft, "hello there");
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
