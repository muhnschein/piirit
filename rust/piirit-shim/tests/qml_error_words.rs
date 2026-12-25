//! What reader is told when something fails: core's own message, or words for shim's reason.
//! No program names, numbers, paths.

// Qt harness: see qml_voice.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        QtObject { id: stack; property bool busy: false; function pop() {} }
        function stackObject() { return stack }
        Loader { id: page }
        Loader { id: banner }
        property var reasons: []
        function failed(what, reason) { reasons.push({ what: what, reason: reason }) }
        ContactList { id: scanned; account_id: 1; onError: failed('code', message) }
        ChatInfo { id: info; account_id: 1; chat_id: 1; onError: failed('add', message) }
        FileSaver { id: saver; onError: failed('save', message) }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            for (var i = 0; node.children && i < node.children.length; i++) {
                var hit = findIn(node.children[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function fail(pageUrl, bannerUrl) {
            page.setSource(pageUrl, { displayName: 'Bo', providerQr: 'dcaccount:fail.invalid' })
            page.item.status = 2
            banner.source = bannerUrl
            scanned.join_by_invite('just some text')
            info.add_members([99])
            saver.save('/nowhere/at/all.jpg', '/proc/nowhere')
            // As core 2.73 says it, disk full.
            failed('core backup', 'Exporting backup to file failed: '
                   + 'No space left on device (os error 28)')
            failed('core database', 'database or disk is full: Error code 13: '
                   + 'database or disk is full')
            failed('core quota', 'Disk quota exceeded (os error 122)')
            failed('core closed folder', 'could not export database: failed to attach backup '
                   + 'database: unable to open database: /nowhere/a.db: Error code 14: '
                   + 'unable to open database file')
            failed('core folder', 'Exporting backup to file failed: '
                   + 'Permission denied (os error 13)')
            // As core and GStreamer say it on a German phone.
            failed('core offline', 'Konfiguration fehlgeschlagen. Fehler: Could not find DNS '
                   + 'resolutions for relay.invalid:443. Check server hostname and your network')
            failed('core refused', 'Konfiguration fehlgeschlagen. Fehler: All connection '
                   + 'attempts failed: 192.0.2.1:443: Connection refused (os error 111)')
            failed('core unreachable', 'Network is unreachable (os error 101)')
            failed('recorder', 'Internal data stream error.')
            failed('core other', 'No such file or directory (os error 2)')
        }
        // Pages that show it outside the banner.
        function onPage(url, name) {
            page.setSource(url, {})
            page.item.errorMessage = 'not started'
            return findIn(page.item, name).text
        }
        function profileSaid() {
            return page.item ? findIn(page.item, 'errorLabel').text : ''
        }
        // Each reason as the page's banner words it.
        function said() {
            return reasons.map(function(one) {
                banner.item.text = one.reason
                return one.what + ': ' + findIn(banner.item, 'errorLabel').text
            }).sort().join('|')
        }
    }
";

#[test]
fn the_reader_is_told_in_plain_words() {
    let temp = common::temp_tree("error-words");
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
            .map(|text| text.to_string())
            .unwrap_or_default()
    };
    let mut told = (String::new(), String::new());
    let told_ptr: *mut (String, String) = std::ptr::addr_of_mut!(told);
    let mut on_pages = Vec::new();
    let on_pages_ptr: *mut Vec<String> = std::ptr::addr_of_mut!(on_pages);
    let mut plan = common::Plan::default();
    plan.after(1, move || {
        let page = QString::from(common::page_url("ProfileSetupPage.qml"));
        let banner = QString::from(common::component_url("Banner.qml"));
        call("fail", &[page.into(), banner.into()]);
    });
    plan.until(1, 20, move |last| unsafe {
        let now = (call("profileSaid", &[]), call("said", &[]));
        let done = (!now.0.is_empty() && now.1.matches('|').count() == 12) || last;
        if done {
            *told_ptr = now;
            for (page, label) in [
                ("RestoreProfilePage.qml", "errorLabel"),
                ("WebxdcPage.qml", "webxdcWaiting"),
            ] {
                let page = QString::from(common::page_url(page));
                (*on_pages_ptr).push(call("onPage", &[page.into(), QString::from(label).into()]));
            }
            (*engine_ptr).quit();
        }
        done
    });
    plan.run();
    engine.exec();

    assert_eq!(
        on_pages,
        ["Piirit is not ready. Please try again, or restart Piirit."; 2]
    );
    assert_eq!(told.0, "cannot resolve chatmail server");
    assert_eq!(
        told.1.split('|').collect::<Vec<_>>(),
        [
            "add: Some people could not be added.",
            "code: This is not an invite code or invite link.",
            "core backup: The storage is full.",
            "core closed folder: The file could not be saved.",
            "core database: The storage is full.",
            "core folder: The file could not be saved.",
            "core offline: The server could not be reached. Please check your internet connection.",
            "core other: No such file or directory (os error 2)",
            "core quota: The storage is full.",
            "core refused: The server could not be reached. Please check your internet connection.",
            "core unreachable: The server could not be reached. Please check your internet connection.",
            "recorder: The file could not be saved.",
            "save: The file could not be saved.",
        ]
    );
}
