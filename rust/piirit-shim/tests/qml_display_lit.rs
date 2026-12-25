//! Display held on where minutes pass without a touch: video or voice message recording, code for
//! a second device, profile copied over the network (#581). Only then, only with app in front.
//! Display itself is a stub: whether it stays lit is a device question.

// Qt harness: see qml_capture.rs.
#![allow(unsafe_code, unused_unsafe, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        property QtObject pageStack: QtObject {
            function pushAttached() { return null }
            function nextPage() { return null }
        }
        Loader { id: loader }
        function find(node, name) {
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = kids[i] ? find(kids[i], name) : null
                if (hit) { return hit }
            }
            return null
        }
        /// Lit idle, at work, at work in background, in front again, after.
        function lit(url, properties, display, work) {
            loader.setSource('', {})
            loader.setSource(url, JSON.parse(properties))
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.appActive = true
            var held = find(loader.item, display)
            var said = [held.preventBlanking]
            work(true)
            said.push(held.preventBlanking)
            loader.item.appActive = false
            said.push(held.preventBlanking)
            loader.item.appActive = true
            said.push(held.preventBlanking)
            work(false)
            said.push(held.preventBlanking)
            return said.join(',')
        }
        function filming(url) {
            return lit(url, '{}', 'captureDisplay', function (on) {
                if (on) { find(loader.item, 'modeOption1').clicked() }
                find(loader.item, 'shutter').clicked()
            })
        }
        function speaking(url) {
            return lit(url, '{}', 'voiceDisplay', function (on) {
                find(loader.item, 'recorder').recording = on
            })
        }
        function offering(url) {
            return lit(url, '{}', 'offerDisplay', function (on) {
                find(loader.item, 'device').running = on
            })
        }
        function restoring(url, from) {
            return lit(url, JSON.stringify({ from: from }), 'restoreDisplay', function (on) {
                loader.item.busy = on
            })
        }
    }
";

#[test]
fn the_display_stays_on_while_the_reader_waits_without_touching_it() {
    let temp = common::temp_tree("qml-display-lit");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    let mut call = |name: &str, args: &[String]| {
        let args: Vec<QVariant> = args
            .iter()
            .map(|arg| QString::from(arg.as_str()).into())
            .collect();
        QString::from_qvariant(engine.invoke_method(name.into(), &args))
            .unwrap_or_default()
            .to_string()
    };

    let held = "false,true,false,true,false";
    assert_eq!(
        call("filming", &[common::page_url("CapturePage.qml")]),
        held
    );
    assert_eq!(
        call("speaking", &[common::component_url("VoiceBar.qml")]),
        held
    );
    assert_eq!(
        call("offering", &[common::page_url("SecondDevicePage.qml")]),
        held
    );
    let restore = common::page_url("RestoreProfilePage.qml");
    assert_eq!(call("restoring", &[restore.clone(), "device".into()]), held);
    // From a file: nobody waits on the network.
    assert_eq!(
        call("restoring", &[restore, "file".into()]),
        "false,false,false,false,false"
    );
}
