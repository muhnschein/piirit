//! Keeping a received file, and handing it to another app, from its message's menu.
//!
//! Save on every message with a file, none without; named as the sender named it. Open only
//! where a tap on the message does something else (`qml_row_tap.rs`): sound plays in its row,
//! contact card is only shown.

#![allow(clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        width: 540
        height: 3000

        property string raised: ''

        ListModel { id: rows }
        Loader { id: list; width: 540; height: 3000 }
        function load(url) {
            // A note, and a message with nothing attached to it.
            rows.append({
                message_id: 7, text: '', styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000000, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '/tmp/piirit-menu/TODO.md',
                file_name: 'TODO.md',
                file_mime: 'application/octet-stream', file_bytes: 34,
                view_type: 'File', image_width: 0, image_height: 0,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '',
                webxdc_summary: '', webxdc_icon: '', reactions: '',
                my_reaction: '', loaded: true
            })
            rows.append({
                message_id: 8, text: 'just words', styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000100,
                day_number: 19675, sender_name: 'Ada',
                sender_color: '#00875a', is_forwarded: false,
                quote_text: '', quote_author: '', file_path: '',
                file_name: '', file_mime: '', file_bytes: 0,
                view_type: 'Text', image_width: 0, image_height: 0,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '',
                webxdc_summary: '', webxdc_icon: '', reactions: '',
                my_reaction: '', loaded: true
            })
            // A webxdc app: a file, and something to run, depending on
            // whether the reader asked for apps at all.
            rows.append({
                message_id: 9, text: '', styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000200, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '/tmp/piirit-menu/checkers.xdc',
                file_name: 'checkers.xdc',
                file_mime: 'application/octet-stream', file_bytes: 2400,
                view_type: 'Webxdc', image_width: 0, image_height: 0,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: 'Checkers',
                webxdc_document: '', webxdc_summary: '', webxdc_icon: '',
                reactions: '', my_reaction: '', loaded: true
            })
            // A picture and a video: each opens on a page of its own.
            rows.append({
                message_id: 10, text: '', styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000300, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '/tmp/piirit-menu/photo.jpg',
                file_name: 'photo.jpg',
                file_mime: 'image/jpeg', file_bytes: 51200,
                view_type: 'Image', image_width: 640, image_height: 480,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '',
                webxdc_summary: '', webxdc_icon: '', reactions: '',
                my_reaction: '', loaded: true
            })
            rows.append({
                message_id: 11, text: '', styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000400, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '/tmp/piirit-menu/clip.mp4',
                file_name: 'clip.mp4',
                file_mime: 'video/mp4', file_bytes: 204800,
                view_type: 'Video', image_width: 0, image_height: 0,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '',
                webxdc_summary: '', webxdc_icon: '', reactions: '',
                my_reaction: '', loaded: true
            })
            // A voice message (plays in its row) and a sound file.
            rows.append({
                message_id: 12, text: '', styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000500, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '/tmp/piirit-menu/voice.mp3',
                file_name: '',
                file_mime: 'audio/mpeg', file_bytes: 8192,
                view_type: 'Voice', image_width: 0, image_height: 0,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '',
                webxdc_summary: '', webxdc_icon: '', reactions: '',
                my_reaction: '', loaded: true
            })
            rows.append({
                message_id: 13, text: '', styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000600, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '/tmp/piirit-menu/song.mp3',
                file_name: 'song.mp3',
                file_mime: 'audio/mpeg', file_bytes: 81920,
                view_type: 'Audio', image_width: 0, image_height: 0,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '',
                webxdc_summary: '', webxdc_icon: '', reactions: '',
                my_reaction: '', loaded: true
            })
            // Picture Qt can't decode: named like a file, opened like one.
            rows.append({
                message_id: 14, text: '', styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000700, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '/tmp/piirit-menu/broken.jpg',
                file_name: 'broken.jpg',
                file_mime: 'image/jpeg', file_bytes: 512,
                view_type: 'Image', image_width: 640, image_height: 480,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '',
                webxdc_summary: '', webxdc_icon: '', reactions: '',
                my_reaction: '', loaded: true
            })
            var contact = JSON.parse(JSON.stringify(rows.get(7)))
            contact.message_id = 15
            contact.file_path = '/tmp/piirit-menu/ada.vcf'
            contact.file_name = 'ada.vcf'
            contact.file_mime = 'text/vcard'
            contact.view_type = 'Vcard'
            contact.vcard_name = 'Ada'
            rows.append(contact)
            // Stickers: one that draws, one that can't (moving WebP).
            ;['photo.jpg', 'moving.webp'].forEach(function(name, at) {
                var sticker = JSON.parse(JSON.stringify(rows.get(3)))
                sticker.message_id = 16 + at
                sticker.file_path = '/tmp/piirit-menu/' + name
                sticker.view_type = 'Sticker'
                rows.append(sticker)
            })
            list.setSource(url, { model: rows })
            if (list.status !== Loader.Ready) { return 'load-failed' }
            list.item.openRequested.connect(function(fileUrl, fileName, viewType) {
                raised += 'open:' + fileUrl + ':' + fileName + ':' + viewType + ';'
            })
            list.item.saveRequested.connect(function(fileUrl, fileName) {
                raised += 'save:' + fileUrl + ':' + fileName + ';'
            })
            list.item.stickerRequested.connect(function(fileUrl) {
                raised += 'sticker:' + fileUrl + ';'
            })
            return 'ok'
        }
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
        function findAll(node, name, out) {
            if (!node) { return out }
            if (node.objectName === name) { out.push(node) }
            var kids = node.children
            for (var i = 0; kids && i < kids.length; i++) {
                findAll(kids[i], name, out)
            }
            return out
        }
        /// The rows, oldest first, without counting one twice: a
        /// ListItem is reachable through its children and through its
        /// contentItem both.
        function rowsInOrder() {
            var found = findAll(list.item, 'messageRow', [])
            var seen = []
            for (var i = 0; i < found.length; i++) {
                if (seen.indexOf(found[i]) === -1) { seen.push(found[i]) }
            }
            seen.sort(function(a, b) { return a.y - b.y })
            return seen
        }
        /// Whether one of the menu's items is on offer on a row.
        function offered(index, name) {
            var rows = rowsInOrder()
            if (index >= rows.length) { return 'missing:row' }
            var menu = rows[index].menu
            if (!menu) { return 'no-menu' }
            var item = findIn(menu, name)
            return '' + (item !== null)
        }
        function pick(index, name) {
            var rows = rowsInOrder()
            if (index >= rows.length) { return 'missing:row' }
            var item = findIn(rows[index].menu, name)
            if (!item) { return 'missing:' + name }
            rows[index].menu.tap(item)
            return 'ok'
        }
        function raisedSignal() { return raised }
        function setApps(on) { list.item.appsEnabled = on; return 'ok' }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_message_carrying_a_file_offers_to_keep_it_and_a_sound_to_open_it() {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");

    // Drawable picture; the rest needs no file.
    let files = common::temp_tree("attachment-menu");
    std::fs::write(
        files.join("photo.jpg"),
        common::bmp(4, 3, |_, _| (200, 40, 40)),
    )
    .expect("write the picture");
    let files = files.display().to_string();

    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(
        PROBE_QML.replace("/tmp/piirit-menu", &files).as_str(),
    ));

    let engine_handle = engine.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            steps_handle.push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    plan.after(1, move || {
        record!(
            "load",
            call!(
                "load",
                QString::from(common::component_url("ConversationList.qml"))
            )
        );
    });

    plan.after(1, move || {
        record!("file-save", call!("offered", 0, QString::from("saveItem")));
        record!("words-save", call!("offered", 1, QString::from("saveItem")));
        record!("picked-save", call!("pick", 0, QString::from("saveItem")));
        record!(
            "xdc-save-off",
            call!("offered", 2, QString::from("saveItem"))
        );
        record!("apps-on", call!("setApps", true));
    });

    plan.after(1, move || {
        record!(
            "xdc-save-on",
            call!("offered", 2, QString::from("saveItem"))
        );
        record!(
            "picture-save",
            call!("offered", 3, QString::from("saveItem"))
        );
        record!("video-save", call!("offered", 4, QString::from("saveItem")));
        record!("voice-save", call!("offered", 5, QString::from("saveItem")));
        record!(
            "broken-save",
            call!("offered", 7, QString::from("saveItem"))
        );
        record!("sound-open", call!("offered", 6, QString::from("openItem")));
        record!("picked-open", call!("pick", 6, QString::from("openItem")));
        for (label, row) in [
            ("file-open", 0),
            ("video-open", 4),
            ("voice-open", 5),
            ("contact-open", 8),
        ] {
            record!(label, call!("offered", row, QString::from("openItem")));
        }
        for (label, row) in [
            ("picture-sticker", 3),
            ("drawn-sticker", 9),
            ("moving-sticker", 10),
        ] {
            record!(label, call!("offered", row, QString::from("stickerItem")));
        }
        record!(
            "picked-sticker",
            call!("pick", 9, QString::from("stickerItem"))
        );
        record!("raised", call!("raisedSignal"));
        engine_handle.quit();
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(value("load"), "ok", "the list did not load. {context}");
    for (label, expected, why) in [
        (
            "file-save",
            "true",
            "a file cannot be kept, which a tap on it does not do",
        ),
        (
            "words-save",
            "false",
            "three words offer a file they have not got",
        ),
        (
            "xdc-save-off",
            "true",
            "apps off: a .xdc is a file as any other",
        ),
        ("apps-on", "ok", "apps were not turned on"),
        ("xdc-save-on", "true", "an app somebody sent cannot be kept"),
        (
            "picture-save",
            "true",
            "a picture cannot be kept from its menu",
        ),
        ("video-save", "true", "a video cannot be kept from its menu"),
        ("voice-save", "true", "a voice message cannot be kept"),
        (
            "sound-open",
            "true",
            "a sound file cannot be handed to another app",
        ),
        (
            "contact-open",
            "true",
            "a contact cannot be handed to another app",
        ),
        ("file-open", "false", "a tap on a file opens it"),
        ("video-open", "false", "a tap on a video opens it"),
        (
            "voice-open",
            "false",
            "a voice message plays here; other apps failed (#297)",
        ),
        (
            "broken-save",
            "true",
            "a picture that cannot be drawn cannot be kept",
        ),
        ("picture-sticker", "false", "a photo offered as sticker"),
        ("drawn-sticker", "true", "a sticker cannot be collected"),
        (
            "moving-sticker",
            "false",
            "a sticker that cannot be drawn is offered",
        ),
    ] {
        assert_eq!(value(label), expected, "{label}: {why}. {context}");
    }
    assert_eq!(
        value("raised"),
        format!(
            "save:file://{files}/TODO.md:TODO.md;open:file://{files}/song.mp3:song.mp3:Audio;\
             sticker:file://{files}/photo.jpg;"
        ),
        "wrong file, or not as the sender named it. {context}"
    );
}
