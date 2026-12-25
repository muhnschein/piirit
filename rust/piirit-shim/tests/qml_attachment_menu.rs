//! Opening a received file, and keeping it.
//!
//! Tap opens what message carries. Long press offers Open and Save; Save keeps a sent file the
//! reader's. Pinned: both offered on message with file, neither without; each names its file.
//!
//! Webxdc app: no Open where apps are on (run, not handed over); off, .xdc offered like a note.
//! Save always offered. Tap: `qml_row_tap.rs`.
//!
//! Picture and video: no menu offers; their page's pull-down already has Open and Save. Picture
//! Qt can't decode is a file: both offered (issue #557). Voice: Save, no Open; plays in its row.

// Qt harness: see qml_reactions.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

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
            list.setSource(url, { model: rows })
            if (list.status !== Loader.Ready) { return 'load-failed' }
            list.item.openRequested.connect(
                function(fileUrl, fileName, viewType, previewWidth) {
                    raised += 'open:' + fileName + ':' + viewType + ';'
                })
            list.item.saveRequested.connect(function(fileUrl, fileName) {
                raised += 'save:' + fileUrl + ':' + fileName + ';'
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
            return item ? '' + item.visible : 'missing:' + name
        }
        function labelOf(index, name) {
            var rows = rowsInOrder()
            if (index >= rows.length) { return 'missing:row' }
            var item = findIn(rows[index].menu, name)
            return item ? item.text : 'missing:' + name
        }
        function pick(index, name) {
            var rows = rowsInOrder()
            if (index >= rows.length) { return 'missing:row' }
            var item = findIn(rows[index].menu, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        function raisedSignal() { return raised }
        function setApps(on) { list.item.appsEnabled = on; return 'ok' }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_message_carrying_a_file_offers_to_open_it_and_to_keep_it() {
    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }

    // Drawable picture; the rest needs no file.
    let files = common::temp_tree("attachment-menu");
    std::fs::write(
        files.join("photo.jpg"),
        common::bmp(4, 3, |_, _| (200, 40, 40)),
    )
    .expect("write the picture");
    let files = files.display().to_string();

    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(
        PROBE_QML.replace("/tmp/piirit-menu", &files).as_str(),
    ));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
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
            (*steps_ptr).push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    plan.after(1, move || unsafe {
        record!(
            "load",
            call!(
                "load",
                QString::from(common::component_url("ConversationList.qml"))
            )
        );
    });

    plan.after(1, move || unsafe {
        record!("file-open", call!("offered", 0, QString::from("openItem")));
        record!("file-save", call!("offered", 0, QString::from("saveItem")));
        record!("open-label", call!("labelOf", 0, QString::from("openItem")));
        record!("save-label", call!("labelOf", 0, QString::from("saveItem")));
        record!("words-open", call!("offered", 1, QString::from("openItem")));
        record!("words-save", call!("offered", 1, QString::from("saveItem")));
        record!("picked-open", call!("pick", 0, QString::from("openItem")));
        record!("picked-save", call!("pick", 0, QString::from("saveItem")));
        // .xdc, apps off: a file, both offers.
        record!(
            "xdc-open-off",
            call!("offered", 2, QString::from("openItem"))
        );
        record!(
            "xdc-save-off",
            call!("offered", 2, QString::from("saveItem"))
        );
        record!("apps-on", call!("setApps", true));
    });

    plan.after(1, move || unsafe {
        // Apps on: still keepable, no Open; tap on row runs it.
        record!(
            "xdc-open-on",
            call!("offered", 2, QString::from("openItem"))
        );
        record!(
            "xdc-save-on",
            call!("offered", 2, QString::from("saveItem"))
        );
        // Picture and video: neither offer; their page has both.
        record!(
            "picture-open",
            call!("offered", 3, QString::from("openItem"))
        );
        record!(
            "picture-save",
            call!("offered", 3, QString::from("saveItem"))
        );
        record!("video-open", call!("offered", 4, QString::from("openItem")));
        record!("video-save", call!("offered", 4, QString::from("saveItem")));
        record!("voice-open", call!("offered", 5, QString::from("openItem")));
        record!("voice-save", call!("offered", 5, QString::from("saveItem")));
        record!("sound-open", call!("offered", 6, QString::from("openItem")));
        record!(
            "broken-save",
            call!("offered", 7, QString::from("saveItem"))
        );
        record!("broken-pick", call!("pick", 7, QString::from("openItem")));
        record!("raised", call!("raisedSignal"));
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

    assert_eq!(value("load"), "ok", "the list did not load. {context}");
    assert_eq!(
        value("file-open"),
        "true",
        "a message carrying a note does not offer to open it. {context}"
    );
    assert_eq!(
        value("file-save"),
        "true",
        "a message carrying a note does not offer to keep a copy, which \
         is the one thing a tap on it cannot do. {context}"
    );
    assert_eq!(
        (value("open-label"), value("save-label")),
        ("Open".to_string(), "Save".to_string()),
        "the two offers do not say what they do. {context}"
    );
    assert_eq!(
        value("words-open"),
        "false",
        "a message of three words offered to open a file it has not got. \
         {context}"
    );
    assert_eq!(
        value("words-save"),
        "false",
        "a message of three words offered to save a file it has not got. \
         {context}"
    );

    assert_eq!(
        (value("xdc-open-off"), value("xdc-save-off")),
        ("true".to_string(), "true".to_string()),
        "with apps off a .xdc is not offered as the file it is, so there \
         is nothing the reader can do with one at all. {context}"
    );
    assert_eq!(value("apps-on"), "ok", "apps were not turned on. {context}");
    assert_eq!(
        value("xdc-open-on"),
        "false",
        "with apps on a webxdc still offers Open, which would hand the \
         .xdc to whatever the system thinks opens one -- nothing. \
         {context}"
    );
    assert_eq!(
        value("xdc-save-on"),
        "true",
        "an app somebody sent cannot be kept, which every other file can. \
         {context}"
    );

    assert_eq!(
        (value("picture-open"), value("picture-save")),
        ("false".to_string(), "false".to_string()),
        "a picture's menu offers Open or Save, which the page a tap opens \
         already carries on its pull-down. {context}"
    );
    assert_eq!(
        (value("video-open"), value("video-save")),
        ("false".to_string(), "false".to_string()),
        "a video's menu offers Open or Save, which the page a tap opens \
         already carries on its pull-down. {context}"
    );

    // #297: Open handed voice message to other app, which failed.
    assert_eq!(
        (value("voice-open"), value("voice-save")),
        ("false".to_string(), "true".to_string()),
        "a voice message's menu offers Open, though it plays in its row, or no \
         longer offers Save. {context}"
    );
    assert_eq!(
        value("sound-open"),
        "true",
        "a sound file someone sent is no longer offered to other apps. {context}"
    );

    assert_eq!(
        (value("broken-save"), value("broken-pick")),
        ("true".to_string(), "ok".to_string()),
        "a picture that cannot be drawn has no page of its own: only the menu can keep it. {context}"
    );

    assert_eq!(
        value("raised"),
        format!("open:TODO.md:File;save:file://{files}/TODO.md:TODO.md;open:broken.jpg:File;"),
        "the menu did not say which file it meant, what the sender called \
         it, or what kind it is: a page opens a file by its kind, and a \
         copy is named as the sender named it. {context}"
    );
}
