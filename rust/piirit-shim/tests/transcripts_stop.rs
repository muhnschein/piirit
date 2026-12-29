//! Running transcription and settings, on real engine (weightless test model): switched to
//! Never or off, it stops and does not come back; unplugged while charging mode, it waits and
//! goes on once plugged in.

// Qt harness allows: unsafe `env::set_var`, borrow_as_ptr.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

use std::path::Path;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r#"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property int untranscribed: -1
        Transcriber {
            id: transcriber
            enabled: true
            mode: 2
            battery_level: 100
            onStore_changed: count_chat(1, 2)
            onChat_counted: untranscribed = count
        }
        Transcript { id: voice; account_id: 1; message_id: 13 }
        Connections {
            target: core
            onStatus_changed: if (core.status === 'ready') transcriber.count_chat(1, 2)
        }
        // State, then voice messages neither queued, running nor transcribed.
        function report() { return voice.state + '|' + untranscribed }
        function act(what) {
            var words = what.split(', ')
            for (var i = 0; i < words.length; i++) {
                if (words[i] === 'arrives') {
                    transcriber.handle_event(1, 'IncomingMsg', '{"chatId":2,"msgId":13}')
                }
                else if (words[i] === 'never') transcriber.mode = 0
                else if (words[i] === 'while charging') transcriber.mode = 1
                else if (words[i] === 'always') transcriber.mode = 2
                else if (words[i] === 'plug') transcriber.charging = true
                else if (words[i] === 'unplug') transcriber.charging = false
                else if (words[i] === 'tap') voice.transcribe(true)
                else if (words[i] === 'off') transcriber.enabled = false
                else if (words[i] === 'on') transcriber.enabled = true
            }
        }
    }
"#;

/// jfk.wav (16 kHz mono 16-bit, 78-byte header) over and over: five minutes, so a run lasts
/// till it is stopped.
fn long_voice(whisper: &Path, to: &Path) {
    const HEADER: usize = 78;
    let short = std::fs::read(whisper.join("samples/jfk.wav")).expect("read jfk.wav");
    let sound = short[HEADER..].repeat(30);
    let bytes = u32::try_from(sound.len()).expect("fits");
    let mut long = short[..HEADER].to_vec();
    long[4..8].copy_from_slice(&(bytes + 70).to_le_bytes());
    long[74..78].copy_from_slice(&bytes.to_le_bytes());
    long.extend_from_slice(&sound);
    std::fs::write(to, long).expect("write long voice message");
}

#[test]
fn a_stopped_transcription_stays_stopped_and_a_paused_one_goes_on() {
    let temp = common::temp_tree("transcripts-stop");
    let speech = temp.join("speech");
    std::fs::create_dir_all(&speech).expect("create speech dir");
    std::fs::create_dir_all(temp.join("accounts")).expect("create accounts dir");
    let whisper = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/whisper.cpp");
    let bytes = std::fs::copy(
        whisper.join("models/for-tests-ggml-tiny.bin"),
        speech.join("ggml-small-q5_1.bin"),
    )
    .expect("place test model");
    let voice = temp.join("voice.wav");
    long_voice(&whisper, &voice);

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", common::fresh_journal(&temp));
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_FAKE_VOICE_FILE", &voice);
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
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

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

    // Each step: wait for `wanted`, record report under `label`, then `next` actions.
    // 0 none, 1 queued, 2 running.
    let expected = [
        ("nothing yet", "0|1", "arrives"),
        ("always: runs", "2|0", "never"),
        ("never: dropped", "0|1", "always"),
        (
            "always again: still dropped",
            "0|1",
            "while charging, plug, arrives",
        ),
        ("plugged in: runs", "2|0", "unplug"),
        ("unplugged: waits", "1|0", "plug"),
        ("plugged in again: goes on", "2|0", "unplug, never"),
        ("paused, then dropped", "0|1", "tap"),
        ("tapped: runs", "2|0", "off, on"),
        ("off and on: dropped", "0|1", "quit"),
    ];
    let mut plan = common::Plan::default();
    for (label, wanted, next) in expected {
        let s = steps.clone();
        plan.until(1, 10, move |last| {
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
            wanted,
            "{label} (state|voice messages left to transcribe). {steps:?}"
        );
    }
}
