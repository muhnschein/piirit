//! Field and bar stay usable while a send is out (#450): sent text and file go once core took
//! them; text typed or file put on bar meanwhile stays, and the file the send has out stays on
//! disk till core answered, also when bar or an unrelated error moves on.

// Qt harness: see qml_conversation_open.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::print_stderr
)]

use std::path::Path;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        Loader { id: loader }
        // Created as pageStack.push does, still on its way in: page hands chat to model on
        // transition to Active.
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 1, status: PageStatus.Activating })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function settle() { loader.item.status = PageStatus.Active; return 'ok' }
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
        // Connected after page's own handler: counts once page's `onSent` ran.
        property int sent: 0
        function watchSent() {
            findIn(loader.item, 'messages').sent.connect(function () { probe.sent += 1 })
            return 'ok'
        }
        function sentCount() { return '' + probe.sent }
        function attach(path) { loader.item.attach(path); return 'ok' }
        function cancelBar() { loader.item.dropAttachment(); return 'ok' }
        // Typed, draft debounce run out.
        function type(text) {
            findIn(loader.item, 'messageField').text = text
            loader.item.storeDraft()
            return 'ok'
        }
        function sendField() { loader.item.sendCurrentText(); return 'ok' }
        // Model error not the send's own, while send is under way.
        function otherError() { findIn(loader.item, 'messages').send_voice(''); return 'ok' }
        // Recording stopped: what voice bar reports.
        function recordVoice(path) { findIn(loader.item, 'voiceBar').recorded(path); return 'ok' }
        function refused() {
            return loader.item.errorMessage.length > 0 && !findIn(loader.item, 'messages').sending
        }
        // As message menu's Edit.
        function edit(body) { loader.item.beginEdit(7, body); return 'ok' }
        function cancelEdit() { loader.item.cancelEdit(); return 'ok' }
        function state() {
            return findIn(loader.item, 'messageField').text + '|' + loader.item.attachmentPath
        }
        function draft() { return findIn(loader.item, 'messages').draft }
    }
";

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    /// Text sent; field replaced meanwhile.
    Typed,
    /// Text sent; more typed after it meanwhile.
    TypedOn,
    /// Text sent; field changed to text starting with it, no space between.
    TypedOnWord,
    /// Text sent with trailing space; more typed after it meanwhile.
    TypedOnSpace,
    /// Text sent; more typed after it, then Edit of an older message begun meanwhile.
    EditBegun,
    /// As `EditBegun`, edit's field then cleared.
    EditCleared,
    /// Text sent; camera photo put on bar meanwhile.
    Attached,
    /// Photo sent with caption; another photo put on bar meanwhile.
    Replaced,
    /// Photo sent with caption; bar cancelled meanwhile.
    Cancelled,
    /// Photo sent with caption, core refuses it; another photo put on bar meanwhile.
    ReplacedRefused,
    /// Voice message sent, photo on bar; bar cancelled meanwhile.
    VoiceBarCancelled,
    /// Voice message sent; unrelated error lands meanwhile.
    VoiceOtherError,
    /// Voice message sent, core refuses it.
    VoiceRefused,
}

/// After the send: field and bar, whether first and second capture are still on disk; and
/// whether first was still on disk while the send was held.
struct Outcome {
    state: String,
    /// Model's draft after the send.
    draft: String,
    /// Field after an edit begun meanwhile was cancelled.
    after_edit: String,
    first_left: bool,
    second_left: bool,
    first_while_held: bool,
}

#[test]
fn text_typed_while_a_message_is_sending_stays_in_the_field() {
    let out = run(Case::Typed);
    assert_eq!(
        out.state, "typed meanwhile|",
        "text typed during the send was cleared with it"
    );
}

#[test]
fn text_typed_after_the_sent_text_stays_without_it() {
    let out = run(Case::TypedOn);
    assert_eq!(
        (out.state.as_str(), out.draft.as_str()),
        ("and this too|", "and this too"),
        "the field or draft kept the sent text, or lost what followed"
    );
}

#[test]
fn text_that_only_starts_with_the_sent_text_stays_whole() {
    let out = run(Case::TypedOnWord);
    assert_eq!(
        out.state, "look at thisbe|",
        "part of a word typed after the send was cut off"
    );
}

#[test]
fn an_edit_begun_while_a_message_is_sending_keeps_its_text_and_drops_the_sent_one() {
    let out = run(Case::EditBegun);
    assert_eq!(
        (
            out.state.as_str(),
            out.draft.as_str(),
            out.after_edit.as_str()
        ),
        ("look at this and more|", "and this too", "and this too"),
        "the edit's text was cut, or the sent text came back as draft"
    );
}

