//! Language a tap reads a voice message in, on real engine (weightless test model): only
//! selected one is a code engine doesn't know, so each of three choices ends its own way.
//! Checked: refused as another. Detected: read (no words from this model). Selected: engine
//! asked for that one, which fails. Earlier transcript outlives both.

// Qt harness allows: unsafe `env::set_var`, borrow_as_ptr.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::path::Path;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;
#[allow(dead_code)]
#[path = "../src/transcripts/store.rs"]
mod store;

const PROBE_QML: &str = r#"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        Transcriber {
            id: transcriber
            enabled: true
            languages: 'xx'
            mode: 2
            power_saving: true
        }
        property bool ran: false
        Transcript {
            id: voice
            account_id: 1
            message_id: 13
            onChanged: {
                if (state === 2) {
                    ran = true
                    if (adding) later.start()
                }
            }
        }
        property bool adding: false
        // Not from within `changed`: setting it changes the transcript.
        Timer { id: later; interval: 0; onTriggered: transcriber.languages = 'xx,en' }
        // Last: a run since last act.
        function report() {
            return voice.state + '|' + (voice.error || voice.text) + (ran ? '|ran' : '')
        }
        function act(what) {
            ran = false
            if (what === 'arrives') {
                transcriber.handle_event(1, 'IncomingMsg', '{"chatId":2,"msgId":13}')
            }
            else if (what === 'checked') voice.transcribe(false)
            else if (what === 'checked, English added in run') {
                adding = true
                voice.transcribe(false)
            }
            else if (what === 'detected') voice.transcribe(true)
            else if (what === 'selected') voice.transcribe_selected()
        }
    }
"#;

/// What engine says of the one selected language.
const UNKNOWN: &str = "6|transcription failed: unknown language in [\"xx\"]|ran";

/// Acts `first`, then per step: waits for `wanted`, records report under label, acts `next`.
/// `earlier`: row in store before. Returns message's row after.
fn run(
    name: &str,
    earlier: Option<&store::Row>,
    first: &'static str,
    expected: &'static [(&'static str, &'static str, &'static str)],
) -> Option<store::Row> {
    let temp = common::temp_tree(name);
    let speech = temp.join("speech");
    std::fs::create_dir_all(&speech).expect("create speech dir");
    std::fs::create_dir_all(temp.join("accounts")).expect("create accounts dir");
    let whisper = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/whisper.cpp");
    let bytes = std::fs::copy(
        whisper.join("models/for-tests-ggml-tiny.bin"),
        speech.join("ggml-small-q5_1.bin"),
    )
    .expect("place test model");
    let rows = speech.join("transcripts.sqlite");
    if let Some(earlier) = earlier {
        let store = store::Store::open(&rows).expect("make store");
        store.put(earlier).expect("earlier transcript");
    }

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", common::fresh_journal(&temp));
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1");
        std::env::set_var("PIIRIT_FAKE_VOICE_FILE", whisper.join("samples/jfk.wav"));
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_SPEECH_LIBS", piirit_speech::BUILT_LIBS);
        std::env::set_var("PIIRIT_SPEECH_MODEL_URL", "http://127.0.0.1:9/none.bin");
        std::env::set_var("PIIRIT_SPEECH_MODEL_SHA256", "00");
        std::env::set_var("PIIRIT_SPEECH_MODEL_BYTES", bytes.to_string());
    }

    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let steps = common::Steps::default();
    // SAFETY for every block: run inside `exec()`; `engine` outlives it.
    let report = move || unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method("report".into(), &[]))
            .unwrap_or_default()
    };
    let act = move |what: &str| unsafe {
        (*engine_ptr).invoke_method("act".into(), &[QString::from(what).to_qvariant()]);
    };

    let mut plan = common::Plan::default();
    plan.after(1, move || act(first));
    for &(label, wanted, next) in expected {
        let s = steps.clone();
        plan.until(1, 20, move |last| {
            let now = report();
            if now.to_string() != wanted && !last {
                return false;
            }
            common::record(&s, label, now);
            if next == "quit" {
                unsafe { (*engine_ptr).quit() };
            } else {
                act(next);
            }
            true
        });
    }
    plan.run();
    engine.exec();

    let steps = steps.borrow();
    for (label, wanted, _) in expected {
        assert_eq!(
            common::value_of(&steps, label),
            *wanted,
            "{label} (state|error or text|ran: 4 no speech, 5 other language, 6 failed). {steps:?}"
        );
    }
    store::Store::open(&rows)
        .expect("open store")
        .get(1, 13)
        .expect("read row")
}

#[test]
fn a_tap_reads_a_voice_message_in_the_language_it_asks_for() {
    run(
        "transcripts-reading",
        None,
        "arrives",
        &[
            ("held by battery saving", "1|", "selected"),
            ("queued one tapped, selected", UNKNOWN, "checked"),
            ("checked", "5||ran", "detected"),
            ("detected", "4||ran", "selected"),
            ("selected", UNKNOWN, "quit"),
        ],
    );
}

/// Model without weights takes speech for English.
#[test]
fn a_language_selected_during_a_run_that_refuses_for_it_counts() {
    run(
        "transcripts-added-in-run",
        None,
        "checked",
        &[
            (
                "English not selected",
                "5||ran",
                "checked, English added in run",
            ),
            ("English added in run", "4||ran", "quit"),
        ],
    );
}

#[test]
fn a_transcript_outlives_a_second_reading_that_brings_no_words() {
    let earlier = store::Row {
        account: 1,
        msg: 13,
        chat: 2,
        state: 3,
        language: "es".into(),
        text: "Hola".into(),
        ..store::Row::default()
    };
    let after = run(
        "transcripts-read-again",
        Some(&earlier),
        "nothing",
        &[
            ("read earlier", "3|Hola", "selected"),
            ("failed", "3|Hola|ran", "detected"),
            ("no speech", "3|Hola|ran", "quit"),
        ],
    )
    .expect("row still there");
    assert_eq!((after.state, after.text.as_str()), (3, "Hola"));
}
