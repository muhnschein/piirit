//! Update installed while Piirit is open: said once when reader comes back (#583).
//!
//! Pages load from disk when first opened, so new ones ran against the old binary: a tapped chat
//! or accepted call failed. Said not over a backup or mid page change; next return says it.

// Qt harness: see qml_startup.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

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
                pushed += 1
                last = page.createObject(probe)
                return last
            }
        }
        QtObject { id: backup }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, {})
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function comeBack() {
            loader.item.appActive = false
            loader.item.appActive = true
            return '' + pageStack.pushed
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
fn an_update_installed_under_the_open_app_is_said_once_on_return() {
    let temp = std::env::temp_dir().join(format!("piirit-qml-updated-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // `EnterKey` has no stub; see common::qml_tree_without_enter_key.
    let tree = common::qml_tree_without_enter_key();

    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }

    piirit_shim::register_qml_types();
    common::register_cover_enum();
    common::register_dbus_enum();

    let main_qml = tree.join("piirit.qml");
    piirit_shim::remember_installed(&main_qml);

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.set_property(
        "rpcServerPath".into(),
        QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from(QString::from($arg))),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);
    let window = format!("file://{}", main_qml.display());
    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        let steps = &mut *steps_ptr;
        steps.push(("load", call!("load", window.as_str())));
        steps.push(("no update", call!("comeBack")));

        // As rpm does it: new file renamed over the old.
        let new = main_qml.with_extension("qml;new");
        std::fs::copy(&main_qml, &new).expect("new version");
        std::fs::rename(&new, &main_qml).expect("put in place");

        steps.push(("backup up", call!("setPaused", "true")));
        steps.push(("over a backup", call!("comeBack")));
        steps.push(("backup done", call!("setPaused", "false")));
        call!("setBusy", "true");
        steps.push(("mid page change", call!("comeBack")));
        call!("setBusy", "false");
        steps.push(("update", call!("comeBack")));
        steps.push(("words", call!("said")));
        steps.push(("again", call!("comeBack")));
    });
    plan.after(0, move || unsafe {
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let expected = [
        ("load", "ok"),
        ("no update", "0"),
        ("backup up", "true"),
        ("over a backup", "0"),
        ("backup done", "false"),
        ("mid page change", "0"),
        ("update", "1"),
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
