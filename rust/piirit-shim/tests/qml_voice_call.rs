//! Call during voice recording (#579): recording ends as call rings, is kept on strip, goes or is
//! discarded only when reader says. No encoder on test runner: strip's recorder replaced by one in
//! QML; that real one lets go of the mic is a device question.

#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::rc::Rc;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// `recorder.rs` as strip sees it: stop is async, `poll` reports once file is finished.
const RECORDER_QML: &str = r"
    import QtQuick 2.0
    QtObject {
        property bool available: true
        property string extension: 'mp3'
        property real limit_bytes: 0
        property int media_quality: 0
        property bool recording: false
        property int duration_ms: 0
        property string path: ''
        property bool finishing: false
        property int stops: 0
        signal recorded(string path)
        signal error(string message)
        function start(to) { path = to; duration_ms = 7000; recording = true }
        function stop() { if (recording && !finishing) { finishing = true; stops += 1 } }
        function cancel() { recording = false; finishing = false }
        function poll() {}
        function finish() { finishing = false; recording = false; recorded(path) }
    }
";

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property QtObject appWindow: QtObject {
            property bool callBusy: false
            property var chatList: null
            property int refusals: 0
            function sayNoSound() { refusals += 1 }
        }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 1, status: PageStatus.Activating })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function settle() { loader.item.status = PageStatus.Active; return 'ok' }
        function leave() { loader.setSource('', {}); return 'ok' }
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
        function bar() { return findIn(loader.item, 'voiceBar') }
        function recorder() { return findIn(bar(), 'recorder') }
        // Picked off attach bar.
        function record() { findIn(loader.item, 'attachBar').picked('voice'); return recorder().path }
        function ring(on) { appWindow.callBusy = on; return 'ok' }
        function refusals() { return '' + appWindow.refusals }
        function finish() { recorder().finish(); return 'ok' }
        function send() { findIn(loader.item, 'sendButton').clicked(null); return 'ok' }
        function drop() { findIn(loader.item, 'cancelRecordingButton').clicked(null); return 'ok' }
        // Recorder running and told to stop; strip up; strip's words; field up; send button lit.
        function state() {
            return [recorder().recording, recorder().stops, bar().shown,
                    findIn(loader.item, 'recordingTime').text,
                    findIn(loader.item, 'messageField').visible,
                    findIn(loader.item, 'sendButton').enabled].join('|')
        }
    }
";

#[derive(Clone, Copy, PartialEq)]
enum Case {
    /// Call over, reader sends.
    Sent,
    /// Call over, reader discards.
    Dropped,
    /// Call over, chat left.
    Left,
    /// Send tapped, call rings before file is finished.
    SendUnderWay,
}

struct Outcome {
    /// Strip while call is on, and once it is over.
    during: String,
    after: String,
    /// Times window was asked to say why nothing starts.
    refusals: String,
    /// Voice messages core got: view type.
    sent: Vec<String>,
    /// Recording's file still there.
    file: bool,
}

const HELD: &str = "false|1|true|Voice message · 0:07|false|true";

#[test]
fn a_call_ends_the_recording_and_the_reader_sends_it_after() {
    let out = run("sent", Case::Sent);
    assert_eq!((out.during.as_str(), out.after.as_str()), (HELD, HELD));
    assert_eq!(out.refusals, "1", "a dead button says nothing");
    assert_eq!(out.sent, vec!["Voice"], "one voice message, after the tap");
    assert!(!out.file, "a sent recording stayed on the phone");
}

#[test]
fn a_recording_ended_by_a_call_can_be_discarded() {
    let out = run("dropped", Case::Dropped);
    assert_eq!(out.during, HELD);
    assert_eq!(
        out.after, "false|1|false|Recording 0:07|true|false",
        "the field did not come back"
    );
    assert!(out.sent.is_empty(), "discarded, yet sent: {:?}", out.sent);
    assert!(!out.file, "a discarded recording stayed on the phone");
}

#[test]
fn a_recording_ended_by_a_call_goes_with_the_chat() {
    let out = run("left", Case::Left);
    assert_eq!(out.during, HELD);
    assert!(out.sent.is_empty(), "nobody tapped send: {:?}", out.sent);
    assert!(
        !out.file,
        "a recording nobody can reach stayed on the phone"
    );
}

#[test]
fn a_recording_already_on_its_way_goes_out() {
    let out = run("under-way", Case::SendUnderWay);
    assert_eq!(out.sent, vec!["Voice"], "send was tapped before the call");
    assert!(
        out.during.starts_with("false|1|false|"),
        "a recording started during the call: {}",
        out.during
    );
}

#[allow(clippy::too_many_lines)]
fn run(name: &str, case: Case) -> Outcome {
    let temp = common::temp_tree(&format!("voice-call-{name}"));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();
    let bar = tree.join("components/VoiceBar.qml");
    let shipped = std::fs::read_to_string(&bar).expect("read VoiceBar.qml");
    let faked = shipped.replacen("VoiceRecorder {", "FakeRecorder {", 1);
    assert_ne!(faked, shipped, "VoiceBar.qml has no recorder to replace");
    std::fs::write(&bar, faked).expect("write VoiceBar.qml");
    std::fs::write(tree.join("components/FakeRecorder.qml"), RECORDER_QML)
        .expect("write FakeRecorder.qml");
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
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
    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method($name.into(), &[$(QVariant::from($arg)),*]);
            QString::from_qvariant(result).unwrap_or_default().to_string()
        }};
    }
    let steps: common::Steps = common::Steps::default();
    let page = common::page_url_in(&tree, "ConversationPage.qml");

    let mut plan = common::Plan::default();
    plan.after(1, move || {
        assert_eq!(call!("load", QString::from(page.as_str())), "ok");
        call!("settle");
    });
    let s = Rc::clone(&steps);
    plan.after(1, move || {
        let path = call!("record");
        std::fs::write(&path, b"not really speech").expect("write recording");
        common::record(&s, "file", path.as_str().into());
        if case == Case::SendUnderWay {
            call!("send");
        }
        call!("ring", true);
        call!("finish");
        // Mic is call's: nothing new starts.
        call!("record");
        common::record(&s, "during", call!("state").as_str().into());
        common::record(&s, "refusals", call!("refusals").as_str().into());
    });
    let s = Rc::clone(&steps);
    plan.after(1, move || {
        call!("ring", false);
        match case {
            Case::Dropped => drop(call!("drop")),
            Case::Left => {
                call!("leave");
                return;
            }
            Case::Sent | Case::SendUnderWay => {}
        }
        common::record(&s, "after", call!("state").as_str().into());
        if case == Case::Sent {
            call!("send");
        }
    });
    plan.after(2, move || engine_handle.quit());
    plan.run();
    engine.exec();

    let steps = steps.borrow();
    let sent = common::calls(&journal)
        .into_iter()
        .filter(|(name, _)| name == "send_msg" || name == "misc_send_msg")
        .map(|(_, params)| {
            params.pointer("/2/viewtype").map_or_else(
                || params.to_string(),
                |kind| kind.as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let file = PathBuf::from(common::value_of(&steps, "file"));
    assert!(file.starts_with::<&Path>(&temp), "no recording was started");
    Outcome {
        during: common::value_of(&steps, "during").to_owned(),
        after: common::value_of(&steps, "after").to_owned(),
        refusals: common::value_of(&steps, "refusals").to_owned(),
        sent,
        file: file.exists(),
    }
}
