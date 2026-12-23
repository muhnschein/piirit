//! One-line texts around the chat fit a phone's width in every language: a faded one loses its
//! end. "Sharing location" alone may fade, time left after it stays whole (`qml_location.rs`).
//!
//! Width at Jolla proportions, pixel ratio 1: 540 wide, `Theme.fontSizeSmall` 28, margins, tile,
//! icon, button, padding removed (`AttachmentBar.qml`, `SharingBar.qml`). Other phones scale
//! together. Text in `DejaVu Sans`, about a seventh wider than Sailfish's face. Indian scripts:
//! not in it, drawn in Noto (`fonts-noto-core`), taken as is.

// Qt harness: see qml_send_file.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;
use std::fs;
use std::path::PathBuf;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Text {
        font.family: 'DejaVu Sans'
        font.pixelSize: 28
        textFormat: Text.PlainText
        function wide(words) { text = words; return String(Math.ceil(implicitWidth)) }
    }
";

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
            let wide = (*engine_ptr).invoke_method(
                "wide".into(),
                &[QVariant::from(QString::from(words.as_str()))],
            );
            let wide: u32 = QString::from_qvariant(wide)
                .and_then(|wide| wide.to_string().parse().ok())
                .unwrap_or(u32::MAX);
            let indian = words.chars().any(|c| ('\u{900}'..='\u{dff}').contains(&c));
            let on_phone = if indian { wide } else { wide * 6 / 7 };
            if on_phone > *room {
                (*too_wide_ptr).push(format!("{language}: {words:?} {wide} in {room}"));
            }
        }
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    assert!(
        too_wide.is_empty(),
        "these lose their end on a phone (Indian ones only: is fonts-noto-core there?):\n{}",
        too_wide.join("\n")
    );
}
