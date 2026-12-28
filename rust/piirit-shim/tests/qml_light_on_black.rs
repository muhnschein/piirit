//! Pages drawn on black, and controls over a picture, take Silica's light colours whatever the
//! ambience (#588); in a light one they are dark on black else. Stub ambience is a light one.
//! Colours themselves are a device question.

// Qt harness: see qml_gallery.rs.
#![allow(unsafe_code, unused_unsafe, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader }
        QtObject {
            id: call
            property string state: 'connected'
            property string peer_name: 'Ada'
            property string peer_avatar: ''
            property string reason: ''
            property string url: ''
            property bool has_video: true
            property bool local_video: false
            property bool remote_video: false
            property bool local_painted: false
            property bool remote_painted: false
            property bool camera: false
            property bool camera_unavailable: false
            property bool muted: false
            property bool microphone_unavailable: false
            property real connected_at: 0
        }
        function find(node, name) {
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = kids[i] ? find(kids[i], name) : null
                if (hit) { return hit }
            }
            return null
        }
        function said(item) {
            return item.palette.colorScheme === Theme.LightOnDark ? 'light' : 'ambience'
        }
        function page(url) {
            loader.setSource(url, {})
            return loader.status === Loader.Ready ? said(loader.item) : 'load-failed'
        }
        /// Voice, then their camera on; name's colour follows page's palette.
        function calling(url) {
            loader.setSource(url, { call: call })
            var voice = said(loader.item)
            call.remote_video = true
            loader.item.palette.primaryColor = '#123456'
            loader.item.palette.secondaryColor = '#654321'
            loader.item.palette.highlightColor = '#abcdef'
            return [voice, said(loader.item), find(loader.item, 'callName').color,
                    find(loader.item, 'callClock').color,
                    find(loader.item, 'callStatus').color,
                    find(loader.item, 'deviceFailure').color].join(',')
        }
        /// Items over camera picture in ambience's own highlight colour, and in its light one.
        function highlights(url) {
            loader.setSource(url, {})
            var ambience = 0
            var light = 0
            function look(node) {
                var colours = ['' + node.color, node.border ? '' + node.border.color : '']
                colours.forEach(function (colour) {
                    if (colour === '' + Theme.highlightColor) { ambience += 1 }
                    if (colour === '#00ff00') { light += 1 }
                })
                var kids = node.data !== undefined ? node.data : node.children
                for (var i = 0; kids && i < kids.length; i++) { if (kids[i]) { look(kids[i]) } }
            }
            look(loader.item)
            return ambience + ',' + (light > 0)
        }
        /// Scanner's buttons without camera picture, then over it.
        function scanning(url) {
            loader.setSource(url, {})
            var buttons = ['torchButton', 'typeLinkButton'].map(function (name) {
                return find(loader.item, name)
            })
            var off = buttons.map(said)
            loader.item.active = true
            return off.concat(buttons.map(said)).join(',')
        }
    }
";

#[test]
fn what_is_drawn_on_black_is_light_whatever_the_ambience() {
    let temp = common::temp_tree("qml-light-on-black");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    }
    piirit_shim::register_qml_types();
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));
    let mut call = |name: &str, url: String| {
        QString::from_qvariant(engine.invoke_method(name.into(), &[QString::from(url).into()]))
            .unwrap_or_default()
            .to_string()
    };
    for page in ["GalleryPage.qml", "CapturePage.qml", "PicturePage.qml"] {
        assert_eq!(call("page", common::page_url(page)), "light", "{page}");
    }
    assert_eq!(
        call("calling", common::page_url("CallPage.qml")),
        "ambience,light,#123456,#654321,#abcdef,#abcdef"
    );
    for url in [
        common::component_url("ZoomIndicator.qml"),
        common::component_url("ExposureSlider.qml"),
        common::component_url("CameraSettingsPanel.qml"),
        common::page_url("CapturePage.qml"),
    ] {
        assert_eq!(call("highlights", url.clone()), "0,true", "{url}");
    }
    assert_eq!(
        call("scanning", common::component_url("ScanView.qml")),
        "ambience,ambience,light,light"
    );
}
