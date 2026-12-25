//! Audio page's "Transcribe N voice messages" follows the app's own `Transcriber`: gone while
//! the voice message is queued and once it has an outcome, back when it leaves the queue
//! without one. Engine stubbed: runs end failed, which counts as an outcome.
//! Page's other cases, with a stand-in: `qml_chat_media_transcribe.rs`.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r#"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        width: 540; height: 960
        property int changes: 0
        Transcriber {
            id: real
            enabled: true; languages: 'en'; mode: 1
            onStore_changed: changes += 1
        }
        Loader { id: loader; width: 540; height: 960 }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 2, kind: 'audio', transcriber: real })
        }
        function findIn(node, name) {
            if (!node || node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                    ? findIn(node.contentItem, name) : null
        }
        // Drawn state of voice message, then pulley's words.
        function report() {
            var voice = findIn(loader.item, 'voiceTranscript')
            var menu = findIn(loader.item, 'transcribePulley')
            return (voice ? (voice.transcriptState === 1 ? 'queued' : voice.drawn) : 'no row') + '|'
                    + (menu.visible ? findIn(menu, 'transcribeChatItem').text : 'hidden')
        }
        function told() { return '' + changes }
        function act(what) {
            changes = 0
            if (what === 'arrives') {
                real.handle_event(1, 'IncomingMsg', '{"chatId":2,"msgId":13}')
            } else if (what === 'cancel') {
                findIn(loader.item, 'voiceTranscript').source.cancel()
            } else if (what === 'only by tap') {
                real.mode = 0
            } else if (what === 'while charging') {
                real.mode = 1
            } else if (what === 'pull') {
                findIn(loader.item, 'transcribeChatItem').clicked()
            }
        }
    }
"#;

const OFFERED: &str = "Transcribe 1 voice message(s)";

#[test]
fn the_pulley_follows_the_apps_transcriber() {
    let temp = common::temp_tree("chat-media-transcriber");
    let speech = temp.join("speech");
    std::fs::create_dir_all(&speech).expect("create speech dir");
    std::fs::create_dir_all(temp.join("accounts")).expect("create accounts dir");
    std::fs::write(speech.join("ggml-small-q5_1.bin"), [0_u8; 16]).expect("place model");
    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", common::fresh_journal(&temp));
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_SPEECH_LIBS", temp.join("no-libs"));
        std::env::set_var("PIIRIT_SPEECH_MODEL_URL", "http://127.0.0.1:9/none.bin");
        std::env::set_var("PIIRIT_SPEECH_MODEL_SHA256", "00");
        std::env::set_var("PIIRIT_SPEECH_MODEL_BYTES", "16");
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
    let steps = common::Steps::default();
    // SAFETY for every block: run inside `exec()`; `engine` outlives it.
    let call = move |name: &str| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), &[])).unwrap_or_default()
    };
    let act = move |what: &str| unsafe {
        (*engine_ptr).invoke_method("act".into(), &[QString::from(what).to_qvariant()]);
    };

    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        let page = QString::from(common::page_url("ChatMediaPage.qml"));
        (*engine_ptr).invoke_method("load".into(), &[page.into()]);
    });
    // Each step: wait for `wanted`, record report under `label`, then `next` action.
    let expected = [
        ("nothing yet", format!("ready|{OFFERED}"), "arrives"),
        ("arrival queued", "queued|hidden".to_owned(), "only by tap"),
        (
            "arrival dropped",
            format!("ready|{OFFERED}"),
            "while charging",
        ),
        ("nothing queued", format!("ready|{OFFERED}"), "arrives"),
        ("queued again", "queued|hidden".to_owned(), "cancel"),
        ("cancelled", format!("ready|{OFFERED}"), "pull"),
        ("tapped and ended", "failed|hidden".to_owned(), "quit"),
    ];
    for (label, wanted, next) in expected.clone() {
        let s = steps.clone();
        plan.until(1, 20, move |last| {
            let now = call("report").to_string();
            if now != wanted && !last {
                return false;
            }
            common::record(&s, label, now.into());
            if next != "quit" {
                act(next);
            }
            true
        });
    }
    // Once queued, once its outcome is stored.
    let s = steps.clone();
    plan.until(1, 20, move |last| {
        let told = call("told");
        if told.to_string() != "2" && !last {
            return false;
        }
        common::record(&s, "told", told);
        unsafe { (*engine_ptr).quit() };
        true
    });
    plan.run();
    engine.exec();

    let steps = steps.borrow();
    for (label, wanted, _) in &expected {
        assert_eq!(
            common::value_of(&steps, label),
            wanted,
            "{label}: the pulley (after |) does not say what is left to transcribe. {steps:?}"
        );
    }
    assert_eq!(
        common::value_of(&steps, "told"),
        "2",
        "the page is not told both when a voice message is queued and when it ended. {steps:?}"
    );
}
