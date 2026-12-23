//! Web pages' scale (#374): Salama's rule, per theme ratio. Which files set it: `qml_syntax.rs`.
//! That the engine draws at it is a device question.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Sailfish.WebEngine 1.0
    Item {
        Loader { id: holder }
        // Each in own load: scale is set as web page's file is made.
        function scales(url, ratios) {
            return ratios.split(' ').map(function (ratio) {
                holder.source = ''
                WebEngineSettings.pixelRatio = -1
                Theme.pixelRatio = Number(ratio)
                holder.source = url
                return holder.status === Loader.Ready ? WebEngineSettings.pixelRatio
                                                      : 'load-failed'
            }).join(' ')
        }
    }
";

#[test]
fn web_pages_take_salamas_scale() {
    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));

    // Sailfish's theme ratios. 1.5: Jolla Phone 2026.
    let got = engine.invoke_method(
        "scales".into(),
        &[
            QVariant::from(QString::from(common::component_url("WebScale.qml"))),
            QVariant::from(QString::from("1 1.25 1.5 1.75 2 2.5")),
        ],
    );
    assert_eq!(
        QString::from_qvariant(got)
            .map(|got| got.to_string())
            .as_deref(),
        Some("2 2 2.5 3 3.5 4.5")
    );
}
