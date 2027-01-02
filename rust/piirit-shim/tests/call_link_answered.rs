//! Call answered while engine shows no address inside the phone: over at once and said so, never
//! an answer nobody can reach. Own file: app remembers that engine till it ends.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

use common::http::{api_of, authority_of, post, status_of};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        Call { id: call; own_link: true }
        Connections {
            target: core
            onCore_event: call.handle_event(context_id, kind, payload_json)
        }
        function state() { return call.state + '|' + call.end_reason }
        function url() { return call.url }
        function answer() { call.answer(); return call.state }
    }
";

#[test]
fn answer_nobody_can_reach_ends_the_call() {
    let temp = std::env::temp_dir().join(format!("piirit-call-answered-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("PIIRIT_FAKE_INCOMING_CALL_MS", "500");

    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_handle = engine.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();
    macro_rules! call {
        ($name:expr) => {
            QString::from_qvariant(engine_handle.invoke_method($name.into(), &[]))
                .map(|value| value.to_string())
                .unwrap_or_default()
        };
    }

    let mut plan = common::Plan::default();
    plan.until(1, 30, move |last| {
        if !call!("state").starts_with("ringing") && !last {
            return false;
        }
        call!("answer");
        true
    });
    plan.until(1, 30, move |last| {
        let url = call!("url");
        if url.is_empty() && !last {
            return false;
        }
        let answer = "v=0\r\na=ice-ufrag:ours\r\na=ice-pwd:our-password\r\nm=audio 9 X 1\r\n";
        let accept = post(
            &authority_of(&url),
            &format!("{}/accept", api_of(&url)),
            answer,
        );
        steps_handle.push(("url", url));
        steps_handle.push(("accept", status_of(&accept).to_owned()));
        true
    });
    plan.until(1, 30, move |last| {
        if !call!("state").starts_with("ended") && !last {
            return false;
        }
        steps_handle.push(("state", call!("state")));
        engine_handle.quit();
        true
    });
    plan.run();
    engine.exec();

    let steps = steps.take();
    let value = |label: &str| {
        let found = steps.iter().find(|(name, _)| *name == label);
        found.map(|(_, value)| value.clone()).unwrap_or_default()
    };
    assert!(value("url").contains("&piiritLink#"), "{steps:?}");
    assert!(value("accept").starts_with("HTTP/1.1 502"), "{steps:?}");
    assert_eq!(value("state"), "ended|not-connected", "{steps:?}");
    let told = common::calls(&journal);
    assert!(
        !told
            .iter()
            .any(|(method, _)| method == "accept_incoming_call"),
        "{told:?}"
    );
}
