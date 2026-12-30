//! Landed message is announced, whatever else core says about list in same breath.
//!
//! Core follows `IncomingMsg` with `ChatlistItemChanged` in same ms (plus
//! `ChatlistChanged` if order moved). Announcement riding first refresh goes stale:
//! reader sees nothing. Fake sends pair.

// Qt harness: see qml_chat_list.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::panic
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

// Fake announces sent message as arrival (real core doesn't): lands without network.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        property string announced: ''
        ChatList {
            id: chats
            account_id: 1
            onMessage_arrived: {
                announced += chat_id + ':' + chat_name + ':' + sender + ':' + preview + ':'
                    + picture + '|'
            }
        }
        ChatInfo {
            id: info
            account_id: 1
            chat_id: 2
        }
        ChatMessages {
            id: messages
            account_id: 1
            chat_id: 2
            // Not on screen: arrival stays unread.
            reading_history: true
        }
        Connections {
            target: core
            onCore_event: {
                chats.handle_event(context_id, kind, payload_json)
                messages.handle_event(context_id, kind, payload_json)
            }
            onStatus_changed: {
                if (core.status === 'ready') { chats.reload(); messages.reload() }
            }
        }
        function loaded() { return '' + chats.count }
        function picture(path) { info.set_picture(path); return 'ok' }
        function land() { messages.send('ping'); return 'ok' }
        function heard() { return announced }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn an_arrival_is_announced_once_the_list_has_settled() {
    let temp = std::env::temp_dir().join(format!("piirit-list-announces-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    }
    // Opaque square picture: corners that come back see-through were cut.
    let picture = temp.join("chat-2.bmp");
    std::fs::write(&picture, common::bmp(64, 64, |_, _| (200, 40, 40))).expect("write the picture");
    let picture = picture.display().to_string();

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! call {
        ($name:expr) => {{
            let result = (*engine_ptr).invoke_method($name.into(), &[]);
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let mut plan = common::Plan::default();

    plan.after(2, move || unsafe {
        (*steps_ptr).push(("loaded", call!("loaded")));
        (*steps_ptr).push(("quiet", call!("heard")));
        let set = (*engine_ptr).invoke_method(
            "picture".into(),
            &[QVariant::from(QString::from(picture.as_str()))],
        );
        (*steps_ptr).push((
            "picture",
            QString::from_qvariant(set)
                .map(|value| value.to_string())
                .unwrap_or_default(),
        ));
    });

    plan.after(1, move || unsafe {
        (*steps_ptr).push(("land", call!("land")));
    });

    plan.after(2, move || unsafe {
        (*steps_ptr).push(("heard", call!("heard")));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(
        value("loaded"),
        "2",
        "the list did not load, so this proves nothing. {context}"
    );
    assert_eq!(
        value("quiet"),
        "",
        "something was announced before anything arrived. {context}"
    );
    assert_eq!(value("land"), "ok", "sending failed. {context}");
    assert_eq!(value("picture"), "ok", "{context}");
    // Message's own words, not row's ("last in <chat>" here). Picture: round copy in the cache,
    // as the platform crops square.
    let round = temp.join("cache/piirit/piirit/notify/chat-2-128.png");
    assert_eq!(
        value("heard"),
        format!("2:chat 2:Ada Lovelace:message 101:{}|", round.display()),
        "the arrival was not announced exactly once, with the chat's name, \
         its sender, its words and its round picture, after the list event that \
         follows it. {context}"
    );
    let (width, height, alpha) = png_alpha(&round);
    assert_eq!(
        (width, height),
        (128, 128),
        "the round picture is not 128 square"
    );
    let at = |x: usize, y: usize| alpha[y * width + x];
    assert_eq!(
        (at(0, 0), at(127, 0), at(0, 127), at(127, 127)),
        (0, 0, 0, 0),
        "the picture's corners were not cut away"
    );
    assert_eq!(
        (at(64, 64), at(64, 2), at(2, 64)),
        (255, 255, 255),
        "the picture's circle is not whole, edge to edge"
    );
    std::fs::remove_dir_all(&temp).ok();
}

/// Width, height and alpha per pixel of an 8-bit RGBA PNG (as Qt writes one), no image crate.
fn png_alpha(path: &std::path::Path) -> (usize, usize, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
    assert_eq!(
        &bytes[..8],
        b"\x89PNG\r\n\x1a\n",
        "{} is not a PNG",
        path.display()
    );
    let mut at = 8;
    let (mut width, mut height) = (0, 0);
    let mut data = Vec::new();
    while at + 8 <= bytes.len() {
        let length = u32::from_be_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) as usize;
        let kind = &bytes[at + 4..at + 8];
        let body = &bytes[at + 8..at + 8 + length];
        if kind == b"IHDR" {
            width = u32::from_be_bytes(body[0..4].try_into().expect("4 bytes")) as usize;
            height = u32::from_be_bytes(body[4..8].try_into().expect("4 bytes")) as usize;
            assert_eq!(
                (body[8], body[9]),
                (8, 6),
                "not 8-bit RGBA: no see-through corners"
            );
        } else if kind == b"IDAT" {
            data.extend_from_slice(body);
        }
        at += 12 + length;
    }
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&data).expect("inflate IDAT");
    let stride = width * 4;
    let mut rows: Vec<Vec<u8>> = Vec::with_capacity(height);
    for y in 0..height {
        let line = &raw[y * (stride + 1)..(y + 1) * (stride + 1)];
        let filter = line[0];
        let mut row = line[1..].to_vec();
        for x in 0..stride {
            let left = if x >= 4 { row[x - 4] } else { 0 };
            let up = if y > 0 { rows[y - 1][x] } else { 0 };
            let corner = if y > 0 && x >= 4 {
                rows[y - 1][x - 4]
            } else {
                0
            };
            let guess = match filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => u8::try_from((u16::from(left) + u16::from(up)) / 2).unwrap_or(u8::MAX),
                4 => {
                    let p = i16::from(left) + i16::from(up) - i16::from(corner);
                    let (pa, pb, pc) = (
                        (p - i16::from(left)).abs(),
                        (p - i16::from(up)).abs(),
                        (p - i16::from(corner)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        left
                    } else if pb <= pc {
                        up
                    } else {
                        corner
                    }
                }
                other => panic!("PNG filter {other}"),
            };
            row[x] = row[x].wrapping_add(guess);
        }
        rows.push(row);
    }
    let alpha = rows
        .iter()
        .flat_map(|row| row.chunks(4).map(|pixel| pixel[3]))
        .collect();
    (width, height, alpha)
}