#[test]
fn an_emptied_edit_field_takes_no_draft_when_the_send_goes() {
    let out = run(Case::EditCleared);
    assert_eq!(
        (
            out.state.as_str(),
            out.draft.as_str(),
            out.after_edit.as_str()
        ),
        ("|", "and this too", "and this too"),
        "the draft landed in the edit, or was lost"
    );
}

#[test]
fn text_typed_after_sent_text_ending_in_a_space_stays_without_it() {
    let out = run(Case::TypedOnSpace);
    assert_eq!(out.state, "and this too|", "the field kept the sent text");
}

#[test]
fn a_photo_cancelled_from_the_bar_while_a_voice_message_sends_is_removed() {
    let out = run(Case::VoiceBarCancelled);
    assert_eq!(
        (out.state.as_str(), out.second_left),
        ("|", false),
        "the photo taken off the bar stayed on disk, known to nothing"
    );
}

#[test]
fn a_photo_put_on_the_bar_while_a_message_is_sending_stays() {
    let out = run(Case::Attached);
    let second = capture("second");
    assert_eq!(
        (out.state.as_str(), out.second_left),
        (format!("|{second}").as_str(), true),
        "the photo put on the bar during the send was taken off it or deleted"
    );
}

#[test]
fn a_photo_sending_stays_on_disk_when_another_replaces_it_on_the_bar() {
    let out = run(Case::Replaced);
    let second = capture("second");
    assert!(
        out.first_while_held,
        "the photo being sent was deleted mid-send"
    );
    assert_eq!(
        (out.state.as_str(), out.first_left, out.second_left),
        (format!("|{second}").as_str(), false, true),
        "after the send: sent photo removed, new one on the bar"
    );
}

#[test]
fn a_photo_sending_stays_on_disk_when_the_bar_is_cancelled() {
    let out = run(Case::Cancelled);
    assert!(
        out.first_while_held,
        "the photo being sent was deleted mid-send"
    );
    assert_eq!(
        (out.state.as_str(), out.first_left),
        ("|", false),
        "sent photo removed after"
    );
}

#[test]
fn a_photo_refused_after_another_replaced_it_on_the_bar_is_removed() {
    let out = run(Case::ReplacedRefused);
    let second = capture("second");
    assert!(
        out.first_while_held,
        "the photo being sent was deleted mid-send"
    );
    assert_eq!(
        (out.state.as_str(), out.first_left, out.second_left),
        (format!("look at this|{second}").as_str(), false, true),
        "after the refusal: caption kept, photo off the bar removed, new one on the bar"
    );
}

#[test]
fn a_voice_message_sending_stays_on_disk_through_an_unrelated_error() {
    let out = run(Case::VoiceOtherError);
    assert!(
        out.first_while_held,
        "the voice message was deleted mid-send by another error"
    );
    assert!(!out.first_left, "the sent voice message stayed on disk");
}

#[test]
fn a_voice_message_core_refused_is_removed() {
    let out = run(Case::VoiceRefused);
    assert!(
        out.first_while_held,
        "the voice message was deleted mid-send"
    );
    assert!(
        !out.first_left,
        "the refused voice message stayed on disk, known to nothing"
    );
}

