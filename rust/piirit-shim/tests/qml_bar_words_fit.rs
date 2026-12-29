//! One-line texts around the chat fit a phone's width in every language: a faded one loses its
//! end. "Sharing location" alone may fade, time left after it stays whole (`qml_location.rs`).
//!
//! Width at Jolla proportions, pixel ratio 1: 540 wide, `Theme.fontSizeSmall` 28, margins, tile,
//! icon, button, padding removed (`AttachmentBar.qml`, `SharingBar.qml`). Other phones scale
//! together. Text in `DejaVu Sans`, about a seventh wider than Sailfish's face. Indian scripts:
//! not in it, each in its Noto (`fonts-noto-core`), taken as is.

// Qt harness: see qml_send_file.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::panic
)]

use qmetaobject::*;
use std::fs;
use std::path::PathBuf;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Text {
        font.pixelSize: 28
        textFormat: Text.PlainText
        function wide(words, face) {
            // Else host's pick among its fonts, or boxes.
            if (Qt.fontFamilies().indexOf(face) < 0) { return 'no font ' + face }
            font.family = face
            text = words
            return String(Math.ceil(implicitWidth))
        }
    }
";

/// Indian scripts of the catalogs: first letter's block, Noto face.
const INDIAN: [(u32, &str); 8] = [
    (0x0900, "Noto Sans Devanagari"),
    (0x0980, "Noto Sans Bengali"),
    (0x0a00, "Noto Sans Gurmukhi"),
    (0x0a80, "Noto Sans Gujarati"),
    (0x0b80, "Noto Sans Tamil"),
    (0x0c00, "Noto Sans Telugu"),
    (0x0c80, "Noto Sans Kannada"),
    (0x0d00, "Noto Sans Malayalam"),
];

/// Margin 24 each side, tile 70, padding 12, button 80.
const CARD: u32 = 540 - 24 - 70 - 12 - 80 - 24;
/// Margin 24 each side, icon 32, padding 6.
const ROW: u32 = 540 - 24 - 32 - 6 - 24;
/// Half the row at most, less margin, icon, padding.
const COMPACT: u32 = 540 / 2 - 32 - 6 - 24;

/// `source`'s translation in `context`; source itself in English.
fn translated(catalog: &str, context: &str, source: &str) -> String {
    let part = catalog
        .split("<context>")
        .find(|part| part.contains(&format!("<name>{context}</name>")))
        .unwrap_or_else(|| panic!("no {context} in a catalog; did lupdate stop running?"));
    let message = part
        .split("<message>")
        .find(|message| message.contains(&format!("<source>{source}</source>")))
        .unwrap_or_else(|| panic!("{context} no longer says {source:?}"));
    message
        .split("<translation>")
        .nth(1)
        .and_then(|rest| rest.split("</translation>").next())
        .unwrap_or(source)
        .replace("&apos;", "'")
}

/// Each language's texts at their widest, with room each has.
fn texts() -> Vec<(String, String, u32)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../translations");
    let mut found = Vec::new();
    for entry in fs::read_dir(&dir).expect("read translations/").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(language) = name
            .strip_prefix("piirit-")
            .and_then(|rest| rest.strip_suffix(".ts"))
        else {
            continue;
        };
        let catalog = fs::read_to_string(entry.path()).expect("read a catalog");
        let sharing = |source: &str| translated(&catalog, "SharingBar", source).replace("%1", "60");
        let mut add = |words: String, room: u32| found.push((language.to_string(), words, room));
        add(
            translated(&catalog, "AttachmentBar", "Making video smaller"),
            CARD,
        );
        for left in ["%1 min left", "%1 h left"] {
            add(format!(" · {}", sharing(left)), ROW / 2);
        }
        add(sharing("Location is not being sent"), ROW);
        for short in ["%1 min", "%1 h", "Not sent"] {
            add(sharing(short), COMPACT);
        }
    }
    found.sort();
    found
}

#[test]
fn bar_texts_fit_one_line_in_every_language() {
    let wanted = texts();
    assert!(
        wanted.len() >= 40 * 7,
        "only {} texts: a catalog is gone",
        wanted.len()
    );

    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut too_wide: Vec<String> = Vec::new();
    let too_wide_ptr: *mut Vec<String> = std::ptr::addr_of_mut!(too_wide);
    let mut plan = common::Plan::default();
    plan.after(0, move || unsafe {
        for (language, words, room) in &wanted {
            let indian = INDIAN.iter().find(|(block, _)| {
                words
                    .chars()
                    .any(|c| (*block..block + 0x80).contains(&u32::from(c)))
            });
            let face = indian.map_or("DejaVu Sans", |(_, face)| face);
            let wide = (*engine_ptr).invoke_method(
                "wide".into(),
                &[
                    QVariant::from(QString::from(words.as_str())),
                    QVariant::from(QString::from(face)),
                ],
            );
            let wide = QString::from_qvariant(wide)
                .map(|wide| wide.to_string())
                .unwrap_or_default();
            let fits = wide.parse::<u32>().is_ok_and(|wide| {
                let on_phone = if indian.is_some() { wide } else { wide * 6 / 7 };
                on_phone <= *room
            });
            if !fits {
                (*too_wide_ptr).push(format!("{language}: {words:?} {wide} in {room}"));
            }
        }
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    assert!(
        too_wide.is_empty(),
        "these lose their end on a phone:\n{}",
        too_wide.join("\n")
    );
}
