//! Phone set to 12-hour clock: times of day in it, as status bar and Messages show them (#572).
//! Bubble, call page, media list here; list of calls: `qml_calls_page.rs`.

// Qt harness: see qml_media_pages.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader; width: 540; height: 960 }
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
        /// Text of label `name` on `url`, phone's clock set to `clock`.
        function drawn(clock, url, properties, name) {
            Format.lc_timeformat24h = clock
            loader.setSource('', {})
            loader.setSource(url, JSON.parse(properties))
            return text(name)
        }
        function text(name) {
            var label = findIn(loader.item, name)
            return label ? label.text : 'missing:' + name
        }
    }
";

#[test]
fn a_time_of_day_follows_the_phones_clock_setting() {
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("TZ", "UTC");
        std::env::set_var("LC_ALL", "C");
    }
    piirit_shim::register_qml_types();
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));
    // 2023-11-15 14:05 UTC.
    let sent = 1_700_057_100_i64;
    let bubble = serde_json::json!({ "width": 540, "messageText": "x", "sentAt": sent });
    let call = serde_json::json!({ "now": sent * 1000 });
    let mut drawn = |clock: &str, url: &str, properties: &serde_json::Value, label: &str| {
        let args = [clock, url, &properties.to_string(), label]
            .map(|arg| QVariant::from(QString::from(arg)));
        QString::from_qvariant(engine.invoke_method("drawn".into(), &args))
            .map(|value| value.to_string())
            .unwrap_or_default()
    };
    let delegate = common::component_url("MessageDelegate.qml");
    let page = common::page_url("CallPage.qml");
    let shown = ["12", "24"].map(|clock| {
        [
            drawn(clock, &delegate, &bubble, "footerLabel"),
            drawn(clock, &page, &call, "callClock"),
        ]
    });
    assert_eq!(
        shown,
        [["2:05 PM", "2:05 PM"], ["14:05", "14:05"]],
        "bubble, call page: on the 12-hour clock, then on the 24-hour one"
    );
}

#[test]
fn a_voice_message_of_today_is_listed_with_its_time_on_the_phones_clock() {
    let temp = common::temp_tree("twelve-hour-media");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock past 1970")
        .as_secs();
    let sent = now / 86_400 * 86_400 + 14 * 3600 + 5 * 60;
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("TZ", "UTC");
        std::env::set_var("LC_ALL", "C");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_FAKE_SENT_AT", sent.to_string());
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
    let mut caption = String::new();
    let caption_ptr: *mut String = std::ptr::addr_of_mut!(caption);
    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        let properties = r#"{"accountId": 1, "chatId": 2, "kind": "audio"}"#;
        let page = common::page_url("ChatMediaPage.qml");
        let args = ["12", &page, properties, "rowCaption"];
        (*engine_ptr).invoke_method(
            "drawn".into(),
            &args.map(|arg| QVariant::from(QString::from(arg))),
        );
    });
    plan.until(1, 30, move |last| unsafe {
        let text =
            (*engine_ptr).invoke_method("text".into(), &[QString::from("rowCaption").into()]);
        *caption_ptr = QString::from_qvariant(text).unwrap_or_default().to_string();
        let done = last || (*caption_ptr).contains('·');
        if done {
            (*engine_ptr).quit();
        }
        done
    });
    plan.run();
    engine.exec();
    assert_eq!(caption, "Ada Lovelace · 2:05 PM");
}
