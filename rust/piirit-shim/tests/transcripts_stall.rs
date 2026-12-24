//! Speech model's host goes silent mid-download, connection left open (#593): a new request goes
//! on from the part; a host that stays silent ends in "failed"; a slow one is left alone.

// Qt harness allows: unsafe `env::set_var`, borrow_as_ptr.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::time::Duration;

use qmetaobject::*;

mod common;
#[allow(dead_code)]
#[path = "transcripts_support/model_server.rs"]
mod model_server;

use model_server::{model_bytes, sha256_hex, Answer, ModelServer};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        Transcriber { id: transcriber; enabled: true }
        function report() {
            return transcriber.model_state + '|' + transcriber.model_permille + '|'
                + transcriber.model_error
        }
        function download() { transcriber.download_model() }
        function returned() { transcriber.network_returned() }
    }
";

const SIZE: usize = 200_000;
const HALF: usize = SIZE / 2;
/// Longer than a loaded machine keeps loopback waiting.
const STALL: Duration = Duration::from_secs(3);

/// Runs app's download against a host answering as `script`, given up on after `stall`. At each
/// state in `ends`: `state|permille|error` noted, then network returns, next time "Try again"
/// (last: quit).
/// Returns notes and each request's `Range`.
fn run(
    name: &str,
    script: Vec<Answer>,
    stall: Duration,
    ends: &'static [&'static str],
) -> (Vec<String>, Vec<Option<String>>) {
    let temp = common::temp_tree(name);
    let body = model_bytes(SIZE);
    let server = ModelServer::start(body.clone(), script);
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_SPEECH_MODEL_URL", &server.url);
        std::env::set_var("PIIRIT_SPEECH_MODEL_SHA256", sha256_hex(&body));
        std::env::set_var("PIIRIT_SPEECH_MODEL_BYTES", SIZE.to_string());
        std::env::set_var("PIIRIT_SPEECH_STALL_MS", stall.as_millis().to_string());
    }
    piirit_shim::register_qml_types();
    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(PROBE_QML));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: run inside `exec()`; `engine` outlives it.
    let call = move |name: &str| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), &[]))
            .unwrap_or_default()
            .to_string()
    };
    let steps = common::Steps::default();
    let mut plan = common::Plan::default();
    for (end, again) in ends.iter().zip(["returned", "download", "download"]) {
        let s = steps.clone();
        plan.until(1, 40, move |last| {
            let now = call("report");
            let done = now.starts_with(end);
            if done || last {
                common::record(&s, end, now.into());
                call(again);
            }
            done
        });
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    let notes = steps
        .borrow()
        .iter()
        .map(|(_, note)| note.clone())
        .collect();
    (notes, server.ranges())
}

fn from(byte: usize) -> String {
    format!("bytes={byte}-")
}

#[test]
fn a_download_whose_host_went_silent_goes_on_from_its_part() {
    let (notes, ranges) = run(
        "transcripts-stall",
        // Two bring something, so neither counts as nothing twice in a row.
        vec![
            Answer::HoldAfter(0),
            Answer::HoldAfter(HALF),
            Answer::HoldAfter(0),
            Answer::HoldAfter(0),
        ],
        STALL,
        &["2"],
    );
    assert_eq!(notes, ["2|1000|"], "{ranges:?}");
    // Not how many: machine that stalls itself adds one.
    assert_eq!(ranges.first(), Some(&None), "{ranges:?}");
    assert_eq!(ranges.last(), Some(&Some(from(HALF))), "{ranges:?}");
    assert!(ranges.len() >= 5, "{ranges:?}");
}

#[test]
fn a_host_that_stays_silent_ends_the_download_as_failed_until_asked_again() {
    let (notes, ranges) = run(
        "transcripts-silent",
        vec![
            Answer::HoldAfter(HALF),
            Answer::HoldAfter(0),
            // Range ignored: sends, but gets no further.
            Answer::HoldAfter(HALF),
            Answer::HoldAfter(0),
            // Network returned: three tries afresh.
            Answer::HoldAfter(0),
            Answer::HoldAfter(0),
            Answer::HoldAfter(0),
        ],
        STALL,
        &["3", "3", "2"],
    );
    assert_eq!(
        notes,
        [
            "3|500|the server went silent",
            "3|500|the server went silent",
            "2|1000|"
        ],
        "{ranges:?}"
    );
    let mut expected = vec![Some(from(HALF)); 8];
    expected[0] = None;
    assert_eq!(
        ranges, expected,
        "three in a row that got no further end it: 1 + 3, 3, 1"
    );
}

#[test]
fn a_slow_host_is_not_taken_for_a_silent_one() {
    // 6 s in all, silent for 0.5 s at most; given up on after 4 s.
    let (notes, ranges) = run(
        "transcripts-slow",
        vec![Answer::Drip(12, Duration::from_millis(500))],
        Duration::from_secs(4),
        &["2"],
    );
    assert_eq!(notes, ["2|1000|"], "{ranges:?}");
    assert_eq!(ranges, [None], "asked again though data kept coming");
}
