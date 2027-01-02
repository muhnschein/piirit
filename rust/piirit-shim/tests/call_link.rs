//! App connects call (`call_link.rs`): what page is told, what core and call hear. Real page and
//! engine: lab and phone. Here: host over real socket, as `calls.js`; engine a bare port.

#![allow(clippy::expect_used, clippy::indexing_slicing)]

use std::net::UdpSocket;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

use common::http::{api_of, authority_of, body_of, get, post, status_of};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        Call { id: call; own_link: true }
        Connections {
            target: core
            onCore_event: call.handle_event(context_id, kind, payload_json)
        }
        function place() { return call.place(1, 1, false, false) ? 'placed' : 'refused' }
        function state() { return call.state + '|' + call.end_reason }
        function url() { return call.url }
        function hangUp() { call.hang_up(); return call.state }
        function reset() { call.reset(); return call.state }
    }
";

/// Engine's offer, reachable at `port` on loopback, or nowhere.
fn offer(port: Option<u16>) -> String {
    let way = port.map_or_else(String::new, |port| {
        format!("a=candidate:0 1 UDP 1 127.0.0.1 {port} typ host\r\n")
    });
    format!("v=0\r\na=ice-ufrag:ours\r\na=ice-pwd:our-password\r\nm=audio 9 X 1\r\n{way}")
}

const THEIRS: &str = "v=0\r\na=ice-ufrag:them\r\na=ice-pwd:their-password\r\nm=audio 9 X 1\r\n\
                      a=candidate:0 1 UDP 1 192.0.2.7 4000 typ host\r\n";

/// Relay server core names (fake core's `ice_servers`), refusing whatever is asked: app waits
/// for none.
fn refusing_relay() {
    let socket = UdpSocket::bind("127.0.0.1:3478").expect("port fake core names");
    std::thread::spawn(move || {
        let mut ask = [0; 1500];
        while let Ok((_, from)) = socket.recv_from(&mut ask) {
            // Error 400 (RFC 8489).
            let mut no = vec![ask[0] | 1, ask[1] | 0x10, 0, 8];
            no.extend_from_slice(&ask[4..20]);
            no.extend_from_slice(&[0, 9, 0, 4, 0, 0, 4, 0]);
            socket.send_to(&no, from).ok();
        }
    });
}

