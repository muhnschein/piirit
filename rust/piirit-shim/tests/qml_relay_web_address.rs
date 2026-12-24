//! Relay pasted as web address goes to core by name: core would post to the page itself.

// Qt harness: see qml_voice.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        QtObject { id: stack; property bool busy: false }
        function stackObject() { return stack }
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
        // 'Other relay' picked on the dialog; the relay page has the field alone.
        function handed(url, typed) {
            loader.setSource('', {})
            loader.setSource(url, {})
            if (loader.item.otherIndex !== undefined) {
                findIn(loader.item, 'relayCombo').currentIndex = loader.item.otherIndex
            }
            findIn(loader.item, 'customField').text = typed
            return loader.item.providerQr
        }
    }
";

#[test]
fn a_relay_typed_as_a_web_address_is_asked_by_its_name() {
    let temp = common::temp_tree("relay-web-address");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(piirit_shim::DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    let stack = engine.invoke_method("stackObject".into(), &[]);
    engine.set_property("pageStack".into(), stack);
    // Address of core's own account page stays whole.
    let typed = [
        ("https://chat.example.org/", "chat.example.org"),
        (" HTTP://chat.example.org ", "chat.example.org"),
        ("https://chat.example.org/?lang=en#top", "chat.example.org"),
        ("https://chat.example.org:8443", "chat.example.org:8443"),
        ("chat.example.org", "chat.example.org"),
        ("chat.example.org/", "chat.example.org"),
        (
            "https://chat.example.org/new",
            "https://chat.example.org/new",
        ),
    ];
    for page in ["AddProfileDialog.qml", "AddRelayPage.qml"] {
        for (text, relay) in typed {
            let result = engine.invoke_method(
                "handed".into(),
                &[
                    QString::from(common::page_url(page)).into(),
                    QString::from(text).into(),
                ],
            );
            let handed = QString::from_qvariant(result).unwrap_or_default();
            assert_eq!(
                handed.to_string(),
                format!("dcaccount:{relay}"),
                "{page}, typed {text:?}"
            );
        }
    }
}
