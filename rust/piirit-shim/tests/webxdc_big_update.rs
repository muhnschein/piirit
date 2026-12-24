//! App's update as big as core allows (a GIF in a post) reaches core; one refused is said to page
//! (#587: over 512 KiB lost in silence).

// Qt harness: see webxdc_app.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;
use common::http;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string log: ''
        WebxdcApp { id: app; account_id: 1; message_id: 5; onError: log += message; onNot_sent: log += 'not sent;' }
        Component.onCompleted: { app.reload(); app.start() }
        function url() { return app.url }
        function said() { return log }
    }
";

#[test]
fn an_update_reaches_core_or_the_page_is_told() {
    let temp = common::temp_tree("webxdc-big-update");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
        std::env::set_var("XDG_DATA_HOME", temp.join("data"));
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut seen: Vec<String> = Vec::new();
    let seen_ptr: *mut Vec<String> = std::ptr::addr_of_mut!(seen);
    let call = move |name: &str| {
        // SAFETY: fires only while `exec()` runs on this thread; engine outlives it.
        let result = unsafe { (*engine_ptr).invoke_method(name.into(), &[]) };
        QString::from_qvariant(result)
            .unwrap_or_default()
            .to_string()
    };

    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        (*engine_ptr).load_data(QByteArray::from(PROBE_QML));
    });
    plan.until(1, 10, move |_| !call("url").is_empty());
    plan.after(0, move || unsafe {
        let url = call("url");
        let authority = http::authority_of(&url);
        let path = url.split_once(&authority).map_or("/", |(_, path)| path);
        let started = http::get(&authority, path);
        let cookie = started
            .lines()
            .find_map(|line| line.strip_prefix("Set-Cookie: "))
            .and_then(|value| value.split(';').next())
            .unwrap_or_default()
            .to_string();
        let asked = |method: &str, target: &str, body: &str| {
            let head = format!(
                "{method} {target} HTTP/1.1\r\nHost: {authority}\r\nCookie: {cookie}\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            http::ask(&authority, &head, body.as_bytes()).unwrap_or_else(|err| err)
        };
        let bridge = asked("GET", "/webxdc.js", "");
        let api = bridge
            .split("var API = \"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default();
        // As PixelSocial posts a GIF: a data URL inside the update.
        for kib in [400, 600] {
            let update = format!(
                "{{\"payload\":{{\"file\":\"{}\"}}}}",
                "A".repeat(kib * 1024)
            );
            let answer = asked("POST", &format!("{api}/send"), &update);
            (*seen_ptr).push(format!("{kib} KiB: {}", http::status_of(&answer)));
        }
        // Refused by core: not JSON it takes. Then over what app was told.
        for (what, update) in [
            ("refused", "null".to_string()),
            ("over", "A".repeat(22_806_529)),
        ] {
            let answer = asked("POST", &format!("{api}/send"), &update);
            (*seen_ptr).push(format!("{what}: {}", http::status_of(&answer)));
        }
        // Exactly what app was told.
        let update = format!("\"{}\"", "A".repeat(22_806_528 - 2));
        let answer = asked("POST", &format!("{api}/send"), &update);
        (*seen_ptr).push(format!("most: {}", http::status_of(&answer)));
    });
    plan.until(1, 10, move |last| unsafe {
        let said = call("said");
        let done = said.matches("not sent;").count() == 2;
        if done || last {
            (*seen_ptr).push(format!("page told: {said}"));
            (*engine_ptr).quit();
        }
        done
    });
    plan.run();
    engine.exec();

    assert_eq!(
        seen,
        [
            "400 KiB: HTTP/1.1 204 No Content",
            "600 KiB: HTTP/1.1 204 No Content",
            "refused: HTTP/1.1 502 Bad Gateway",
            "over: HTTP/1.1 413 Payload Too Large",
            "most: HTTP/1.1 204 No Content",
            "page told: not sent;not sent;"
        ]
    );
}
