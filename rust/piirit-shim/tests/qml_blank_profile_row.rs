//! Account of a failed "Add profile" is no profile: no nameless row in Profiles, not counted where
//! several profiles are told apart.

// Qt harness: see qml_voice.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        property int failures: 0
        Loader { id: loader }
        Connections {
            target: core
            onProfile_created: core.create_profile('Bo', 'dcaccount:fail.invalid')
            onProfile_error: { failures = failures + 1; core.refresh_accounts() }
        }
        function add() { core.create_profile('Ada', 'dcaccount:nine.testrun.org'); return 'ok' }
        function open(url) { loader.setSource(url, { currentAccountId: 1 }); return '' + failures }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                    ? findIn(node.contentItem, name) : null
        }
        /// Name over the block list: with several profiles only.
        function named(url) {
            loader.setSource(url, { accountId: 1 })
            return '' + findIn(loader.item, 'blockedProfileLabel').visible
        }
        /// Page over Profiles hides it as Silica does: row keeps its height, list its place.
        function covered() {
            var row = findIn(loader.item, 'profileRow1')
            var before = row.contentHeight
            loader.visible = false
            var same = before > 0 && row.contentHeight === before
            loader.visible = true
            return '' + same
        }
        // Every visible row as `name/address`.
        function rows() {
            var out = []
            for (var id = 1; id < 5; id++) {
                var row = findIn(loader.item, 'profileRow' + id)
                if (row && row.visible) {
                    out.push(findIn(row, 'contactName').text + '/'
                             + findIn(row, 'contactAddress').text)
                }
            }
            return out.join(', ')
        }
    }
";

#[test]
fn a_failed_attempt_leaves_no_nameless_row_in_profiles() {
    let temp = common::temp_tree("blank-profile-row");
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
    let seen: std::rc::Rc<std::cell::RefCell<(String, String, String, String)>> =
        std::rc::Rc::default();
    let mut plan = common::Plan::default();
    plan.after(1, move || {
        call("add", &[]);
    });
    let failures = seen.clone();
    plan.after(2, move || {
        let page = QString::from(common::page_url("ProfilesPage.qml"));
        failures.borrow_mut().0 = call("open", &[QVariant::from(page)]);
    });
    let rows = seen.clone();
    plan.after(1, move || unsafe {
        rows.borrow_mut().1 = call("rows", &[]);
        rows.borrow_mut().3 = call("covered", &[]);
        let page = QString::from(common::page_url("SettingsPrivacyPage.qml"));
        rows.borrow_mut().2 = call("named", &[QVariant::from(page)]);
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let (failures, rows, named, covered) = seen.borrow().clone();
    assert_eq!(failures, "1", "the second profile was meant to fail once");
    assert!(
        rows.contains("Ada/") && !rows.split(", ").any(|row| row == "/"),
        "Profiles shows a row with neither name nor address (rows as name/address): {rows}"
    );
    assert_eq!(
        covered, "true",
        "rows collapse while a page covers Profiles"
    );
    assert_eq!(named, "false", "Privacy names the only finished profile");
}