thread_local! {
    static CAPTURES: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// Path of test capture `name` (first, second).
fn capture(name: &str) -> String {
    let dir = CAPTURES.with(|dir| dir.borrow().clone());
    let file = if name == "first" {
        "photo-20261216-101500.jpg"
    } else {
        "photo-20261216-101600.jpg"
    };
    format!("{dir}/{file}")
}

#[allow(clippy::too_many_lines)]
fn run(case: Case) -> Outcome {
    let temp = common::temp_tree(&format!("send-meanwhile-{case:?}"));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let captures = temp.join("cache/piirit/piirit/captures");
    std::fs::create_dir_all(&captures).expect("create captures dir");
    CAPTURES.with(|dir| *dir.borrow_mut() = captures.to_string_lossy().into_owned());
    let voice = captures.join("voice-20261216-101500.m4a");
    let voiced = matches!(
        case,
        Case::VoiceOtherError | Case::VoiceRefused | Case::VoiceBarCancelled
    );
    let first = if voiced {
        voice.to_string_lossy().into_owned()
    } else {
        capture("first")
    };
    let second = capture("second");
    for path in [&first, &second] {
        std::fs::write(path, b"not really media").expect("write capture");
    }
    let tree = common::qml_tree_without_enter_key();
    let gate = temp.join("send-gate");
    std::fs::write(&gate, b"").expect("write send gate");
    let fail = temp.join("fail-once");
    if matches!(case, Case::ReplacedRefused | Case::VoiceRefused) {
        std::fs::write(&fail, b"send_msg").expect("write fail-once");
    }
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
        std::env::set_var("PIIRIT_FAKE_SEND_GATE", &gate);
        std::env::set_var("PIIRIT_FAKE_FAIL_ONCE", &fail);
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
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);
    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method($name.into(), &[$(QVariant::from($arg)),*]);
            QString::from_qvariant(result).map(|value| value.to_string()).unwrap_or_default()
        }};
    }
    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        let url = common::page_url_in(&tree, "ConversationPage.qml");
        (*steps_ptr).push(("load", call!("load", QString::from(url))));
        (*steps_ptr).push(("settle", call!("settle")));
        (*steps_ptr).push(("watch", call!("watchSent")));
    });
    let sent_file = first.clone();
    let second_bar = second.clone();
    plan.after(2, move || unsafe {
        match case {
            Case::VoiceBarCancelled => {
                (*steps_ptr).push((
                    "attach",
                    call!("attach", QString::from(second_bar.as_str())),
                ));
                (*steps_ptr).push((
                    "send",
                    call!("recordVoice", QString::from(sent_file.as_str())),
                ));
            }
            Case::VoiceOtherError | Case::VoiceRefused => {
                (*steps_ptr).push((
                    "send",
                    call!("recordVoice", QString::from(sent_file.as_str())),
                ));
            }
            Case::Replaced | Case::Cancelled | Case::ReplacedRefused => {
                (*steps_ptr).push(("attach", call!("attach", QString::from(sent_file.as_str()))));
                (*steps_ptr).push(("type", call!("type", QString::from("look at this"))));
                (*steps_ptr).push(("send", call!("sendField")));
            }
            _ => {
                // Keyboard leaves a space after a picked word.
                let typed = if case == Case::TypedOnSpace {
                    "look at this "
                } else {
                    "look at this"
                };
                (*steps_ptr).push(("type", call!("type", QString::from(typed))));
                (*steps_ptr).push(("send", call!("sendField")));
            }
        }
    });
    let held = journal;
    let meanwhile = second.clone();
    let first_held = first.clone();
    let mut first_while_held = None;
    let first_while_held_ptr: *mut Option<bool> = std::ptr::addr_of_mut!(first_while_held);
    plan.until(1, 10, move |last| unsafe {
        let asked = common::methods(&held)
            .iter()
            .any(|m| m == "misc_send_msg" || m == "send_msg");
        if !asked && !last {
            return false;
        }
        (*steps_ptr).push(("sent-while-held", call!("sentCount")));
        let step = match case {
            Case::Typed => call!("type", QString::from("typed meanwhile")),
            Case::TypedOn => call!("type", QString::from("look at this and this too")),
            Case::TypedOnWord => call!("type", QString::from("look at thisbe")),
            Case::TypedOnSpace => call!("type", QString::from("look at this and this too")),
            Case::EditBegun | Case::EditCleared => {
                call!("type", QString::from("look at this and this too"));
                let edit = call!("edit", QString::from("look at this and more"));
                if case == Case::EditCleared {
                    call!("type", QString::from(""))
                } else {
                    edit
                }
            }
            Case::VoiceBarCancelled => call!("cancelBar"),
            Case::Attached | Case::Replaced | Case::ReplacedRefused => {
                call!("attach", QString::from(meanwhile.as_str()))
            }
            Case::Cancelled => call!("cancelBar"),
            Case::VoiceOtherError => call!("otherError"),
            Case::VoiceRefused => "ok".to_string(),
        };
        (*steps_ptr).push(("meanwhile", step));
        *first_while_held_ptr = Some(Path::new(&first_held).exists());
        std::fs::remove_file(&gate).expect("open send gate");
        true
    });
    plan.until(1, 10, move |last| unsafe {
        let done = if matches!(case, Case::ReplacedRefused | Case::VoiceRefused) {
            call!("refused") == "true"
        } else {
            call!("sentCount") == "1"
        };
        if !done && !last {
            return false;
        }
        (*steps_ptr).push(("state", call!("state")));
        (*steps_ptr).push(("draft", call!("draft")));
        if matches!(case, Case::EditBegun | Case::EditCleared) {
            (*steps_ptr).push(("cancel-edit", call!("cancelEdit")));
            (*steps_ptr).push(("after-edit", call!("state")));
        }
        (*engine_ptr).quit();
        true
    });
    plan.run();
    engine.exec();
    eprintln!("steps: {steps:?}");
    let held_sent = steps
        .iter()
        .find(|(n, _)| *n == "sent-while-held")
        .map(|(_, v)| v.as_str());
    assert_eq!(held_sent, Some("0"), "send was not held");
    let value = |label: &str| {
        steps
            .iter()
            .find(|(n, _)| *n == label)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let after_edit = value("after-edit");
    let after_edit = after_edit.split('|').next().unwrap_or_default().to_string();
    Outcome {
        state: value("state"),
        draft: value("draft"),
        after_edit,
        first_left: Path::new(&first).exists(),
        second_left: Path::new(&second).exists(),
        first_while_held: first_while_held.unwrap_or(false),
    }
}
