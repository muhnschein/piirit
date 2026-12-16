//! Voice message or one-off location sent while caption typed and photo on bar: both stay (#399).
//! Neither send takes field or bar; reply it went out under is gone. Send from field takes all
//! three, also when another send is tried or error lands while it is under way; reply begun mid-send stays. Shared
//! file refused on its own stays on bar, not retried.

// Qt harness: see qml_conversation_open.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::path::Path;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        // Silica's `pageStack` as far as location dialog needs it: hands back dialog.
        property QtObject pageStack: QtObject {
            function push(page, properties) { return dialog }
        }
        QtObject {
            id: dialog
            signal locationPicked(real latitude, real longitude)
            signal sharingPicked(int seconds)
        }
        Loader { id: loader }
        // Created as pageStack.push does, still on its way in: page hands chat to model on
        // transition to Active. `shared`: file handed over, to go on its own.
        function load(url, shared) {
            loader.setSource('', {})
            var properties = { accountId: 1, chatId: 1, status: PageStatus.Activating }
            if (shared.length > 0) {
                properties.sharedFile = shared
                properties.sendShared = true
            }
            loader.setSource(url, properties)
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
        function type(text) { findIn(loader.item, 'messageField').text = text; return 'ok' }
        // As message's menu begins a reply.
        function reply() {
            findIn(loader.item, 'messages').quoted_message_id = 1
            loader.item.replyBody = 'the message replied to'
            loader.item.replyAuthor = 'Anna'
            return 'ok'
        }
        function sendField() { loader.item.sendCurrentText(); return 'ok' }
        // Model error not the send's own, while send is under way.
        function otherError() { findIn(loader.item, 'messages').send_voice(''); return 'ok' }
        // Recording stopped: what voice bar reports.
        function recordVoice(path) { findIn(loader.item, 'voiceBar').recorded(path); return 'ok' }
        // Place picked in dialog the attach tray opens.
        function pickPlace() {
            loader.item.pickLocation()
            dialog.locationPicked(60.1695, 24.9354)
            return 'ok'
        }
        function state() {
            return [findIn(loader.item, 'messageField').text, loader.item.attachmentPath,
                    loader.item.replyBody, findIn(loader.item, 'messages').quoted_message_id].join('|')
        }
        function refused() {
            var messages = findIn(loader.item, 'messages')
            return loader.item.errorMessage.length > 0 && !messages.sending ? 'true' : 'false'
        }
        function sharedState() {
            return [loader.item.sendWhenReady, loader.item.attachmentPath].join('|')
        }
    }
";

/// What test does once page is up.
#[derive(Clone, Copy, PartialEq)]
enum Case {
    /// Photo, caption, reply; voice message recorded.
    Voice,
    /// Photo, caption, reply; place picked.
    Location,
    /// Photo, caption, reply; send button.
    Field,
    /// Caption, reply, no photo; send button.
    FieldText,
    /// As `Field`; while core holds send, voice message tried (refused) and unrelated model error
    /// lands.
    FieldPastError,
    /// Text sent, core holds it; reply begun meanwhile.
    ReplyMidSend,
    /// Shared file to go on its own; model refuses it at once (no path in it).
    SharedRefused,
    /// Shared photo to go on its own; core answers error.
    SharedFailed,
}

/// Page and core after case ran.
struct Outcome {
    /// `field|bar|reply|quote`, or `sendWhenReady|bar` for shared cases.
    state: String,
    /// Photo path if file still on disk, else `gone`.
    photo_left: String,
    /// Send calls core saw.
    sends: Vec<String>,
    /// Sends page heard of when other error landed.
    sent_at_error: String,
}

#[test]
fn a_voice_message_leaves_the_caption_and_the_photo() {
    let out = run("voice", Case::Voice);
    assert_eq!(out.sends, vec!["send_msg"], "one voice message, no photo");
    assert_eq!(
        out.state,
        format!("look at this|{}||0", out.photo_left),
        "sending a voice message emptied the caption or the bar, neither of which it sent, or kept \
         the reply it went out under"
    );
}

#[test]
fn a_location_leaves_the_caption_and_the_photo() {
    let out = run("location", Case::Location);
    assert_eq!(out.sends, vec!["misc_send_msg"], "one location, no photo");
    assert_eq!(
        out.state,
        format!("look at this|{}||0", out.photo_left),
        "sending a location emptied the caption or the bar, neither of which it sent, or kept the \
         reply it went out under"
    );
}

#[test]
fn a_caption_sent_with_the_photo_takes_caption_photo_and_reply() {
    let out = run("field", Case::Field);
    assert_eq!(out.sends, vec!["send_msg"], "one photo");
    assert_eq!(
        (out.state, out.photo_left),
        ("|||0".to_string(), "gone".to_string()),
        "a sent caption, its photo or its reply stayed, or the sent capture stayed on disk"
    );
}

#[test]
fn a_text_sent_takes_the_field_and_the_reply() {
    let out = run("text", Case::FieldText);
    assert_eq!(out.sends, vec!["misc_send_msg"], "one text");
    assert_eq!(out.state, "|||0", "a sent text or its reply stayed");
}

#[test]
fn another_send_or_error_during_a_send_does_not_keep_what_it_sent() {
    let out = run("past-error", Case::FieldPastError);
    assert_eq!(
        out.sent_at_error, "0",
        "the other error did not land while the send was held"
    );
    assert_eq!(out.sends, vec!["send_msg"], "one photo");
    assert_eq!(
        (out.state, out.photo_left),
        ("|||0".to_string(), "gone".to_string()),
        "a send tried or an error landing while one was under way made the page forget what it \
         took"
    );
}

