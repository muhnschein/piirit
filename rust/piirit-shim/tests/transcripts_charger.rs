//! What a queued voice message says it waits for, app's `Transcriber` and Audio page: the
//! charger if it runs only there, older ones also under "Always" (#594).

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
        // While charging, new ones only. On battery at 80 %.
        Transcriber {
            id: real; enabled: true; languages: 'en'; mode: 1; older: false
            charging: false; battery_level: 80
        }
        Loader { id: loader; width: 540; height: 960 }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 2, kind: 'audio', transcriber: real })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function findIn(node, name) {
            if (!node || node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node ? findIn(node.contentItem, name) : null
        }
        // Drawn state|button|runs only on charger.
        function report() {
            var v = findIn(loader.item, 'voiceTranscript')
            return v ? v.drawn + '|' + v.buttonText + '|' + v.needsCharger : 'none'
        }
        function act(what) {
            if (what === 'arrives') {
                real.handle_event(1, 'IncomingMsg', '{"chatId":2,"msgId":13}')
            } else if (what === 'always, saving') { real.power_saving = true; real.mode = 2 }
            else if (what === 'never, not saving') { real.mode = 0; real.power_saving = false }
            else if (what === 'always, older') { real.mode = 2; real.older = true }
            else if (what === 'plug') { real.charging = true }
        }
    }
"#;

#[test]
fn a_queued_voice_message_says_that_it_waits_for_the_charger() {
    let temp = common::temp_tree("transcripts-charger");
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
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1");
        // No engine: a run ends at once, as failed.
        std::env::set_var("PIIRIT_SPEECH_LIBS", temp.join("no-libs"));
        std::env::set_var("PIIRIT_SPEECH_MODEL_URL", "http://127.0.0.1:9/none.bin");
        std::env::set_var("PIIRIT_SPEECH_MODEL_SHA256", "00");
        std::env::set_var("PIIRIT_SPEECH_MODEL_BYTES", "16");
    }
    piirit_shim::register_qml_types();
    let core = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(&*common::stubs_dir().to_string_lossy()));
    engine.set_object_property("core".into(), core.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core.pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let steps = common::Steps::default();
    let mut plan = common::Plan::default();
    let s = steps.clone();
    plan.after(1, move || {
        let page = QString::from(common::page_url("ChatMediaPage.qml"));
        // SAFETY: runs inside `exec()`; `engine` outlives it. Same below.
        let loaded = unsafe { (*engine_ptr).invoke_method("load".into(), &[page.into()]) };
        common::record(
            &s,
            "load",
            QString::from_qvariant(loaded).unwrap_or_default(),
        );
    });
    // Each step: wait for `wanted`, record report under `label`, then act.
    let expected = [
        ("fresh", "ready|Transcribe|false", "arrives"),
        (
            "new, while charging",
            "charger|Transcribe now|true",
            "always, saving",
        ),
        (
            "new, always",
            "saving|Transcribe now|false",
            "never, not saving",
        ),
        ("never: dropped", "ready|Transcribe|false", "always, older"),
        ("older, always", "charger|Transcribe now|true", "plug"),
        ("charger in: it ran", "failed|Try again|false", "quit"),
    ];
    for (label, wanted, next) in expected {
        let s = steps.clone();
        plan.until(1, 20, move |last| {
            let now = unsafe { (*engine_ptr).invoke_method("report".into(), &[]) };
            let now = QString::from_qvariant(now).unwrap_or_default();
            if now.to_string() != wanted && !last {
                return false;
            }
            common::record(&s, label, now);
            unsafe {
                if next == "quit" {
                    (*engine_ptr).quit();
                } else {
                    (*engine_ptr).invoke_method("act".into(), &[QString::from(next).to_qvariant()]);
                }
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
            "{label} (drawn|button|runs only on charger). {steps:?}"
        );
    }
}
