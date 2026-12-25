//! WebP picture is drawn where Qt has no plugin of its own, as on Sailfish OS (issue #557):
//! app's (`src/webp.rs`) answers for `Image` and image provider.

// Qt harness: see qml_share.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::render_picture;
use qmetaobject::*;

mod common;

/// 5 by 3, no loss: red, right two columns half see-through blue.
const STICKER: &[u8] =
    b"RIFF\x22\x00\x00\x00WEBPVP8L\x15\x00\x00\x00/\x04\x80\x00\x10\x0f0(\x83\xfc\x8a\xff\xff\
    \x01\x06\x0fz\x10\xd1\xff\x00\x00";

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        property alias source: picture.source
        Image { id: picture }
        function look(url) {
            picture.source = url
            return (picture.status === Image.Ready) + ' ' + picture.implicitWidth + 'x'
                   + picture.implicitHeight
        }
    }
";

#[test]
fn a_webp_picture_is_drawn_with_the_apps_own_decoder() {
    let temp = common::temp_tree("webp");
    // Suffix or none: content tells.
    let named = temp.join("sticker.webp");
    let bare = temp.join("sticker");
    let broken = temp.join("broken.webp");
    let huge = temp.join("huge.webp");
    std::fs::write(&named, STICKER).expect("sticker");
    std::fs::write(&bare, STICKER).expect("sticker");
    std::fs::write(&broken, &STICKER[..30]).expect("half a sticker");
    // Says 16384 by 16384: a gigabyte.
    let mut bytes = STICKER.to_vec();
    bytes[21..25].copy_from_slice(&0x1fff_ffff_u32.to_le_bytes());
    std::fs::write(&huge, bytes).expect("huge sticker");

    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    piirit_shim::register_qml_types();
    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(PROBE_QML));
    let mut look = |path: &std::path::Path| {
        let url = QString::from(format!("file://{}", path.display()));
        QString::from_qvariant(engine.invoke_method("look".into(), &[url.into()]))
            .expect("text")
            .to_string()
    };
    assert_eq!(look(&named), "true 5x3");
    assert_eq!(look(&bare), "true 5x3");
    assert_eq!(look(&broken), "false 0x0");
    assert_eq!(look(&huge), "false 0x0");

    let id = format!("photo?file={}", named.display());
    let (pixels, width, _) = render_picture(&id, 5, 3).expect("a picture");
    assert_eq!((pixels[0], pixels[width - 1]), (0xffc8_2814, 0x8000_00ff));
}
