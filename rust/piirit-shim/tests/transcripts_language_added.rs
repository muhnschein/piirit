//! Voice message refused as in a language not selected, once that language is: refusal goes,
//! message counts as left to transcribe, and is taken up with older ones or on its next
//! change, also when added while older ones are looked for. Same for refusals an earlier
//! version left. Engine stubbed: runs end failed.

// Qt harness allows: unsafe `env::set_var`, borrow_as_ptr.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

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
        property int untranscribed: -1
        Transcriber {
            id: transcriber
            enabled: true
            languages: 'en'
            mode: 2
            charging: true
            battery_level: 100
            onStore_changed: count_chat(1, 2)
            onChat_counted: untranscribed = count
        }
        Connections {
            target: core
            onStatus_changed: if (core.status === 'ready') transcriber.count_chat(1, 2)
        }
        Transcript { id: spanish; account_id: 1; message_id: 13 }
        Transcript { id: german; account_id: 2; message_id: 13 }
        Transcript { id: english; account_id: 3; message_id: 13 }
        Transcript { id: french; account_id: 4; message_id: 13 }
        // States, then voice messages left to transcribe in Spanish one's chat.
        function report() {
            return [spanish.state, german.state, english.state, french.state].join()
                + '|' + untranscribed
        }
        function act(what) {
            if (what === 'changes') {
                transcriber.handle_event(1, 'MsgsChanged', '{"chatId":2,"msgId":13}')
            }
            else if (what === 'add Spanish') transcriber.languages = 'en,es'
            else if (what === 'older on') transcriber.older = true
            else if (what === 'add French') transcriber.languages = 'en,es,fr'
            else if (what === 'add German') transcriber.languages = 'en,es,fr,de'
        }
    }
"#;

#[test]
#[allow(clippy::too_many_lines)]
fn a_refused_voice_message_is_taken_up_once_its_language_is_selected() {
    let temp = common::temp_tree("transcripts-language-added");
    let speech = temp.join("speech");
    std::fs::create_dir_all(&speech).expect("create speech dir");
    std::fs::create_dir_all(temp.join("accounts")).expect("create accounts dir");
    std::fs::write(speech.join("ggml-small-q5_1.bin"), [0_u8; 16]).expect("place model");
    {
        let store = store::Store::open(&speech.join("transcripts.sqlite")).expect("make store");
        for (account, language) in [(1, "es"), (2, "de"), (3, "en"), (4, "fr")] {
            let refused = store::Row {
                account,
                msg: 13,
                chat: 2,
                state: 5,
                language: language.into(),
                ..store::Row::default()
            };
            store.put(&refused).expect("refused voice message");
        }
    }

    let journal = common::fresh_journal(&temp);
    let hold = temp.join("hold");
    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_FAKE_HOLD", &hold);
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1,2,3,4");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_SPEECH_LIBS", temp.join("no-libs"));
        std::env::set_var("PIIRIT_SPEECH_MODEL_URL", "http://127.0.0.1:9/none.bin");
        std::env::set_var("PIIRIT_SPEECH_MODEL_SHA256", "00");
        std::env::set_var("PIIRIT_SPEECH_MODEL_BYTES", "16");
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

    // Each step: wait for `wanted`, record report under `label`, then `next` action.
    // 0 none, 5 other language, 6 failed.
    let expected = [
        ("English selected", "5,5,0,5|0", "changes"),
        ("refused, changed", "5,5,0,5|0", "add Spanish"),
        ("Spanish added", "0,5,0,5|1", "changes"),
        ("changed again", "6,5,0,5|0", "older on"),
        ("older ones too", "6,5,6,5|0", "add French"),
        ("French added", "6,5,6,0|0", "add German"),
        ("German added meanwhile", "6,0,6,0|0", "look on"),
        ("both taken up", "6,6,6,6|0", "quit"),
    ];
    // Looking for older ones is past German's profile, held at French one's.
    let looked = move || {
        common::calls(&journal)
            .iter()
            .any(|(name, params)| name == "get_messages" && params[0] == 4)
    };
    let mut plan = common::Plan::default();
    for (label, wanted, next) in expected {
        let (s, hold, looked) = (steps.clone(), hold.clone(), looked.clone());
        plan.until(1, 15, move |last| {
            let now = report();
            let ready = now.to_string() == wanted && (label != "French added" || looked());
            if !ready && !last {
                return false;
            }
            match next {
                "add French" => std::fs::write(&hold, "get_messages").expect("hold"),
                "look on" => std::fs::remove_file(&hold).expect("let go"),
                _ => (),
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
            "{label} (states of Spanish, German, English, French one|left to transcribe). {steps:?}"
        );
    }
}
