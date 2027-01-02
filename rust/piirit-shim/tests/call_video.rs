//! Camera in a call, and pictures page reports.
//!
//! Page opens camera, bridge switches it (`call_video.js`, tested in Node). Here: `Call` and host
//! between it and page: load camera on/off, what page is told on switch/turn/away, and reports.
//! Page side played over real socket.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

use common::http::{api_of, authority_of, body_of, get, post, status_of};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property int videoChanges: 0
        property string micSaid: ''
        property int weakChanges: 0
        Call {
            id: call
            onVideo_changed: videoChanges += 1
            onMuted_changed: micSaid = mic()
            onWeak_changed: weakChanges += 1
        }
        Connections {
            target: core
            onCore_event: call.handle_event(context_id, kind, payload_json)
        }
        function video() {
            return 'camera=' + call.camera + ' rear=' + call.rear_camera
                   + ' local=' + call.local_video + ' remote=' + call.remote_video
        }
        function weak() {
            return 'weak=' + call.weak + ' paused=' + call.camera_paused + ' camera=' + call.camera
                   + ' told=' + weakChanges
        }
        function place(video) { return call.place(1, 1, video, video) ? 'placed' : 'refused' }
        function url() { return call.url }
        function camera(on) { call.set_camera(on); return video() }
        function flip() { call.flip_camera(); return video() }
        function away(on) { call.set_background(on); return video() }
        function small(on) { call.set_small(on); return video() }
        function hangUp() { call.hang_up(); return call.state + ' ' + video() }
        function reset() { call.reset(); return call.state }
        function answer() { call.answer(); return call.state }
        function changes() { return '' + videoChanges }
        function unavailable() { return '' + call.camera_unavailable }
        function mic() { return 'muted=' + call.muted + ' unavailable=' + call.microphone_unavailable }
        function micTold() { return micSaid }
        function mute(on) { call.mute(on); return mic() }
        function ring(messageId, hasVideo) {
            call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: messageId, chat_id: 1,
                place_call_info: 'v=0 other-offer', has_video: hasVideo
            }))
            return call.state + ' ' + video()
        }
    }
";

/// Commands queued for page.
fn commands(url: &str) -> String {
    let answer = get(&authority_of(url), &format!("{}/commands", api_of(url)));
    body_of(&answer).to_owned()
}

/// `/video` report, answered.
fn report(url: &str, body: &str) -> String {
    let answer = post(&authority_of(url), &format!("{}/video", api_of(url)), body);
    status_of(&answer).to_owned()
}