#[test]
#[allow(clippy::too_many_lines)]
fn app_connects_the_call_and_hands_it_back_when_the_engine_cannot_be_reached() {
    let temp = std::env::temp_dir().join(format!("piirit-call-link-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    refusing_relay();

    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.set_object_property("core".into(), core_box.pinned());
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_handle = engine.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();
    let media = UdpSocket::bind("127.0.0.1:0").expect("a port for the engine");
    let port = media.local_addr().expect("its address").port();

    macro_rules! call {
        ($name:expr) => {
            QString::from_qvariant(engine_handle.invoke_method($name.into(), &[]))
                .map(|value| value.to_string())
                .unwrap_or_default()
        };
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            steps_handle.push(($label, $value))
        };
    }
    // One call: placed, page up, `$page` with its server and API path.
    macro_rules! placed {
        ($plan:expr, $page:expr) => {
            $plan.after(1, move || record!("place", call!("place")));
            $plan.until(1, 30, move |last| {
                let url = call!("url");
                if url.is_empty() && !last {
                    return false;
                }
                let page: fn(String, String) -> Vec<(&'static str, String)> = $page;
                record!("url", url.clone());
                for step in page(authority_of(&url), api_of(&url)) {
                    steps_handle.push(step);
                }
                true
            });
        };
    }

    let mut plan = common::Plan::default();
    plan.after(1, move || {
        engine_handle.load_data(QByteArray::from(PROBE_QML));
        std::env::set_var("PIIRIT_TEST_MEDIA_PORT", port.to_string());
    });

    placed!(plan, |at, api| {
        let port = std::env::var("PIIRIT_TEST_MEDIA_PORT")
            .ok()
            .and_then(|port| port.parse().ok());
        let theirs = post(&at, &format!("{api}/theirs"), THEIRS);
        vec![
            ("ice", body_of(&get(&at, &format!("{api}/ice"))).to_owned()),
            (
                "start",
                status_of(&post(&at, &format!("{api}/start"), &offer(port))).to_owned(),
            ),
            ("theirs", body_of(&theirs).to_owned()),
            (
                "not-theirs",
                status_of(&post(&at, &format!("{api}/theirs"), "no")).to_owned(),
            ),
            (
                "candidate",
                status_of(&post(
                    &at,
                    &format!("{api}/candidate"),
                    "candidate:1 1 udp 1 192.0.2.8 4000 typ host",
                ))
                .to_owned(),
            ),
            (
                "state",
                status_of(&post(&at, &format!("{api}/state"), "connected")).to_owned(),
            ),
        ]
    });
    plan.after(1, move || {
        record!("loopback-up", call!("state"));
        record!("hang-up", call!("hangUp"));
        record!("reset", call!("reset"));
    });

    placed!(plan, |at, api| {
        vec![(
            "failed",
            status_of(&post(&at, &format!("{api}/state"), "failed")).to_owned(),
        )]
    });
    plan.after(1, move || {
        record!("engine-gave-up", call!("state"));
        record!("reset", call!("reset"));
    });

    placed!(plan, |at, api| {
        vec![
            (
                "ice-alone",
                body_of(&get(&at, &format!("{api}/ice-alone"))).to_owned(),
            ),
            (
                "theirs-alone",
                body_of(&post(&at, &format!("{api}/theirs"), THEIRS)).to_owned(),
            ),
            (
                "start-alone",
                status_of(&post(&at, &format!("{api}/start"), &offer(None))).to_owned(),
            ),
            (
                "state",
                status_of(&post(&at, &format!("{api}/state"), "connected")).to_owned(),
            ),
        ]
    });
    plan.after(1, move || {
        record!("alone-up", call!("state"));
        call!("hangUp");
        call!("reset");
    });

    // Engine shows no address inside the phone: this call is its own, later ones too.
    placed!(plan, |at, api| {
        vec![
            (
                "ice-early",
                body_of(&get(&at, &format!("{api}/ice-early"))).to_owned(),
            ),
            (
                "ice-open",
                body_of(&get(&at, &format!("{api}/ice"))).to_owned(),
            ),
            (
                "start-unreached",
                status_of(&post(&at, &format!("{api}/start"), &offer(None))).to_owned(),
            ),
            (
                "theirs-unreached",
                body_of(&post(&at, &format!("{api}/theirs"), THEIRS)).to_owned(),
            ),
            (
                "state",
                status_of(&post(&at, &format!("{api}/state"), "connected")).to_owned(),
            ),
        ]
    });
    plan.after(1, move || {
        record!("unreached-up", call!("state"));
        call!("hangUp");
        call!("reset");
    });
    placed!(plan, |at, api| {
        let port = std::env::var("PIIRIT_TEST_MEDIA_PORT")
            .ok()
            .and_then(|port| port.parse().ok());
        vec![(
            "start-after",
            status_of(&post(&at, &format!("{api}/start"), &offer(port))).to_owned(),
        )]
    });
    plan.after(1, move || {
        call!("hangUp");
        engine_handle.quit();
    });

    plan.run();
    engine.exec();
    let steps = steps.take();
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    let linked: Vec<bool> = steps
        .iter()
        .filter(|(name, _)| *name == "url")
        .map(|(_, url)| url.contains("&piiritLink#"))
        .collect();
    assert_eq!(linked, [true, true, true, true, false], "{context}");
    assert_eq!(value("ice"), "[]", "engine asks relays itself. {context}");
    assert!(value("start").starts_with("HTTP/1.1 204"), "{context}");
    let offers: Vec<String> = common::calls(&journal)
        .into_iter()
        .filter(|(method, _)| method == "place_outgoing_call")
        .map(|(_, params)| params[2].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(offers.len(), 4, "{offers:?}");
    assert!(
        offers[0].contains("a=ice-ufrag:ours") && !offers[0].contains("127.0.0.1"),
        "other end is told of the engine's own address: {}",
        offers[0]
    );
    let theirs = value("theirs");
    assert!(
        theirs.contains("a=ice-ufrag:them")
            && theirs.contains(" 127.0.0.1 ")
            && !theirs.contains("192.0.2.7"),
        "engine is not led to the app: {theirs}"
    );
    assert!(value("not-theirs").starts_with("HTTP/1.1 400"), "{context}");
    assert!(value("candidate").starts_with("HTTP/1.1 204"), "{context}");
    assert!(value("state").starts_with("HTTP/1.1 204"), "{context}");
    assert_eq!(
        value("loopback-up"),
        "calling|",
        "engine's link to the app taken for the call's. {context}"
    );
    assert_eq!(value("engine-gave-up"), "ended|not-connected", "{context}");

    assert!(
        value("ice-alone").contains("turn:127.0.0.1:3478"),
        "{context}"
    );
    assert_eq!(value("theirs-alone"), THEIRS, "{context}");
    assert_eq!(offers[1], offer(None), "engine's own offer was touched");
    assert_eq!(value("alone-up"), "connected|", "{context}");

    assert_eq!(value("ice-open"), "[]", "{context}");
    assert!(
        value("ice-early").contains("turn:127.0.0.1:3478"),
        "engine that asks before the microphone is known would be left without relays. {context}"
    );
    assert_eq!(offers[2], offer(None), "engine's own offer was touched");
    assert_eq!(value("theirs-unreached"), THEIRS, "{context}");
    assert_eq!(value("unreached-up"), "connected|", "{context}");
    assert_eq!(
        offers[3],
        offer(None),
        "other end is told of an address inside this phone"
    );

    std::fs::remove_dir_all(&temp).ok();
}
