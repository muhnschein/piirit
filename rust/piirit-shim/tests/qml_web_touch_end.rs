//! Web page left by a back swipe: engine told the touch is over, once, as page starts to leave
//! (#493). Which pages do it: `qml_syntax.rs`. That engine then frees the page: device question.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Sailfish.WebView 1.0
    Item {
        Page { id: page }
        WebView { id: view; width: 540; height: 800 }
        Loader { id: holder }
        // Touches after each status, `|` between.
        function ends(url) {
            holder.setSource(url, { host: page, web: view })
            if (holder.status !== Loader.Ready) { return 'load-failed' }
            return [PageStatus.Activating, PageStatus.Active, PageStatus.Deactivating,
                    PageStatus.Inactive, PageStatus.Activating, PageStatus.Active,
                    PageStatus.Deactivating].map(function (status) {
                view.touches = ''
                page.status = status
                return view.touches
            }).join('|')
        }
    }
";

#[test]
fn the_engine_hears_the_touch_end_as_the_page_leaves() {
    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));

    let got = engine.invoke_method(
        "ends".into(),
        &[QVariant::from(QString::from(common::component_url(
            "WebTouchEnd.qml",
        )))],
    );
    assert_eq!(
        QString::from_qvariant(got)
            .map(|got| got.to_string())
            .as_deref(),
        Some("||move 5400,400;end 5400,400;||||move 5400,400;end 5400,400;")
    );
}