#[test]
#[allow(clippy::too_many_lines)]
fn the_camera_is_switched_turned_and_let_go_and_the_pictures_reported() {
    let temp = std::env::temp_dir().join(format!("piirit-call-video-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));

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
    let page_url = common::Shared::cell(String::new());
    let url_handle = page_url.handle();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            steps_handle.push(($label, $value))
        };
    }

    // Each step waits for last: host's ask reaches call before next looks.
    let script: Vec<Box<dyn FnMut()>> = vec![
        Box::new(move || {
            // No call, nothing to switch.
            record!("idle", call!("camera", true));
            record!("place", call!("place", true));
            record!("placing", call!("video"));
        }),
        // Video call starts camera on.
        Box::new(move || {
            let url = call!("url");
            record!("url", url.clone());
            url_handle.set(url.clone());
            record!("before", call!("changes"));
            record!(
                "report",
                report(
                    &url,
                    r#"{"local":true,"remote":false,"front":true,"failed":false}"#
                )
            );
            record!("not-json", report(&url, "camera, please"));
            record!("not-object", report(&url, "[true]"));
        }),
        Box::new(move || {
            let url = url_handle.read();
            record!("reported", call!("video"));
            record!("changed", call!("changes"));
            // Off, turned, on: each told.
            record!("off", call!("camera", false));
            record!("off-told", commands(&url));
            record!("flip", call!("flip"));
            record!("flip-told", commands(&url));
            record!("on", call!("camera", true));
            record!("on-told", commands(&url));
            // Away: camera let go, pictures not drawn; reader still wants camera.
            record!("away", call!("away", true));
            record!("away-told", commands(&url));
            // Off/on while away: nothing to tell.
            record!("off-away", call!("camera", false));
            record!("on-away", call!("camera", true));
            record!("back", call!("away", false));
            record!("back-told", commands(&url));
            // Said once each; camera not asked.
            call!("small", true);
            call!("small", true);
            record!("small", call!("small", false));
            record!("small-told", commands(&url));
            // Page report: picture, camera facing.
            record!(
                "theirs",
                report(&url, r#"{"local":true,"remote":true,"front":true}"#)
            );
        }),
        Box::new(move || {
            let url = url_handle.read();
            record!("theirs-shown", call!("video"));
            record!("unavailable-before", call!("unavailable"));
            // Camera won't open.
            report(
                &url,
                r#"{"local":false,"remote":true,"front":true,"failed":true}"#,
            );
        }),
        Box::new(move || {
            record!("failed", call!("video"));
            record!("unavailable", call!("unavailable"));
            let url = url_handle.read();
            // Page forgets failure; reader tries again.
            record!("failed-told", commands(&url));
            call!("camera", true);
            record!("retried", call!("unavailable"));
            record!("retry-told", commands(&url));
            // Weak connection: page let camera go, twice reported.
            for _ in 0..2 {
                report(
                    &url,
                    r#"{"local":false,"remote":true,"front":true,"weak":true,"paused":true}"#,
                );
            }
        }),
        Box::new(move || {
            record!("weak", call!("weak"));
            // Will not come back: fails until call's end.
            report(
                &url_handle.read(),
                r#"{"local":false,"remote":true,"front":true,"weak":true,"failed":true}"#,
            );
        }),
        Box::new(move || {
            record!("unavailable-again", call!("unavailable"));
            record!("hang-up", call!("hangUp"));
            record!("weak-ended", call!("weak"));
            record!("reset", call!("reset"));
            // Voice call starts camera off.
            record!("place-voice", call!("place", false));
            record!("voice", call!("video"));
            record!("unavailable-next", call!("unavailable"));
        }),
        Box::new(move || {
            let url = call!("url");
            record!("voice-url", url.clone());
            record!("mic-before", call!("mic"));
            // Mic won't open, camera never asked for.
            report(
                &url,
                r#"{"local":false,"remote":false,"front":true,"failed":false,"microphoneFailed":true}"#,
            );
        }),
        Box::new(move || {
            record!("mic-failed", call!("micTold"));
            record!("mic-failed-camera", call!("unavailable"));
            // Nothing to switch on.
            record!("mic-unmute", call!("mute", false));
            call!("hangUp");
            call!("reset");
            // Video call rings, camera on until switched off; turned and sent away before answer.
            record!("ring", call!("ring", 9100, true));
            record!("mic-next", call!("mic"));
            record!("ring-off", call!("camera", false));
            record!("ring-flip", call!("flip"));
            record!("ring-away", call!("away", true));
            call!("small", true);
            record!("answer", call!("answer"));
        }),
        Box::new(move || {
            let url = call!("url");
            record!("answer-url", url.clone());
            record!("answer-told", commands(&url));
            call!("away", false);
            call!("hangUp");
            call!("reset");
            // Voice call rings camera off; answered on.
            record!("ring-voice", call!("ring", 9101, false));
            record!("ring-on", call!("camera", true));
            record!("answer-on", call!("answer"));
        }),
        Box::new(move || {
            record!("answer-on-url", call!("url"));
            call!("hangUp");
            engine_handle.quit();
        }),
    ];
    // The core first has to come up.
    let mut plan = common::Plan::default();
    for (at, mut step) in script.into_iter().enumerate() {
        if at > 0 {
            // Each later step runs in a call whose host starts off Qt thread: once its page is up.
            plan.until(1, 30, move |last| {
                if call!("url").is_empty() && !last {
                    return false;
                }
                step();
                true
            });
        } else {
            plan.after(2, step);
        }
    }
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

    assert_eq!(
        value("idle"),
        "camera=false rear=false local=false remote=false",
        "a camera was switched on with no call. {context}"
    );
    assert_eq!(value("place"), "placed", "{context}");
    assert_eq!(
        value("placing"),
        "camera=true rear=false local=false remote=false",
        "a video call does not start with the camera wanted. {context}"
    );
    let url = value("url");
    assert!(
        url.contains("/index.html?&key=") && url.ends_with("#startCall"),
        "a video call's page was not loaded with its camera on: {url}. {context}"
    );
    assert!(
        !url.contains("disableVideoCompletely"),
        "the page would drop the other end's picture: {url}. {context}"
    );
    assert_eq!(value("report"), "HTTP/1.1 204 No Content", "{context}");
    assert_eq!(value("not-json"), "HTTP/1.1 400 Bad Request", "{context}");
    assert_eq!(value("not-object"), "HTTP/1.1 400 Bad Request", "{context}");
    assert_eq!(
        value("reported"),
        "camera=true rear=false local=true remote=false",
        "the page's live camera was not taken. {context}"
    );
    assert!(
        value("changed").parse::<u32>().unwrap_or_default()
            > value("before").parse::<u32>().unwrap_or(u32::MAX),
        "the call did not say its pictures changed. {context}"
    );

    assert_eq!(
        value("off"),
        "camera=false rear=false local=true remote=false",
        "{context}"
    );
    assert_eq!(value("off-told"), r#"["camera-off"]"#, "{context}");
    assert_eq!(
        value("flip"),
        "camera=false rear=true local=true remote=false",
        "{context}"
    );
    assert_eq!(value("flip-told"), r#"["facing-environment"]"#, "{context}");
    assert_eq!(value("on-told"), r#"["camera-on"]"#, "{context}");
    assert_eq!(
        value("away"),
        "camera=true rear=true local=true remote=false",
        "going away switched the reader's camera off. {context}"
    );
    assert_eq!(
        value("away-told"),
        r#"["hidden","camera-off"]"#,
        "the page was not told the app went away. {context}"
    );
    assert_eq!(
        value("off-away"),
        "camera=false rear=true local=true remote=false"
    );
    assert_eq!(
        value("back-told"),
        r#"["shown","camera-on"]"#,
        "coming back did not open the camera again, or told more than that. {context}"
    );

    assert_eq!(value("theirs"), "HTTP/1.1 204 No Content", "{context}");
    assert_eq!(
        value("theirs-shown"),
        "camera=true rear=false local=true remote=true",
        "their picture, or the page's word on which way it faces, was not taken. {context}"
    );
    assert_eq!(
        value("failed"),
        "camera=false rear=false local=false remote=true",
        "a camera that would not open is still shown as on. {context}"
    );
    assert_eq!(
        [
            value("unavailable-before"),
            value("unavailable"),
            value("unavailable-next")
        ],
        ["false", "true", "false"],
        "a camera that would not open is not kept unavailable for that call alone. {context}"
    );
    assert_eq!(
        [value("retried"), value("unavailable-again")],
        ["false", "true"],
        "a second try is not told from the first one's failure. {context}"
    );
    assert_eq!(
        [value("failed-told"), value("retry-told")],
        [r#"["camera-off"]"#, r#"["camera-on"]"#],
        "the page still reports the old failure, or is not asked again. {context}"
    );
    assert_eq!(
        value("weak"),
        "weak=true paused=true camera=true told=1",
        "a paused camera is not told from one switched off, or told twice. {context}"
    );
    assert_eq!(
        value("weak-ended"),
        "weak=false paused=false camera=false told=2",
        "an ended call still has a weak connection. {context}"
    );
    assert_eq!(
        value("hang-up"),
        "ended camera=false rear=false local=false remote=false",
        "an ended call still has pictures. {context}"
    );

    assert_eq!(
        value("voice"),
        "camera=false rear=false local=false remote=false",
        "{context}"
    );
    let voice_url = value("voice-url");
    assert!(
        voice_url.contains("/index.html?noOutgoingVideoInitially&key="),
        "a voice call's page was loaded with its camera on: {voice_url}. {context}"
    );

    assert_eq!(value("mic-before"), "muted=false unavailable=false");
    assert_eq!(
        [value("mic-failed"), value("mic-unmute")],
        ["muted=true unavailable=true", "muted=true unavailable=true"],
        "a voice call whose microphone would not open looks heard, or does not say so. {context}"
    );
    assert_eq!(value("mic-failed-camera"), "false", "{context}");
    assert_eq!(
        value("mic-next"),
        "muted=false unavailable=false",
        "one call's dead microphone is carried to the next. {context}"
    );

    assert_eq!(
        value("ring"),
        "ringing camera=true rear=false local=false remote=false",
        "a ringing video call is not answered with the camera. {context}"
    );
    assert_eq!(
        value("ring-off"),
        "camera=false rear=false local=false remote=false",
        "the camera could not be switched off before answering. {context}"
    );
    assert_eq!(value("answer"), "starting", "{context}");
    let answer_url = value("answer-url");
    assert!(
        answer_url.contains("?noOutgoingVideoInitially&key=")
            && answer_url.contains("#acceptCall="),
        "a video call answered without the camera opened it: {answer_url}. {context}"
    );
    assert_eq!(value("small-told"), r#"["small","whole"]"#, "{context}");
    assert_eq!(value("small"), value("back"), "{context}");
    assert_eq!(
        value("answer-told"),
        r#"["facing-environment","hidden","small"]"#,
        "what was decided before the page was up was not told it. {context}"
    );
    assert_eq!(
        value("ring-voice"),
        "ringing camera=false rear=false local=false remote=false",
        "{context}"
    );
    assert_eq!(
        value("ring-on"),
        "camera=true rear=false local=false remote=false",
        "{context}"
    );
    let answer_on_url = value("answer-on-url");
    assert!(
        answer_on_url.contains("?&key=") && answer_on_url.contains("#acceptCall="),
        "a voice call answered with the camera did not open it: {answer_on_url}. {context}"
    );
}