#[test]
fn a_reply_begun_while_a_text_goes_stays() {
    let out = run("reply-mid-send", Case::ReplyMidSend);
    assert_eq!(
        out.sent_at_error, "0",
        "the reply was not begun while the send was held"
    );
    assert_eq!(out.sends, vec!["misc_send_msg"], "one text");
    assert_eq!(
        out.state, "||the message replied to|1",
        "a reply begun while a text without one was on its way went from the bar"
    );
}

#[test]
fn a_shared_file_refused_at_once_waits_on_the_bar() {
    let out = run("shared-refused", Case::SharedRefused);
    assert!(
        out.sends.is_empty(),
        "nothing reached core: {:?}",
        out.sends
    );
    assert_eq!(
        out.state, "false|file://",
        "a shared file the model refused is still set to go on its own, or left the bar"
    );
}

#[test]
fn a_shared_file_core_refused_waits_on_the_bar() {
    let out = run("shared-failed", Case::SharedFailed);
    assert_eq!(out.sends, vec!["send_msg"], "one try");
    assert_eq!(
        out.state,
        format!("false|{}", out.photo_left),
        "a shared file core refused is still set to go on its own, or left the bar or the disk"
    );
}

/// Page up, case played, page and core read back.
#[allow(clippy::too_many_lines)]
fn run(name: &str, case: Case) -> Outcome {
    let temp = common::temp_tree(&format!("send-keeps-bar-{name}"));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // Camera photo: lives among captures, which a send of it discards.
    let captures = temp.join("cache/piirit/piirit/captures");
    std::fs::create_dir_all(&captures).expect("create captures dir");
    let photo = captures.join("photo-20261214-101500.jpg");
    std::fs::write(&photo, b"not really a jpeg").expect("write photo");
    let tree = common::qml_tree_without_enter_key();
    // Held send: core keeps its answer while this file is there.
    let gate = temp.join("send-gate");
    if matches!(case, Case::FieldPastError | Case::ReplyMidSend) {
        std::fs::write(&gate, b"").expect("write send gate");
    }
    let fail = temp.join("fail-once");
    if case == Case::SharedFailed {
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
    let photo_path = photo.to_string_lossy().into_owned();
    let voice_path = temp.join("voice.m4a").to_string_lossy().into_owned();
    let shared = match case {
        Case::SharedRefused => "file://".to_string(),
        Case::SharedFailed => photo_path.clone(),
        _ => String::new(),
    };
    let shared_case = matches!(case, Case::SharedRefused | Case::SharedFailed);
    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        let url = common::page_url_in(&tree, "ConversationPage.qml");
        (*steps_ptr).push((
            "load",
            call!("load", QString::from(url), QString::from(shared.as_str())),
        ));
        (*steps_ptr).push(("settle", call!("settle")));
        (*steps_ptr).push(("watch", call!("watchSent")));
    });
    if !shared_case {
        let attached = photo_path.clone();
        plan.after(2, move || unsafe {
            if matches!(
                case,
                Case::Voice | Case::Location | Case::Field | Case::FieldPastError
            ) {
                (*steps_ptr).push(("attach", call!("attach", QString::from(attached.as_str()))));
            }
            (*steps_ptr).push(("type", call!("type", QString::from("look at this"))));
            if case != Case::ReplyMidSend {
                (*steps_ptr).push(("reply", call!("reply")));
            }
            let started = match case {
                Case::Voice => call!("recordVoice", QString::from(voice_path.as_str())),
                Case::Location => call!("pickPlace"),
                _ => call!("sendField"),
            };
            (*steps_ptr).push(("send", started));
        });
    }
    if matches!(case, Case::FieldPastError | Case::ReplyMidSend) {
        let held = journal.clone();
        let voice_meanwhile = temp
            .join("voice-meanwhile.m4a")
            .to_string_lossy()
            .into_owned();
        plan.until(1, 10, move |last| unsafe {
            let asked = common::methods(&held)
                .iter()
                .any(|method| method == "send_msg" || method == "misc_send_msg");
            if !asked && !last {
                return false;
            }
            (*steps_ptr).push(("sent-at-error", call!("sentCount")));
            if case == Case::FieldPastError {
                (*steps_ptr).push((
                    "voice-meanwhile",
                    call!("recordVoice", QString::from(voice_meanwhile.as_str())),
                ));
                (*steps_ptr).push(("other-error", call!("otherError")));
            } else {
                (*steps_ptr).push(("reply", call!("reply")));
            }
            std::fs::remove_file(&gate).expect("open send gate");
            true
        });
    }
    plan.until(1, 10, move |last| unsafe {
        let done = if shared_case {
            call!("refused") == "true"
        } else {
            call!("sentCount") == "1"
        };
        if !done && !last {
            return false;
        }
        (*steps_ptr).push(("done", done.to_string()));
        let state = if shared_case {
            call!("sharedState")
        } else {
            call!("state")
        };
        (*steps_ptr).push(("state", state));
        (*engine_ptr).quit();
        true
    });
    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    assert_eq!(
        value("done"),
        "true",
        "the send never came back, or was never refused. steps: {steps:?}"
    );
    let sends = common::methods(&journal)
        .into_iter()
        .filter(|method| method == "send_msg" || method == "misc_send_msg")
        .collect();
    let photo_left = if Path::new(&photo_path).exists() {
        photo_path
    } else {
        "gone".to_string()
    };
    Outcome {
        state: value("state"),
        photo_left,
        sends,
        sent_at_error: value("sent-at-error"),
    }
}
