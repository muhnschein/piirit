//! What a bubble shows of something big: long picture cropped, sticker at sticker size, caption of
//! a file not here yet with a way to its rest.

#![allow(clippy::expect_used, clippy::arithmetic_side_effects)]

use std::rc::Rc;

use qmetaobject::*;

mod common;

/// Bubble 540 wide: content at most 405. Sticker's side 360: 2 x the stub's `itemSizeExtraLarge`.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        width: 540
        height: 900
        Loader { id: loader }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function load(url, properties) {
            loader.setSource('', {})
            var all = JSON.parse(properties)
            all.width = 540
            loader.setSource(url, all)
        }
        function picture() {
            var image = findIn(loader.item, 'attachmentImage')
            return Math.round(image.width) + 'x' + Math.round(image.height) + ' '
                   + (image.fillMode === Image.PreserveAspectCrop ? 'cropped' : 'whole')
                   + ' in ' + Math.round(loader.item.contentWidth)
        }
        function wide() { return '' + Math.round(loader.item.contentWidth) }
        function caption() {
            return 'cut=' + findIn(loader.item, 'messageLabel').truncated
                   + ' offer=' + findIn(loader.item, 'bodyActions').visible
                   + ' ' + findIn(loader.item, 'downloadButton').text
        }
    }
";

/// What probe's `read` says of a bubble with `properties`.
fn bubble(properties: &serde_json::Value, read: &'static str) -> String {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));
    let engine_handle = engine.handle();
    let said: Rc<std::cell::RefCell<String>> = Rc::default();
    let mut plan = common::Plan::default();
    let properties = properties.to_string();
    plan.after(0, move || {
        let url = QString::from(common::component_url("MessageDelegate.qml"));
        engine_handle.invoke_method(
            "load".into(),
            &[url.into(), QString::from(properties).into()],
        );
    });
    let seen = Rc::clone(&said);
    plan.after(1, move || {
        let answer = engine_handle.invoke_method(read.into(), &[]);
        *seen.borrow_mut() = QString::from_qvariant(answer)
            .map(|value| value.to_string())
            .unwrap_or_default();
        engine_handle.quit();
    });
    plan.run();
    engine.exec();
    let said = said.borrow().clone();
    said
}

/// Drawn size of a picture of `width` x `height`.
fn drawn(kind: &str, width: usize, height: usize) -> String {
    drawn_with_text(kind, width, height, "")
}

fn drawn_with_text(kind: &str, width: usize, height: usize, text: &str) -> String {
    bubble(
        &serde_json::json!({"viewType": kind, "filePath": bitmap(kind, width, height),
            "fileName": "a.pbm", "imageWidth": width, "imageHeight": height,
            "messageText": text}),
        "picture",
    )
}

/// Picture of `width` x `height`, in a folder named after `kind`.
fn bitmap(kind: &str, width: usize, height: usize) -> std::path::PathBuf {
    let file = common::temp_tree(&format!("bubble-{kind}-{height}")).join("a.pbm");
    // Plain bitmap, one bit a pixel: Qt reads it, no encoder needed.
    let mut bitmap = format!("P4\n{width} {height}\n").into_bytes();
    bitmap.resize(bitmap.len() + width.div_ceil(8) * height, 0x55);
    std::fs::create_dir_all(file.parent().expect("a directory")).expect("create temp dirs");
    std::fs::write(&file, bitmap).expect("write the picture");
    file
}

#[test]
fn a_long_screenshot_is_cropped_as_a_video_is() {
    assert_eq!(drawn("Image", 1080, 10_000), "405x720 cropped in 405");
}

#[test]
fn an_ordinary_picture_is_shown_whole() {
    assert_eq!(drawn("Image", 1000, 1500), "405x608 whole in 405");
}

#[test]
fn a_sticker_is_smaller_than_a_photo() {
    assert_eq!(drawn("Sticker", 256, 256), "360x360 whole in 360");
}

#[test]
fn a_sticker_stays_that_size_in_a_bubble_its_text_widens() {
    assert_eq!(
        drawn_with_text("Sticker", 256, 256, &"a long text ".repeat(9)),
        "360x360 whole in 405"
    );
}

#[test]
fn a_stickers_long_file_name_does_not_widen_its_bubble() {
    let file = bitmap("Sticker-named", 256, 256);
    let wide = |kind: &str| {
        bubble(
            &serde_json::json!({"viewType": kind, "filePath": file,
                "fileName": "a name as long as some clients give a sticker.webp"}),
            "wide",
        )
    };
    assert_eq!(wide("Sticker"), "360");
    // File draws the name.
    assert_eq!(wide("File"), "405");
}

#[test]
fn a_tall_sticker_is_whole_in_its_square() {
    assert_eq!(drawn("Sticker", 256, 512), "360x360 whole in 360");
}

/// Caption of `lines` lines as core hands it over: whole, kind and size of file at its end.
fn held(lines: usize, file: &str) -> String {
    let mut text: Vec<String> = (1..lines).map(|line| format!("line {line}")).collect();
    text.push(format!("THE END [{file} – 3.00 MiB]"));
    bubble(
        &serde_json::json!({"viewType": "Text", "downloadState": "Available",
            "messageText": text.join("\n")}),
        "caption",
    )
}

#[test]
fn a_held_back_message_offers_the_rest_of_its_caption_and_says_what_is_held() {
    assert_eq!(
        held(25, "Video"),
        "cut=true offer=true ⬇ Download · Video – 3.00 MiB"
    );
    assert_eq!(
        held(25, "Talk [final].mkv"),
        "cut=true offer=true ⬇ Download · Talk [final].mkv – 3.00 MiB"
    );
}

#[test]
fn a_held_back_message_shown_whole_does_not_say_it_twice() {
    assert_eq!(held(2, "Video"), "cut=false offer=false ⬇ Download");
}
