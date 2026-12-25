//! Webxdc app page: what it points view at, and what it says until it can.
//!
//! View is a stub (engine is a device question). Checked: page starts app, hands view the
//! address shim served, names app in header, offers source only if app has one, stops serving
//! on way out. Leaving = page destroyed (pop or stack replace), not covered: `sendToChat` opens
//! picker over app at its request, so stopping on deactivate killed that request. Address
//! asked, not assumed: stopped host refuses connection.

// Qt harness: see qml_pages.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Silica's `pageStack`, recorded. Pops on message delete.
#[derive(QObject, Default)]
struct StackProbe {
    base: qt_base_class!(trait QObject),
    log: qt_property!(QString; NOTIFY log_changed),
    log_changed: qt_signal!(),
    pop: qt_method!(fn(&mut self)),
}

impl StackProbe {
    fn pop(&mut self) {
        let current = self.log.to_string();
        self.log = format!("{current}pop;").into();
        self.log_changed();
    }
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Sailfish.WebEngine 1.0
    Item {
        Loader { id: loader }
        function load(url, accountId, messageId) {
            loader.setSource('', {})
            loader.setSource(url, {
                accountId: accountId,
                messageId: messageId,
                appName: 'Checkers'
            })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            return WebEngineSettings.pixelRatio === 2.5 ? 'ok' : 'scale not set'
        }
        // As map opens it: where to look, under chat's name.
        function loadMap(url) {
            loader.setSource('', {})
            loader.setSource(url, {
                accountId: 1,
                messageId: 5,
                query: '?poi=1.5,2.5',
                heading: 'Ada',
                subheading: 'Map'
            })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        // Map with nothing on it: no app, says so.
        function loadEmpty(url) {
            loader.setSource('', {})
            loader.setSource(url, { heading: 'Ada', subheading: 'Map' })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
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
        // The core says the message is gone, which is the one thing that
        // takes the page away by itself. Built with JSON.stringify so the
        // payload is quoted the way the shim's own events are.
        function deleted() {
            var app = findIn(loader.item, 'app')
            if (!app) { return 'missing:app' }
            app.handle_event(1, 'WebxdcInstanceDeleted',
                             JSON.stringify({ msgId: 5 }))
            return 'ok'
        }
        // Something went wrong, as the shim's own signal reports it.
        function fail(message) {
            loader.item.errorMessage = message
            return 'ok'
        }
        function retry() { loader.item.run(); return loader.item.errorMessage }
        function notSent() { findIn(loader.item, 'app').not_sent(); return 'ok' }
        // Engine taking the view, some time after the page made it: only
        // now do messages to frame scripts get through.
        function initialize() {
            var view = findIn(loader.item, 'webxdcView')
            if (!view) { return 'missing:webxdcView' }
            view.initialized = true
            view.viewInitialized()
            return 'ok'
        }
        // The view saying it has arrived, which is the engine's job and
        // the one thing a stub cannot do by itself.
        function arrived() {
            var view = findIn(loader.item, 'webxdcView')
            if (!view) { return 'missing:webxdcView' }
            view.loadProgress = 100
            view.loaded = true
            return 'ok'
        }
        // Engine taking the view, then frame script answering the page's
        // ask, the engine's job; and what was loaded.
        function guard() {
            var view = findIn(loader.item, 'webxdcView')
            if (!view) { return 'missing:webxdcView' }
            if (!view.initialized) {
                view.initialized = true
                view.viewInitialized()
            }
            if (view.sent.indexOf('piirit:guard {};') < 0) { return 'not-asked:' + view.sent }
            view.recvAsyncMessage('piirit:guarded', {})
            return 'ok'
        }
        // Engine took the view, but the guard never answers (script failed
        // in the engine): the page gives up and says so. Wait cut short.
        function silent() {
            var view = findIn(loader.item, 'webxdcView')
            var wait = findIn(loader.item, 'guardWait')
            if (!view || !wait) { return 'missing' }
            wait.interval = 1
            view.initialized = true
            view.viewInitialized()
            return 'ok'
        }
        function shown() {
            var view = findIn(loader.item, 'webxdcView')
            if (!view) { return 'missing:webxdcView' }
            return '' + view.url + '|' + loader.item.errorMessage
        }
        function unguard() {
            var view = findIn(loader.item, 'webxdcView')
            if (!view) { return 'missing:webxdcView' }
            view.recvAsyncMessage('piirit:unguarded', {})
            // Blank page in the app's place loads too.
            loader.item.drew = true
            return '' + view.url + '|' + view.opacity + '|'
                   + findIn(loader.item, 'webxdcWaiting').visible + '|'
                   + findIn(loader.item, 'webxdcWaiting').text + '|'
                   + findIn(loader.item, 'errorBanner').text
        }
        function frames() {
            var view = findIn(loader.item, 'webxdcView')
            if (!view) { return 'missing:webxdcView' }
            return view.frameScripts + '|' + view.listeners
        }
        // An app trying to take the view somewhere else, which is what
        // window.location does.
        function wander(where) {
            var view = findIn(loader.item, 'webxdcView')
            if (!view) { return 'missing:webxdcView' }
            view.url = where
            return '' + view.url
        }
        // Another page opening over this one, which is what the chat
        // picker `sendToChat` asks for does. The page is covered, not
        // gone.
        function cover() {
            loader.item.status = PageStatus.Deactivating
            return 'ok'
        }
        // And back on screen, the page over it gone.
        function uncover() {
            loader.item.status = PageStatus.Active
            return 'ok'
        }
        // Engine's answer to the sweep: storage of `host` gone, or not.
        function cleared(host, failed) {
            var view = findIn(loader.item, 'webxdcView')
            if (!view) { return 'missing:webxdcView' }
            view.recvAsyncMessage('piirit:cleared', { host: host, failed: failed })
            return 'ok'
        }
        // Leaving for good: a popped page is destroyed, and so is one
        // whose stack was replaced.
        function leave() {
            loader.setSource('', {})
            return 'ok'
        }
    }
";

/// Value recorded under `label`.
fn value_of(steps: &[(&str, String)], label: &str) -> String {
    steps
        .iter()
        .find(|(name, _)| *name == label)
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

/// Whether anything still listens where app was served: stopped host refuses connection.
/// Only way to tell running app from stopped; page holding it may be gone.
fn reachable(url: &str) -> String {
    let rest = url.strip_prefix("http://").unwrap_or(url);
    let Some(authority) = rest.split('/').next().filter(|at| at.contains(':')) else {
        return format!("no-address:{url}");
    };
    match common::http::dial(authority) {
        Ok(_) => "yes".to_string(),
        Err(_) => "no".to_string(),
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn the_page_runs_the_app_the_shim_serves_and_stops_it_on_the_way_out() {
    let temp = std::env::temp_dir().join(format!("piirit-webxdc-page-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
        std::env::set_var("XDG_DATA_HOME", temp.join("data"));
    }
    // Apps run earlier: one deleted, one of an account since removed. This one (1 5) not yet.
    let apps = temp.join("data/piirit/piirit/webxdc-apps");
    std::fs::create_dir_all(apps.parent().expect("apps dir")).expect("create data dir");
    std::fs::write(&apps, "1 999\n42 1\n").expect("write apps list");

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
                QString::from(common::page_url("WebxdcPage.qml")),
                1,
                5
            )
        );
        // Host not answered yet: page says working.
        record!(
            "early-url",
            call!("get", QString::from("webxdcView"), QString::from("url"))
        );
        record!(
            "early-busy",
            call!("get", QString::from("webxdcBusy"), QString::from("running"))
        );
        record!(
            "early-title",
            call!("get", QString::from("webxdcHeader"), QString::from("title"))
        );
    });

    plan.after(2, move || unsafe {
        // Served, but frame script not in: view stays empty.
        record!(
            "unguarded-url",
            call!("get", QString::from("webxdcView"), QString::from("url"))
        );
        record!("frames", call!("frames"));
        record!("guard", call!("guard"));
        record!(
            "url",
            call!("get", QString::from("webxdcView"), QString::from("url"))
        );
        // Served, not drawn: page says what it waits on.
        record!(
            "serving-busy",
            call!("get", QString::from("webxdcBusy"), QString::from("running"))
        );
        record!(
            "serving-said",
            call!("get", QString::from("webxdcWaiting"), QString::from("text"))
        );
        // Reason in the page's middle; banner empty until app draws.
        record!(
            "failed",
            call!("fail", QString::from("cannot serve the app: no such file"))
        );
        record!(
            "failed-said",
            call!("get", QString::from("webxdcWaiting"), QString::from("text"))
        );
        record!(
            "failed-shown",
            call!(
                "get",
                QString::from("webxdcWaiting"),
                QString::from("visible")
            )
        );
        record!(
            "failed-banner",
            call!("get", QString::from("errorBanner"), QString::from("text"))
        );
        record!(
            "failed-busy",
            call!("get", QString::from("webxdcBusy"), QString::from("running"))
        );
        // Banner clears its text in seconds: reason stays out of it until app is there.
        record!(
            "failed-banner",
            call!("get", QString::from("errorBanner"), QString::from("text"))
        );
        // Core back: tried anew, reason gone.
        record!("retried", call!("retry"));
        // Address came before engine took view: sweep not lost to it.
        record!("initialized", call!("initialize"));
        // The engine says it has the app.
        record!("arrived", call!("arrived"));
        record!(
            "busy",
            call!("get", QString::from("webxdcBusy"), QString::from("running"))
        );
        record!(
            "said",
            call!(
                "get",
                QString::from("webxdcWaiting"),
                QString::from("visible")
            )
        );
        record!(
            "title",
            call!("get", QString::from("webxdcHeader"), QString::from("title"))
        );
        record!(
            "banner",
            call!("get", QString::from("errorBanner"), QString::from("text"))
        );
        // Update refused under a running app: said over it.
        record!("not-sent", call!("notSent"));
        record!(
            "not-sent-banner",
            call!("get", QString::from("errorBanner"), QString::from("text"))
        );
        // Off its own address, back home.
        record!(
            "wander",
            call!("wander", QString::from("https://example.org/pay"))
        );
        record!(
            "served",
            call!("get", QString::from("webxdcView"), QString::from("url"))
        );
        record!("cover", call!("cover"));
    });

    // Deleted apps' hosts went to engine with app's address; cleared one leaves the list.
    plan.after(1, move || unsafe {
        record!(
            "frames",
            call!(
                "get",
                QString::from("webxdcView"),
                QString::from("frameScripts")
            )
        );
        record!(
            "listeners",
            call!(
                "get",
                QString::from("webxdcView"),
                QString::from("listeners")
            )
        );
        record!(
            "sent",
            call!("get", QString::from("webxdcView"), QString::from("sent"))
        );
        record!(
            "sweep-done",
            call!("cleared", QString::from("acc1-msg999.localhost"), 0)
        );
        record!(
            "sweep-failed",
            call!("cleared", QString::from("acc42-msg1.localhost"), 8)
        );
    });
    let swept = apps.clone();
    plan.until(1, 50, move |_| {
        !std::fs::read_to_string(&swept)
            .unwrap_or_default()
            .contains("1 999")
    });
    plan.after(1, move || unsafe {
        // Covered: app still there and served; app that asked for picker awaits its answer.
        record!(
            "after-cover",
            call!("get", QString::from("webxdcView"), QString::from("url"))
        );
        record!(
            "served-covered",
            reachable(&value_of(&*steps_ptr, "served"))
        );
        record!("deleted", call!("deleted"));
    });

    plan.after(1, move || unsafe {
        // Not popped while covered: a pop would take the page on top.
        record!(
            "popped-covered",
            (*stack_ptr).pinned().borrow().log.to_string()
        );
        call!("uncover");
        record!("popped", (*stack_ptr).pinned().borrow().log.to_string());
        record!("leave", call!("leave"));
    });

    plan.after(1, move || unsafe {
        // Left: page and its host gone.
        record!(
            "after-leave",
            call!("get", QString::from("webxdcView"), QString::from("url"))
        );
        record!("served-after", reachable(&value_of(&*steps_ptr, "served")));
        record!(
            "map",
            call!("loadMap", QString::from(common::page_url("WebxdcPage.qml")))
        );
    });

    plan.until(1, 10, move |last| unsafe {
        call!("guard");
        let url = call!("get", QString::from("webxdcView"), QString::from("url"));
        let done = !url.is_empty();
        if done || last {
            record!("map-url", url);
            record!(
                "map-title",
                call!("get", QString::from("webxdcHeader"), QString::from("title"))
            );
            record!(
                "map-subtitle",
                call!(
                    "get",
                    QString::from("webxdcHeader"),
                    QString::from("subtitle")
                )
            );
            // Back home keeps where to look.
            call!("wander", QString::from("https://example.org/pay"));
            record!(
                "map-home",
                call!("get", QString::from("webxdcView"), QString::from("url"))
            );
            // A window kept WebRTC: app gone, reason shown.
            call!("arrived");
            record!("unguarded", call!("unguard"));
            // App drawn before, core back after: reason stays, on page.
            record!("unguarded-retried", call!("retry"));
            record!(
                "unguarded-said",
                call!(
                    "get",
                    QString::from("webxdcWaiting"),
                    QString::from("visible")
                )
            );
            record!(
                "unguarded-banner",
                call!("get", QString::from("errorBanner"), QString::from("text"))
            );
            record!(
                "empty",
                call!(
                    "loadEmpty",
                    QString::from(common::page_url("NoLocationsPage.qml"))
                )
            );
            for (label, name, property) in [
                ("empty-title", "header", "title"),
                ("empty-subtitle", "header", "description"),
                ("empty-shown", "placeholder", "enabled"),
                ("empty-text", "placeholder", "text"),
                ("empty-hint", "placeholder", "hintText"),
            ] {
                record!(
                    label,
                    call!("get", QString::from(name), QString::from(property))
                );
            }
        }
        done
    });

    plan.after(1, move || unsafe {
        record!(
            "silent-load",
            call!("loadMap", QString::from(common::page_url("WebxdcPage.qml")))
        );
        record!("silent", call!("silent"));
    });
    plan.until(1, 50, move |last| unsafe {
        let shown = call!("shown");
        if shown.starts_with("about:blank|") || last {
            record!("silent-shown", shown);
            (*engine_ptr).quit();
            return true;
        }
        false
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

    assert_eq!(value("load"), "ok", "the page did not load. {context}");

    // Storage of deleted apps (#406): engine asked, list kept until it says done.
    assert!(
        value("frames").contains("webxdc/sweep.js;")
            && value("listeners").contains("piirit:cleared;"),
        "the sweep's frame script or its answer was not set up. {context}"
    );
    assert_eq!(
        value("sent")
            .split(';')
            .filter(|sent| sent.starts_with("piirit:clear "))
            .collect::<Vec<_>>(),
        [r#"piirit:clear {"hosts":["acc1-msg999.localhost","acc42-msg1.localhost"]}"#],
        "the engine was not asked once to clear exactly the deleted apps' storage. {context}"
    );
    let left = std::fs::read_to_string(&apps).unwrap_or_default();
    assert!(
        !left.contains("1 999\n") && left.contains("42 1\n") && left.contains("1 5\n"),
        "the sweep list lost an app not yet cleared, kept a cleared one, or missed the one \
         opened: {left:?}. {context}"
    );
    assert_eq!(
        value("early-url"),
        "",
        "the view was pointed somewhere before the app was served. {context}"
    );
    assert_eq!(
        value("early-busy"),
        "true",
        "the page said nothing while the app was coming up. {context}"
    );
    assert_eq!(
        value("early-title"),
        "Checkers",
        "the page did not carry over the name the row already knew. {context}"
    );

    assert_eq!(value("silent-load"), "ok", "{context}");
    assert_eq!(value("silent"), "ok", "{context}");
    assert_eq!(
        value("silent-shown"),
        "about:blank|Piirit could not block this app's internet access.",
        "a guard that never answered left the page waiting for good. {context}"
    );
    assert_eq!(
        value("unguarded"),
        "about:blank|0|true|Piirit could not block this app's internet access.|",
        "a view the guard reported as still holding WebRTC kept its app, or \
         did not say so for good. {context}"
    );
    assert_eq!(
        value("unguarded-url"),
        "",
        "the view was pointed at the app before the frame script that takes \
         WebRTC away reported in. {context}"
    );
    assert!(
        value("frames").contains("webxdc/guard.js;")
            && value("frames").contains("|piirit:guarded;"),
        "the page did not load the WebRTC guard and listen for it: {}. \
         {context}",
        value("frames")
    );
    assert_eq!(
        value("guard"),
        "ok",
        "the page did not ask the guard once the engine took the view. {context}"
    );
    assert!(
        value("url").starts_with("http://acc1-msg5.localhost:"),
        "the view was not pointed at the app the shim serves: {}. {context}",
        value("url")
    );
    assert!(
        value("url").contains("/webxdc-start/") && !value("url").contains('?'),
        "the view was not pointed at the app's start address: {}. {context}",
        value("url")
    );
    assert_eq!(
        value("serving-busy"),
        "true",
        "the page stopped saying it was working while the app had still \
         drawn nothing. {context}"
    );
    assert_eq!(
        value("serving-said"),
        "Starting the app",
        "the page did not say it was working while the app had drawn \
         nothing. {context}"
    );
    let blocked = "Piirit could not block this app's internet access.";
    for (label, want) in [
        ("failed-banner", ""),
        ("retried", ""),
        (
            "not-sent-banner",
            "The app could not send your last change.",
        ),
        ("unguarded-retried", blocked),
        ("unguarded-said", "true"),
        ("unguarded-banner", ""),
    ] {
        assert_eq!(value(label), want, "{label}. {context}");
    }
    assert_eq!(value("failed"), "ok", "the page took no reason. {context}");
    assert_eq!(
        value("failed-said"),
        "cannot serve the app: no such file",
        "an app that will not open left the reader nothing to read once \
         the banner had cleared itself. {context}"
    );
    assert_eq!(
        value("failed-shown"),
        "true",
        "the reason an app will not open is not on the screen. {context}"
    );
    assert_eq!(
        value("failed-banner"),
        "",
        "the banner takes the reason with it as it clears itself. {context}"
    );
    assert_eq!(
        value("failed-busy"),
        "false",
        "the page is still saying it is working on an app that failed. \
         {context}"
    );
    assert_eq!(value("initialized"), "ok", "{context}");
    assert_eq!(value("arrived"), "ok", "the view did not arrive. {context}");
    assert_eq!(
        value("busy"),
        "false",
        "the page is still saying it is working after the app came up. {context}"
    );
    assert_eq!(
        value("said"),
        "false",
        "the page is still saying what it is waiting for after the app \
         came up. {context}"
    );
    assert_eq!(
        value("title"),
        "Checkers",
        "the header does not name the app the core says it is. {context}"
    );
    assert_eq!(
        value("banner"),
        "",
        "the page reported an error: {}. {context}",
        value("banner")
    );

    assert!(
        value("wander").starts_with("http://acc1-msg5.localhost:"),
        "an app navigated itself off its own address and stayed there: {}. \
         {context}",
        value("wander")
    );

    assert!(
        value("served").starts_with("http://acc1-msg5.localhost:"),
        "the app was never served, so there is nothing to stop: {}. \
         {context}",
        value("served")
    );
    assert_eq!(
        value("after-cover"),
        value("served"),
        "a page opened over the app took the app away from under it. \
         `sendToChat` opens the chat picker over the app at the app's own \
         request, so this is the app losing the answer to the very \
         request that asked. {context}"
    );
    assert_eq!(
        value("served-covered"),
        "yes",
        "nothing is listening where the app was served while its page is \
         merely covered: an app waiting on the picker it asked for is \
         waiting on a host that has stopped. {context}"
    );
    assert_eq!(
        value("after-leave"),
        "missing:webxdcView",
        "the page outlived being left. {context}"
    );
    assert_eq!(
        value("served-after"),
        "no",
        "the app is still being served after the page was left. {context}"
    );
    assert_eq!(
        value("popped-covered"),
        "",
        "a page running an app that was deleted while another page was over \
         it popped that page instead of itself. {context}"
    );
    assert_eq!(
        value("popped"),
        "pop;",
        "a page running an app that has been deleted stayed open. {context}"
    );
    // Map: opened on its point, under chat's name, and kept there.
    assert_eq!(value("map"), "ok", "{context}");
    assert!(
        value("map-url").starts_with("http://acc1-msg5.localhost:")
            && value("map-url").contains("/webxdc-start/")
            && value("map-url").ends_with("?poi=1.5,2.5"),
        "the map was not pointed where to look. {context}"
    );
    assert_eq!(
        value("map-title"),
        "Ada",
        "map not headed by chat. {context}"
    );
    assert_eq!(value("map-subtitle"), "Map", "{context}");
    assert_eq!(
        value("map-home"),
        value("map-url"),
        "the map lost where to look on coming back home. {context}"
    );
    // Nothing to show: page says so under same heading, starts no app.
    for (label, expected) in [
        ("empty", "ok"),
        ("empty-title", "Ada"),
        ("empty-subtitle", "Map"),
        ("empty-shown", "true"),
        ("empty-text", "No locations yet"),
        (
            "empty-hint",
            "Locations shared in the last 24 hours show here.",
        ),
    ] {
        assert_eq!(value(label), expected, "{label}: empty map page. {context}");
    }
}
