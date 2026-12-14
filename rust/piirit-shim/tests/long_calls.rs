//! Core calls that answer only when their work ends outlast the call cap: backup write,
//! second-device offer, takeover from a device or a file. Capped one reported failure while core
//! went on, and a failed takeover removed the account core was importing into.
//!
//! Cap shortened to [`CAP`] for this process; fake core holds each call on
//! `PIIRIT_FAKE_SLOW_GATE` till test has waited well past it.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::time::Duration;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Cap for this test: several fake answers under load, short of [`PAST_CAP`].
const CAP: Duration = Duration::from_secs(2);

/// Wait, s, once long calls reached core, before letting them end.
const PAST_CAP: u64 = 5;

/// Records each outcome; Qt 5.6 dialect.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        id: root
        property string wrote: ''
        property string writeErrors: ''
        property int takenCount: 0
        property string offerErrors: ''
        property int restored: 0
        property string restoreFailures: ''
        property string refusals: ''
        Backup {
            id: backup
            account_id: 1
            onWritten: wrote = path
            onError: writeErrors = writeErrors + message + '|'
        }
        SecondDevice {
            id: device
            account_id: 2
            onTaken: takenCount = takenCount + 1
            onStalled: offerErrors = offerErrors + 'stalled|'
            onError: offerErrors = offerErrors + message + '|'
        }
        Connections {
            target: core
            onCore_event: {
                backup.handle_event(context_id, kind, payload_json)
                device.handle_event(context_id, kind, payload_json)
            }
            onProfile_restored: restored = restored + 1
            onRestore_failed: restoreFailures = restoreFailures + message + '|'
            onRestore_refused: refusals = refusals + reason + '|'
        }
        function write(folder) { backup.write(folder); return 'ok' }
        function offer() { device.offer(); return 'ok' }
        function offerShows() { return device.running + '/' + (device.code !== '') }
        function summary() {
            return 'wrote=' + wrote + ' writeErrors=' + writeErrors
                + ' taken=' + takenCount + ' offerErrors=' + offerErrors
                + ' restored=' + restored + ' restoreFailures=' + restoreFailures
                + ' refusals=' + refusals
        }
        function get(property) { return '' + root[property] }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn backup_offer_and_takeover_outlast_the_call_cap() {
    let temp = common::temp_tree("long-calls");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // `slow` in folder and source: fake core holds them on gate.
    let folder = temp.join("slow-Documents");
    let file = temp.join("slow-backup.tar");
    let gate = temp.join("slow-gate");
    std::fs::write(&gate, "").expect("write the gate file");

    // SAFETY: single-threaded; set before Qt init and server spawn.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1,2");
        // Device turns up at once, has profile once gate goes.
        std::env::set_var("PIIRIT_FAKE_TAKEN", "2");
        std::env::set_var("PIIRIT_FAKE_SLOW_GATE", &gate);
    }
    deltachat_jsonrpc::set_call_timeout(CAP);

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let core_ptr: QPointer<DeltaChatCore> = QPointer::from(core_box.pinned().borrow());
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut offer_shows = String::new();
    let offer_shows_ptr: *mut String = std::ptr::addr_of_mut!(offer_shows);

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let mut plan = common::Plan::default();

    let write_to = QString::from(folder.to_string_lossy().into_owned());
    let device = core_ptr.clone();
    plan.after(1, move || unsafe {
        call!("write", write_to);
        call!("offer");
        if let Some(this) = device.as_pinned() {
            this.borrow_mut()
                .restore_from_device(QString::from("DCBACKUP2:slow.example"));
        }
    });

    let sent = journal.clone();
    plan.until(1, 30, move |last| {
        let methods = common::methods(&sent);
        ["export_backup", "provide_backup", "get_backup"]
            .iter()
            .all(|name| methods.iter().any(|method| method == name))
            || last
    });

    // Code still up past cap: offer alive.
    let first_gate = gate.clone();
    plan.after_busy(PAST_CAP, move || unsafe {
        *offer_shows_ptr = call!("offerShows");
        let _ = std::fs::remove_file(&first_gate);
    });

    plan.until(1, 30, move |last| unsafe {
        (call!("get", QString::from("wrote")) != ""
            && call!("get", QString::from("takenCount")) != "0"
            && call!("get", QString::from("restored")) != "0")
            || last
    });

    let file_gate = gate.clone();
    let from_file = core_ptr;
    let file_path = QString::from(file.to_string_lossy().into_owned());
    plan.after(1, move || {
        std::fs::write(&file_gate, "").expect("write the gate file");
        if let Some(this) = from_file.as_pinned() {
            this.borrow_mut().restore_from_file(file_path);
        }
    });

    let imported = journal.clone();
    plan.until(1, 30, move |last| {
        common::methods(&imported)
            .iter()
            .any(|method| method == "import_backup")
            || last
    });

    let last_gate = gate.clone();
    plan.after_busy(PAST_CAP, move || {
        let _ = std::fs::remove_file(&last_gate);
    });

    plan.until(1, 30, move |last| unsafe {
        call!("get", QString::from("restored")) == "2" || last
    });

    plan.after(1, move || unsafe {
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let summary = QString::from_qvariant(engine.invoke_method("summary".into(), &[]))
        .map(|value| value.to_string())
        .unwrap_or_default();
    let methods = common::methods(&journal);
    let context = format!("{summary}\noffer past cap: {offer_shows}\ncalls: {methods:?}");

    let tar = folder.join("delta-chat-2026-01-01-1.tar");
    assert!(
        summary.contains(&format!("wrote={} writeErrors= ", tar.display())),
        "backup write did not end in its file. {context}"
    );
    assert_eq!(offer_shows, "true/true", "offer ended at cap. {context}");
    assert!(
        summary.contains("taken=1 offerErrors= "),
        "device did not get profile. {context}"
    );
    assert!(
        summary.ends_with("restored=2 restoreFailures= refusals="),
        "takeover from device and file did not both land. {context}"
    );
    // Nobody gave up: core never told to stop, no account removed under import.
    for gone in ["stop_ongoing_process", "remove_account"] {
        assert!(
            !methods.iter().any(|method| method == gone),
            "{gone} called. {context}"
        );
    }
}
