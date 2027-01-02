//! Update installed while Piirit is open: said once when reader comes back (#583).
//!
//! Pages load from disk when first opened, so new ones ran against the old binary: a tapped chat
//! or accepted call failed. Said after any call, backup or page change under way, not over it.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        id: probe
        property QtObject pageStack: QtObject {
            property var currentPage: null
            property int depth: 0
            property bool busy: false
            property bool paused: false
            property int pushed: 0
            property var last: null
            function find(func) {
                return paused && func({ pausesQuickActions: true }) ? backup : null
            }
            function push(page) {
                if (page.createObject === undefined) {
                    return callPage.createObject(probe)
                }
                pushed += 1
                last = page.createObject(probe)
                return last
            }
        }
        QtObject { id: backup }
        Component { id: callPage; Item { objectName: 'callPage' } }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, {})
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function leave() { loader.item.appActive = false; return 'ok' }
        function comeBack() { loader.item.appActive = true; return 'ok' }
        function pushed() { return '' + pageStack.pushed }
        function placeCall() { return '' + loader.item.placeCall(1, 1, false) }
        function callCenter() {
            var kids = loader.item.data
            for (var i = 0; i < kids.length; i++) {
                if (kids[i].objectName === 'callCenter') { return kids[i] }
            }
            return null
        }
        function showCall() { loader.item.showCall(); return 'ok' }
        function hangUp() { callCenter().decline(); return '' + loader.item.callBusy }
        // Call page leaves the stack.
        function closeCallPage() {
            var page = callCenter().page
            if (!page) { return 'no call page' }
            callCenter().page = null
            page.destroy()
            return 'ok'
        }
        function setBusy(on) { pageStack.busy = on === 'true'; return 'ok' }
        // Backup page up. Depth: what window watches.
        function setPaused(on) {
            pageStack.paused = on === 'true'
            pageStack.depth += 1
            return '' + loader.item.quickActionsPaused
        }
        function said() {
            var found = []
            function look(item) {
                if (item.hintText !== undefined && item.enabled) {
                    found.push(item.text + '|' + item.hintText)
                }
                var kids = item.data || []
                for (var i = 0; i < kids.length; i++) { look(kids[i]) }
            }
            look(pageStack.last)
            return found.join(';')
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn an_update_installed_under_the_open_app_is_said_once_on_return() {
    let temp = std::env::temp_dir().join(format!("piirit-qml-updated-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // `EnterKey` has no stub; see common::qml_tree_without_enter_key.
    let tree = common::qml_tree_without_enter_key();

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));

    piirit_shim::register_qml_types();
    common::register_cover_enum();
    common::register_dbus_enum();

    let main_qml = tree.join("piirit.qml");
    piirit_shim::remember_installed(&main_qml);

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.set_property(
        "rpcServerPath".into(),
        QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_handle = engine.handle();
    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from(QString::from($arg))),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();
    let window = format!("file://{}", main_qml.display());
    let mut plan = common::Plan::default();
    macro_rules! step {
        ($label:expr, $value:expr) => {
            steps_handle.push(($label, $value))
        };
    }
    // Notice waits half a second between looks: each step reads what the one before led to.
    plan.after(1, move || {
        step!("load", call!("load", window.as_str()));
        call!("leave");
        call!("comeBack");
    });
    plan.after(1, move || {
        step!("no update", call!("pushed"));
        // As rpm does it: new file renamed over the old.
        let new = main_qml.with_extension("qml;new");
        std::fs::copy(&main_qml, &new).expect("new version");
        std::fs::rename(&new, &main_qml).expect("put in place");
        call!("leave");
        step!("call", call!("placeCall"));
        call!("comeBack");
    });
    plan.after(1, move || {
        step!("during a call", call!("pushed"));
        call!("closeCallPage");
    });
    plan.after(1, move || {
        step!("in it, its page left", call!("pushed"));
        call!("showCall");
    });
    plan.after(1, move || {
        step!("still in it", call!("hangUp"));
    });
    plan.after(1, move || {
        step!("over the call's page", call!("pushed"));
        step!("backup up", call!("setPaused", "true"));
        step!("call's page gone", call!("closeCallPage"));
    });
    plan.after(1, move || {
        step!("over a backup", call!("pushed"));
        call!("leave");
        step!("backup done", call!("setPaused", "false"));
    });
    plan.after(1, move || {
        step!("app away", call!("pushed"));
        call!("setBusy", "true");
        call!("comeBack");
    });
    plan.after(1, move || {
        step!("mid page change", call!("pushed"));
        call!("setBusy", "false");
    });
    plan.after(1, move || {
        step!("free", call!("pushed"));
        step!("words", call!("said"));
        call!("leave");
        call!("comeBack");
    });
    plan.after(1, move || {
        step!("again", call!("pushed"));
        engine_handle.quit();
    });
    plan.run();
    engine.exec();
    let steps = steps.take();

    let expected = [
        ("load", "ok"),
        ("no update", "0"),
        ("call", "true"),
        ("during a call", "0"),
        ("in it, its page left", "0"),
        ("still in it", "false"),
        ("over the call's page", "0"),
        ("backup up", "true"),
        ("call's page gone", "ok"),
        ("over a backup", "0"),
        ("backup done", "false"),
        ("app away", "0"),
        ("mid page change", "0"),
        ("free", "1"),
        ("words", "Piirit was updated|Restart Piirit."),
        ("again", "1"),
    ];
    let seen: Vec<(&str, &str)> = steps
        .iter()
        .map(|(at, value)| (*at, value.as_str()))
        .collect();
    assert_eq!(seen, expected);
    std::fs::remove_dir_all(&temp).ok();
}
