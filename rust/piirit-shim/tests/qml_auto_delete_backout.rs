//! Backing out of "N messages will be deleted now" leaves the row on the stored setting, and the
//! question comes only for the latest choice: Off tapped before it asks nothing.

// Qt harness: see qml_auto_delete_flow.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import 'COMPONENTS'
    Item {
        Loader { id: loader }
        QtObject {
            id: stack
            property bool busy: false
            property int count: -1
            property int asked: 0
            property QtObject dialog: QtObject { signal accepted(); signal rejected() }
            function push(url, props) { asked++; count = props.count; return dialog }
        }
        function stackObject() { return stack }
        property int counts: 0
        Connections {
            target: core
            onAccount_added: core.refresh_accounts()
            onAuto_deletion_estimated: counts++
        }
        function addAccount() { core.add_account(); return 'ok' }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return (node.contentItem && node.contentItem !== node && findIn(node.contentItem, name))
                    || (node.menu && findIn(node.menu, name)) || null
        }
        // Tap on 'After 1 week' as stock Silica does it: item's clicked(), then
        // menu.activated(index) moves currentIndex (ComboBoxController.qml).
        function pickWeek(url) {
            loader.setSource(url, {})
            loader.item.status = PageStatus.Active
            tap(604800, 3)
            return 'ok'
        }
        function tap(seconds, index) {
            findIn(loader.item, 'deletionOption' + seconds).clicked()
            var combo = findIn(loader.item, 'deletionCombo')
            if (combo.automaticSelection) { combo.currentIndex = index }
        }
        /// An hour, then Off before core counted.
        function changeMind() {
            tap(3600, 1)
            tap(0, 0)
            return 'ok'
        }
        /// An hour, counted while the stack is busy, then Off.
        function changeMindLate() {
            stack.busy = true
            tap(3600, 1)
            return 'ok'
        }
        function off() {
            tap(0, 0)
            stack.busy = false
            return 'ok'
        }
        function counted() { return '' + counts }
        function questions() { return '' + stack.asked }
        function asked() { return stack.count >= 0 ? 'yes' : 'no' }
        function backOut() {
            stack.dialog.rejected()
            return loader.item.periodLabel(findIn(loader.item, 'deletionCombo').currentIndex)
                    + ' / ' + loader.item.periodLabel(loader.item.periodIndex(Settings.deleteDeviceAfter))
        }
    }
";

#[test]
fn backing_out_of_the_deletion_question_puts_the_row_back() {
    let temp = common::temp_tree("auto-delete-backout");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", common::fresh_journal(&temp));
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    let components = common::component_url("");
    engine.load_data(QByteArray::from(
        PROBE_QML.replace("COMPONENTS", &components).as_str(),
    ));
    let stack = engine.invoke_method("stackObject".into(), &[]);
    engine.set_property("pageStack".into(), stack);
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let call = move |name: &str, args: &[QVariant]| unsafe {
        let result = (*engine_ptr).invoke_method(name.into(), args);
        QString::from_qvariant(result)
            .map(|v| v.to_string())
            .unwrap_or_default()
    };
    let seen: std::rc::Rc<std::cell::RefCell<String>> = std::rc::Rc::default();
    let asked: std::rc::Rc<std::cell::RefCell<String>> = std::rc::Rc::default();
    let mut plan = common::Plan::default();
    plan.after(1, move || {
        call("addAccount", &[]);
    });
    plan.after(1, move || {
        let page = QString::from(common::page_url("SettingsMessagesPage.qml"));
        call("pickWeek", &[QVariant::from(page)]);
    });
    plan.until(1, 20, move |_| call("asked", &[]) == "yes");
    let shown = seen.clone();
    plan.after(1, move || {
        *shown.borrow_mut() = call("backOut", &[]);
        call("changeMind", &[]);
    });
    plan.until(1, 20, move |_| call("counted", &[]) == "2");
    plan.after(0, move || {
        call("changeMindLate", &[]);
    });
    plan.until(1, 20, move |_| call("counted", &[]) == "3");
    plan.after(0, move || {
        call("off", &[]);
    });
    let questions = asked.clone();
    plan.after(1, move || unsafe {
        *questions.borrow_mut() = call("questions", &[]);
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();
    assert_eq!(
        seen.borrow().as_str(),
        "Off / Off",
        "after backing out the row does not show the stored setting (row / stored)"
    );
    assert_eq!(
        asked.borrow().as_str(),
        "1",
        "Off was chosen, yet the question for the earlier period came up"
    );
}
