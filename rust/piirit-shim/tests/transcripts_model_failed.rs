//! Speech model download failed (#592): bubble says so with "Try again"; a tap on "Transcribe",
//! on "Try again", on the Audio page's entry for all, and the network's return each start the
//! download again.
//!
//! Model host refuses every download, so each ask is seen as a connection of its own.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::net::{SocketAddr, TcpListener};
use std::rc::Rc;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Finds in a window's `data` too.
const FIND: &str = r"
        function findIn(node, name) {
            if (!node || node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node ? findIn(node.contentItem, name) : null
        }
";

const BUBBLE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        width: 540; height: 960
        Transcriber { id: real; enabled: true; languages: 'en'; mode: 0 }
        Loader { id: loader; width: 540; height: 960 }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 2, kind: 'audio', transcriber: real })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function modelState() { return '' + real.model_state }
        function bubble() {
            var v = findIn(loader.item, 'voiceTranscript')
            return v ? v.drawn + '|' + v.status + '|' + v.buttonText : 'none'
        }
        function tap() { findIn(loader.item, 'transcriptButton').clicked(); return 'ok' }
        function tapAll() { real.transcribe_chat(1, 2); return 'ok' }
        FIND
    }
";

const WINDOW_QML: &str = r"
    import QtQuick 2.0
    import 'COMPONENTS'
    Item {
        Loader { id: loader }
        function load(url) {
            Settings.transcriptionLanguages = 'en'
            Settings.transcriptionEnabled = true
            loader.setSource(url, {})
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function modelState() { return '' + loader.item.transcriber.model_state }
        function offline() { findIn(loader.item, 'networkWatch').heard('State', 'idle'); return 'ok' }
        function online() { findIn(loader.item, 'networkWatch').heard('State', 'online'); return 'ok' }
        FIND
    }
";

/// Model host that takes connections and closes each unanswered.
struct Host(TcpListener);

impl Host {
    /// Nothing listens at address yet: refused.
    fn free_address() -> SocketAddr {
        TcpListener::bind("127.0.0.1:0")
            .and_then(|host| host.local_addr())
            .expect("free port")
    }

    fn start(address: SocketAddr) -> Self {
        let host = TcpListener::bind(address).expect("model host is back");
        host.set_nonblocking(true).expect("poll accept");
        Self(host)
    }

    /// Asked since last call.
    fn asked(&self) -> bool {
        std::iter::from_fn(|| self.0.accept().ok()).count() > 0
    }
}

fn set_env(temp: &std::path::Path, address: SocketAddr) {
    std::fs::create_dir_all(temp.join("accounts")).expect("create accounts dir");
    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", common::fresh_journal(temp));
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var(
            "PIIRIT_SPEECH_MODEL_URL",
            format!("http://{address}/model.bin"),
        );
        std::env::set_var("PIIRIT_SPEECH_MODEL_SHA256", "00");
        std::env::set_var("PIIRIT_SPEECH_MODEL_BYTES", "16");
    }
}

const TAPS: [(&str, &str); 3] = [
    ("tap", "after Transcribe"),
    ("tap", "after Try again"),
    ("tapAll", "after all of them"),
];

