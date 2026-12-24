//! A failed backup says so till next try, no clock and no tap clears it: else the page looks as if
//! nothing had been started. Same for a failed relay, profile, second device.

// Qt harness: see qml_backup.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader }
        function open(url, documents) {
            StandardPaths.documents = documents
            loader.setSource(url, { accountId: 1, currentAccountId: 1 })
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
        function start() { findIn(loader.item, 'writeButton').clicked(); return 'ok' }
        // Every text the page shows, in tree order.
        function texts(node) {
            node = node || loader.item
            var out = []
            if (node.visible === false) { return '' }
            if (node.text !== undefined && ('' + node.text).length > 0) { out.push(node.text) }
            for (var i = 0; node.children && i < node.children.length; i++) {
                var below = texts(node.children[i])
                if (below.length > 0) { out.push(below) }
            }
            return out.join(' | ')
        }
        function shown() { return texts(null) }
        function tap() {
            var banner = findIn(loader.item, 'errorBanner')
            banner.dismissed()
            return '' + banner.timeout
        }
        /// Failure on another page of the kind, tapped: words left, seconds to clear.
        function keeps(url) {
            loader.setSource('', {})
            loader.setSource(url, {})
            loader.item.errorMessage = 'refused'
            var banner = findIn(loader.item, 'errorBanner')
            banner.dismissed()
            return banner.text + '/' + banner.timeout
        }
    }
";

#[test]
fn a_failure_stays_on_the_page_it_happened_on() {
    let temp = common::temp_tree("failure-stays");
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
    engine.load_data(QByteArray::from(PROBE_QML));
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
    let seen: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    // Fake core refuses a folder named `fail...`.
    let refused = QString::from(temp.join("fail-Documents").to_string_lossy().into_owned());
    let mut plan = common::Plan::default();
    plan.after(1, move || {
        let page = QString::from(common::page_url("BackupPage.qml"));
        call("open", &[QVariant::from(page), QVariant::from(refused)]);
    });
    let (before, failed, later) = (seen.clone(), seen.clone(), seen.clone());
    plan.after(1, move || {
        before.borrow_mut().push(call("shown", &[]));
        call("start", &[]);
    });
    plan.after(1, move || failed.borrow_mut().push(call("shown", &[])));
    plan.after(0, move || unsafe {
        let seconds = call("tap", &[]);
        later.borrow_mut().push(call("shown", &[]));
        later.borrow_mut().push(seconds);
        for page in [
            "ProfileSetupPage.qml",
            "AddRelayPage.qml",
            "SecondDevicePage.qml",
        ] {
            let url = QString::from(common::page_url(page));
            later.borrow_mut().push(call("keeps", &[url.into()]));
        }
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();
    let seen = seen.borrow();
    assert!(
        seen[1].contains("could not be written"),
        "the failure never showed: {}",
        seen[1]
    );
    assert_ne!(seen[1], seen[0], "nothing changed on the page");
    assert_eq!(seen[2], seen[1], "a tap took the failure away");
    assert_eq!(seen[3], "0", "seconds till the failure clears itself");
    assert_eq!(
        seen[4..],
        ["refused/0"; 3],
        "Add profile, Add a relay, Add a second device (words/seconds)"
    );
}
