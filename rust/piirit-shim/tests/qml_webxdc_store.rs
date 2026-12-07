//! Picking an app from store (a website in `WebView`). Tested: tapped `.xdc` link taken from
//! engine and fetched via core; lands as phone file with store's name; page reports it as a
//! picker reports a chosen file. View is a stub. Tap faked as on phone: frame script stops
//! click, sends address as message (`.xdc` downloads, never navigates, so watching address
//! hears nothing). Faked navigation too: same app not taken twice.

// Qt harness: see qml_pages.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::needless_pass_by_value
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Silica's `pageStack`, recorded. Pops itself after taking app.
#[derive(QObject, Default)]
struct StackProbe {
    base: qt_base_class!(trait QObject),
    log: qt_property!(QString; NOTIFY log_changed),
    log_changed: qt_signal!(),
    pop: qt_method!(fn(&mut self)),
    push: qt_method!(fn(&mut self, page: QString, properties: QVariantMap) -> QVariant),
}

impl StackProbe {
    fn pop(&mut self) {
        let current = self.log.to_string();
        self.log = format!("{current}pop;").into();
        self.log_changed();
    }

    // Pushes file browser: nothing loaded; page checks what came back.
    fn push(&mut self, page: QString, _properties: QVariantMap) -> QVariant {
        let page = page.to_string();
        let name = page.rsplit('/').next().unwrap_or(&page).to_string();
        let current = self.log.to_string();
        self.log = format!("{current}push:{name};").into();
        self.log_changed();
        QVariant::default()
    }
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        property string chosen: ''
        Loader { id: loader }
        function load(url, accountId) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: accountId })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.picked.connect(function (path) { chosen = path })
            return 'ok'
        }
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
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        // The frame script's message, as the engine delivers it.
        function deliver(message, where) {
            var view = findIn(loader.item, 'storeView')
            if (!view) { return 'missing:storeView' }
            view.recvAsyncMessage(message, { uri: where })
            return 'ok'
        }
        // A navigation that commits, as the engine reports it.
        function follow(where) {
            var view = findIn(loader.item, 'storeView')
            if (!view) { return 'missing:storeView' }
            view.url = where
            return 'ok'
        }
        function tap(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        function picked() { return chosen }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_tapped_app_is_fetched_by_the_core_and_reported_as_a_file() {
    let temp = std::env::temp_dir().join(format!("piirit-webxdc-store-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let cache = temp.join("cache");
    std::fs::create_dir_all(&cache).expect("create cache dir");

    // SAFETY: single-threaded test; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", &cache);
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let stack_box = QObjectBox::new(StackProbe::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.set_object_property("pageStack".into(), stack_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let stack_ptr = std::ptr::addr_of!(stack_box);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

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
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    plan.after(2, move || unsafe {
        record!(
            "load",
            call!(
                "load",
                QString::from(common::page_url("WebxdcStorePage.qml")),
                1
            )
        );
        record!(
            "opened",
            call!("get", QString::from("storeView"), QString::from("url"))
        );
        record!(
            "heading",
            call!("get", QString::from("storeHeader"), QString::from("title"))
        );
        record!(
            "from-phone",
            call!(
                "get",
                QString::from("fromPhoneButton"),
                QString::from("text")
            )
        );
        record!(
            "listeners",
            call!(
                "get",
                QString::from("storeView"),
                QString::from("listeners")
            )
        );
        record!(
            "frame-scripts",
            call!(
                "get",
                QString::from("storeView"),
                QString::from("frameScripts")
            )
        );
        // Tapped app link: frame script stopped it and said where it went.
        record!(
            "tapped",
            call!(
                "deliver",
                QString::from("piirit:app"),
                QString::from("https://webxdc.org/apps/checkers.xdc?v=2")
            )
        );
    });

    plan.after(2, move || unsafe {
        record!("picked", call!("picked"));
        record!("popped", (*stack_ptr).pinned().borrow().log.to_string());
        record!(
            "banner",
            call!("get", QString::from("errorBanner"), QString::from("text"))
        );
        // Same tap arriving other way (navigation): one app taken, not two.
        record!(
            "follow",
            call!(
                "follow",
                QString::from("https://webxdc.org/apps/checkers.xdc?v=2")
            )
        );
        // Store unreachable: file browser.
        record!("tap-phone", call!("tap", QString::from("fromPhoneButton")));
    });

    plan.after(1, move || unsafe {
        record!("pushed", (*stack_ptr).pinned().borrow().log.to_string());
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(
        value("load"),
        "ok",
        "the store page did not load. {context}"
    );
    assert_eq!(
        value("opened"),
        "https://webxdc.org/apps/",
        "the page did not open the store. {context}"
    );
    assert_eq!(
        value("heading"),
        "Apps",
        "the page has no heading of its own before the store says what it \
         is called. {context}"
    );
    assert_eq!(
        value("from-phone"),
        "From the phone",
        "the page offers no way to an app already on the phone, which is \
         also the way out when the store cannot be reached. {context}"
    );

    assert!(
        value("listeners").contains("piirit:app"),
        "the page did not listen for its frame script's message, so a \
         tapped app would never reach it: {}. {context}",
        value("listeners")
    );
    assert!(
        value("frame-scripts").contains("webxdc/catch.js"),
        "the page did not load the frame script that catches a tap on an \
         app: {}. {context}",
        value("frame-scripts")
    );
    assert_eq!(
        value("tapped"),
        "ok",
        "the tapped app was not delivered. {context}"
    );
    assert_eq!(
        value("follow"),
        "ok",
        "the link was not followed. {context}"
    );
    let picked = value("picked");
    assert!(
        picked.ends_with("checkers.xdc"),
        "the app was not fetched under the name the store gave it: {picked}. \
         {context}"
    );
    assert!(
        std::path::Path::new(&picked).exists(),
        "the app was reported at {picked}, where there is no file. {context}"
    );
    assert_eq!(
        std::fs::read(&picked).unwrap_or_default(),
        b"PK\x03\x04 a fake app",
        "what was saved is not what the core handed over. {context}"
    );
    assert!(
        value("popped").contains("pop;"),
        "the store stayed open after an app was taken from it. {context}"
    );
    assert_eq!(
        value("banner"),
        "",
        "the page reported an error: {}. {context}",
        value("banner")
    );
    assert!(
        value("pushed").contains("push:AttachAppPage.qml;"),
        "the button did not open the file browser. {context}"
    );

    // Download via core: engine would put it where app can't reach.
    let calls = common::calls(&journal);
    let fetched: Vec<&(String, serde_json::Value)> = calls
        .iter()
        .filter(|(name, _)| name == "get_http_response")
        .collect();
    assert_eq!(
        fetched.len(),
        1,
        "the app should have been fetched exactly once, through the core, \
         however many ways the same tap arrived: {calls:?}"
    );
    assert_eq!(
        fetched[0]
            .1
            .pointer("/1")
            .and_then(serde_json::Value::as_str),
        Some("https://webxdc.org/apps/checkers.xdc?v=2"),
        "the core was asked for a different URL than the one followed"
    );
}

/// Stack as Silica's: picker pops itself before reporting, and stack refuses ops mid-transition.
const PHONE_PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property string chosen: ''
        property QtObject pageStack: QtObject {
            property string log: ''
            property bool busy: false
            function push(page, properties) {
                log += 'push:' + ('' + page).split('/').pop() + '|'
                return probe.picker
            }
            function completeAnimation() { busy = false; log += 'complete|' }
            function previousPage(page) { return page === loader.item ? probe.conversation : null }
            function pop(page) {
                if (busy) { log += 'refused|'; return }
                log += 'pop:' + (page ? page.objectName : 'top') + '|'
            }
        }
        property QtObject conversation: QtObject { objectName: 'conversation' }
        property QtObject picker: QtObject { signal picked(string path) }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, { accountId: 1 })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.picked.connect(function (path) { chosen = path })
            return 'ok'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        // Tap From the phone, pick a file: picker starts popping itself, then reports.
        function pickFromPhone(path) {
            var button = findIn(loader.item, 'fromPhoneButton')
            if (!button) { return 'missing:fromPhoneButton' }
            button.clicked()
            pageStack.busy = true
            picker.picked(path)
            return chosen + '|' + pageStack.log
        }
    }
";

#[test]
fn an_app_picked_from_the_phone_lands_back_in_the_chat() {
    let temp = std::env::temp_dir().join(format!("piirit-webxdc-phone-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded test; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PHONE_PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut result = (String::new(), String::new());
    let result_ptr = std::ptr::addr_of_mut!(result);

    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        let call = |name: &str, arg: &str| {
            QString::from_qvariant(
                (*engine_ptr).invoke_method(name.into(), &[QVariant::from(QString::from(arg))]),
            )
            .map(|value| value.to_string())
            .unwrap_or_default()
        };
        (*result_ptr).0 = call("load", &common::page_url("WebxdcStorePage.qml"));
        (*result_ptr).1 = call("pickFromPhone", "/home/user/Downloads/checkers.xdc");
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();
    let _ = std::fs::remove_dir_all(&temp);

    assert_eq!(result.0, "ok", "the store page did not load");
    let (chosen, log) = result.1.split_once('|').unwrap_or_default();
    assert_eq!(
        chosen, "/home/user/Downloads/checkers.xdc",
        "the picked app was not handed to the chat: {log}"
    );
    assert!(
        !log.contains("refused"),
        "the store popped while the picker was still leaving, so the stack refused it and \
         the store stayed on top: {log}"
    );
    assert!(
        log.ends_with("pop:conversation|"),
        "the pick did not end back in the chat under the store: {log}"
    );
}