#[test]
fn a_tap_says_that_the_model_is_missing_and_downloads_it_again() {
    let temp = common::temp_tree("transcripts-model-failed");
    let address = Host::free_address();
    set_env(&temp, address);
    piirit_shim::register_qml_types();
    let core = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(&*common::stubs_dir().to_string_lossy()));
    engine.set_object_property("core".into(), core.pinned());
    engine.load_data(QByteArray::from(&*BUBBLE_QML.replace("FIND", FIND)));
    core.pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let steps = common::Steps::default();
    // SAFETY: run inside `exec()`; `engine` outlives it.
    let call = move |name: &str| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), &[])).unwrap_or_default()
    };
    let mut plan = common::Plan::default();
    let s = steps.clone();
    plan.after(1, move || {
        let page = QString::from(common::page_url("ChatMediaPage.qml"));
        let loaded = unsafe { (*engine_ptr).invoke_method("load".into(), &[page.into()]) };
        common::record(
            &s,
            "load",
            QString::from_qvariant(loaded).unwrap_or_default(),
        );
    });
    let s = steps.clone();
    plan.until(1, 30, move |last| {
        let done = call("modelState").to_string() == "3" && call("bubble").to_string() != "none";
        if done || last {
            common::record(&s, "before tap", call("bubble"));
        }
        done
    });
    let host: Rc<std::cell::OnceCell<Host>> = Rc::default();
    for (act, label) in TAPS {
        let listening = host.clone();
        plan.after(1, move || {
            if listening.get().is_none() {
                listening.set(Host::start(address)).ok();
            }
            // Clears late retries of download before.
            listening.get().expect("host").asked();
            call(act);
        });
        let (s, listening) = (steps.clone(), host.clone());
        let mut asked = false;
        plan.until(1, 30, move |last| {
            asked |= listening.get().expect("host").asked();
            let now = call("bubble").to_string();
            let done = asked && now.starts_with("nomodel");
            if done || last {
                common::record(&s, label, format!("{asked}|{now}").into());
            }
            done
        });
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();

    let steps = steps.borrow();
    assert_eq!(
        common::value_of(&steps, "before tap"),
        "ready||Transcribe",
        "{steps:?}"
    );
    for (_, label) in TAPS {
        assert_eq!(
            common::value_of(&steps, label),
            "true|nomodel|The speech model could not be downloaded.|Try again",
            "{label}: download not asked for again, or line does not say why nothing happens. {steps:?}"
        );
    }
}

/// Silica's `pageStack`; see `network_hint.rs`. Never navigated.
#[derive(QObject, Default)]
struct StackProbe {
    base: qt_base_class!(trait QObject),
}

#[test]
fn a_failed_download_starts_again_when_the_network_returns() {
    let temp = common::temp_tree("transcripts-model-network");
    let address = Host::free_address();
    set_env(&temp, address);
    let tree = common::qml_tree_without_enter_key();
    piirit_shim::register_qml_types();
    common::register_dbus_enum();
    let core = QObjectBox::new(DeltaChatCore::default());
    let stack = QObjectBox::new(StackProbe::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(&*common::stubs_dir().to_string_lossy()));
    engine.set_object_property("core".into(), core.pinned());
    engine.set_object_property("pageStack".into(), stack.pinned());
    engine.set_property(
        "rpcServerPath".into(),
        QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    let components = format!("file://{}", tree.join("components").display());
    engine.load_data(QByteArray::from(
        &*WINDOW_QML
            .replace("COMPONENTS", &components)
            .replace("FIND", FIND),
    ));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let steps = common::Steps::default();
    // SAFETY: run inside `exec()`; `engine` outlives it.
    let call = move |name: &str| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), &[])).unwrap_or_default()
    };
    let window = format!("file://{}", tree.join("piirit.qml").display());
    let mut plan = common::Plan::default();
    let s = steps.clone();
    plan.after(1, move || {
        let window = QString::from(&*window);
        let loaded = unsafe { (*engine_ptr).invoke_method("load".into(), &[window.into()]) };
        common::record(
            &s,
            "load",
            QString::from_qvariant(loaded).unwrap_or_default(),
        );
    });
    let s = steps.clone();
    plan.until(1, 30, move |last| {
        let now = call("modelState");
        let done = now.to_string() == "3";
        if done || last {
            common::record(&s, "no network", now);
        }
        done
    });
    let host: Rc<std::cell::OnceCell<Host>> = Rc::default();
    let listening = host.clone();
    plan.after(1, move || {
        call("offline");
        listening.set(Host::start(address)).ok();
        call("online");
    });
    let s = steps.clone();
    let mut asked = false;
    plan.until(1, 30, move |last| {
        asked |= host.get().expect("host").asked();
        if asked || last {
            common::record(&s, "asked again", asked.to_string().into());
            unsafe { (*engine_ptr).quit() };
        }
        asked
    });
    plan.run();
    engine.exec();

    let steps = steps.borrow();
    assert_eq!(common::value_of(&steps, "no network"), "3", "{steps:?}");
    assert_eq!(
        common::value_of(&steps, "asked again"),
        "true",
        "network is back, download is not asked for again. {steps:?}"
    );
}
