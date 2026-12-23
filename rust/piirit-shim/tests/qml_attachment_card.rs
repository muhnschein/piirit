//! Picked file above the message field (`AttachmentBar.qml`): what it is called, what its second
//! line says, what its tile draws, what a tap opens; shrinking and too large. And on the
//! conversation page: where a tap goes, location sharing beside the pinned message.
//!
//! Stub thumbnailer draws nothing: only what it is asked is proved. Pictures, app icon: real
//! provider, real files.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::{cell::RefCell, rc::Rc};

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import 'file://__COMPONENTS__'
    Item {
        id: probe
        property QtObject pageStack: QtObject {
            property string log: ''
            function push(page, properties) {
                log += ('' + page).split('/').pop() + JSON.stringify(properties) + '|'
                return null
            }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
        }
        property var cards: []
        // All at once: one wait for every answer and picture.
        function show(url, given) {
            var maker = Qt.createComponent(url)
            var card = maker.createObject(probe, JSON.parse(given))
            if (!card) { return 'load-failed: ' + maker.errorString() }
            cards.push(card)
            // Contact, app still being read: not called a file meanwhile.
            return findIn(card, 'pendingAttachmentLabel').text === ''
                   && findIn(card, 'attachmentDetailLabel').text !== '' ? 'type before name' : 'ok'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        // First of the tile's pictures that is there, with its load state or what it was asked.
        function tile(card) {
            var at = findIn(card, 'attachmentPicture')
            if (at) { return 'picture ' + at.status + ' ' + at.autoTransform }
            at = findIn(card, 'attachmentFrame')
            if (at) { return 'frame ' + at.requestedMime }
            at = findIn(card, 'attachmentAvatar')
            if (at) { return 'avatar ' + at.initial + ' ' + at.ownColor }
            at = findIn(card, 'attachmentAppIcon')
            if (at) { return 'app ' + at.status }
            at = findIn(card, 'attachmentDocument')
            return at ? 'document ' + ('' + findIn(at, 'documentIcon').source).split(/[/?]/)[3]
                      : 'none'
        }
        // Image.Loading = 2.
        function settled() {
            for (var i = 0; i < cards.length; i++) {
                var shown = tile(cards[i])
                if (shown === 'none' || shown.indexOf(' 2') > 0) { return 'false' }
            }
            return 'true'
        }
        function told(at) {
            var card = cards[at]
            return findIn(card, 'pendingAttachmentLabel').text + ' | '
                   + findIn(card, 'attachmentDetailLabel').text + ' | ' + tile(card)
        }
        property string heard: ''
        function tap(at) {
            heard = 'nothing'
            var card = cards[at]
            var note = function (path, viewType) {
                heard = path.split('/').pop() + ':' + viewType
            }
            card.openRequested.connect(note)
            var opener = findIn(card, 'openAttachment')
            if (opener.enabled) { opener.clicked() }
            card.openRequested.disconnect(note)
            return heard
        }
        function look(at) {
            var card = cards[at]
            var fill = findIn(card, 'preparingProgress')
            var detail = findIn(card, 'attachmentDetailLabel')
            var opener = findIn(card, 'openAttachment')
            var cancel = findIn(card, 'cancelAttachmentButton')
            return 'fill=' + (fill.visible ? Math.round(fill.width) + '/' + card.width : 'none')
                   + ' tall=' + (fill.height === card.height)
                   + ' lit=' + Qt.colorEqual(detail.color, Theme.highlightColor)
                   + ' lines=' + (detail.lineCount > 1 ? 'more' : 1) + ' cut=' + detail.truncated
                   + ' fits=' + (card.height >= detail.parent.height + 2 * Theme.paddingSmall)
                   + ' over=' + (detail.parent.height > cancel.height)
                   + ' beside=' + (opener.x + opener.width <= cancel.x)
                   + ' cross=' + plain(cancel.icon)
        }
        // Bare cross in second line's grey.
        function plain(icon) {
            return ('' + icon.source).split('/').pop() === 'icon-m-input-remove'
                   && Qt.colorEqual(icon.color, Theme.secondaryColor)
        }
        // × while shrinking stops it, else drops file.
        function cancel(at) {
            var card = cards[at]
            heard = ''
            card.stopped.connect(function () { heard += 'stopped;' })
            card.cancelled.connect(function () { heard += 'cancelled;' })
            findIn(card, 'cancelAttachmentButton').clicked()
            card.preparing = false
            findIn(card, 'cancelAttachmentButton').clicked()
            return heard
        }

        Loader { id: loader }
        function load(url) {
            loader.setSource(url, { accountId: 1, chatId: 1, width: 540, height: 960,
                                    status: PageStatus.Activating })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.status = PageStatus.Active
            return 'ok'
        }
        function attach(path) { loader.item.attach(path); return 'ok' }
        function open() {
            pageStack.log = ''
            findIn(loader.item, 'openAttachment').clicked()
            return pageStack.log + ' ' + findIn(loader.item, 'attachmentSaver').handedOn
        }
        // From field up: card, reply, list. Editing hides card, keeps file.
        function stack() {
            var page = loader.item
            var card = findIn(page, 'attachmentBar')
            var reply = findIn(page, 'replyBar')
            var list = findIn(page, 'messageList')
            page.replyAuthor = 'Ada'
            page.replyBody = 'hi'
            var seen = 'card=' + (card.y + card.height === findIn(page, 'inputRow').y)
                       + ' reply=' + (reply.height > 0 && reply.y + reply.height === card.y)
                       + ' list=' + (list.y + list.height <= reply.y)
            page.beginEdit(1, 'hi')
            seen += ' editing=' + card.shown
            page.cancelEdit()
            return seen + ' after=' + card.shown
        }
        // Apps switched on: page's card knows an app then.
        function apps() {
            var card = findIn(loader.item, 'attachmentBar')
            var before = card.appsEnabled
            Settings.webxdcEnabled = true
            return before + ' ' + card.appsEnabled
        }
        function share(seconds) {
            findIn(loader.item, 'messages').share_location(seconds)
            return 'ok'
        }
        function pin() { findIn(loader.item, 'messages').pin_message(1, true); return 'ok' }
        // Top row: pinned bar's and sharing's place, words, what is left of the list's room.
        function row() {
            var row = findIn(loader.item, 'topRow')
            var pinned = findIn(row, 'pinnedBar')
            var sharing = findIn(row, 'sharingBar')
            var list = findIn(loader.item, 'messageList')
            return 'pinned=' + (pinned.shown ? '0..' + pinned.width : 'none')
                   + ' sharing=' + (sharing.shown ? sharing.x + '..' + (sharing.x + sharing.width)
                                                  : 'none')
                   + ' words=' + findIn(sharing, 'sharingLabel').text
                   + findIn(sharing, 'sharingLeft').text
                   + ' rows=' + row.height / Theme.itemSizeExtraSmall
                   + ' under=' + (list.y === row.y + row.height)
        }
        // Page so narrow that words have to fade: time after them still whole, inside margin.
        function narrow() {
            loader.item.width = 180
            var words = findIn(loader.item, 'sharingLabel')
            var time = findIn(loader.item, 'sharingLeft')
            var seen = 'words=' + words.truncated + ' time=' + time.truncated + ' '
                       + (time.x === words.x + words.width) + ' '
                       + (time.x + time.width <= 180 - Theme.horizontalPageMargin)
            loader.item.width = 540
            return seen
        }
        function tapSharing() {
            pageStack.log = ''
            findIn(loader.item, 'sharingBar').clicked()
            return pageStack.log
        }
    }
";

/// Zip of stored entries: what an app is.
fn a_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let number = |value: usize| u32::try_from(value).expect("small").to_le_bytes();
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for (name, data) in entries {
        let at = number(out.len());
        let name_length = u16::try_from(name.len()).expect("short").to_le_bytes();
        out.extend(b"PK\x03\x04");
        out.extend([0; 14]);
        out.extend([number(data.len()), number(data.len())].concat());
        out.extend(name_length);
        out.extend([0; 2]);
        out.extend([name.as_bytes(), data].concat());
        directory.extend(b"PK\x01\x02");
        directory.extend([0; 16]);
        directory.extend([number(data.len()), number(data.len())].concat());
        directory.extend(name_length);
        directory.extend([0; 12]);
        directory.extend(at);
        directory.extend(name.as_bytes());
    }
    let directory_at = number(out.len());
    let count = u16::try_from(entries.len()).expect("few").to_le_bytes();
    out.extend(&directory);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([count, count].concat());
    out.extend(number(directory.len()));
    out.extend(directory_at);
    out.extend([0; 2]);
    std::fs::write(path, out).expect("write the app");
}

/// Runs `script` over a started core; answers steps recorded.
fn run(
    name: &str,
    qml: &Path,
    script: impl FnOnce(&mut common::Plan, *mut QmlEngine, common::Steps, &Path),
) -> Vec<(String, String)> {
    let temp = common::temp_tree(name);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: own process per test (nextest), else lock-stepped by cargo's one test binary; set
    // pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_JOURNAL", common::fresh_journal(&temp));
        std::env::set_var("PIIRIT_FAKE_LOCATIONS", "1");
        std::env::set_var("PIIRIT_FAKE_LONG_CHAT", "3");
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    piirit_shim::install_pictures(&engine);
    engine.set_object_property("core".into(), core_box.pinned());
    let probe = PROBE_QML.replace(
        "__COMPONENTS__",
        &qml.join("components").display().to_string(),
    );
    engine.load_data(QByteArray::from(probe.as_str()));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let steps: common::Steps = Rc::new(RefCell::new(Vec::new()));
    let mut plan = common::Plan::default();
    script(&mut plan, engine_ptr, steps.clone(), &temp);
    plan.run();
    engine.exec();
    let recorded = steps.borrow().clone();
    recorded
}

fn call(engine: *mut QmlEngine, name: &str, args: &[QVariant]) -> QString {
    // SAFETY: engine outlives plan; Qt thread.
    let result = unsafe { (*engine).invoke_method(name.into(), args) };
    QString::from_qvariant(result).unwrap_or_default()
}

fn text(value: &str) -> QVariant {
    QVariant::from(QString::from(value))
}

/// File, card's further properties, what it says and draws, what a tap reports.
type Case = (&'static str, &'static str, &'static str, &'static str);

const CASES: [Case; 18] = [
    (
        "IMG_2041.png",
        r#""bytes": 2400000"#,
        "IMG_2041.png | Picture · 2.4 MB | picture 1 true",
        "IMG_2041.png:Image",
    ),
    (
        "broken.jpg",
        r#""bytes": 2400000"#,
        "broken.jpg | Picture · 2.4 MB | picture 3 true",
        "broken.jpg:Image",
    ),
    (
        "dance.gif",
        r#""bytes": 900"#,
        "dance.gif | Picture · 900 B | picture 3 true",
        "dance.gif:Gif",
    ),
    (
        "lake at dusk.mov",
        r#""bytes": 9000000, "originalBytes": 24000000"#,
        "lake at dusk.mov | 24.0 MB → 9.0 MB | frame video/quicktime",
        "lake at dusk.mov:Video",
    ),
    (
        "walk.mp4",
        r#""bytes": 9000000"#,
        "walk.mp4 | Video · 9.0 MB | frame video/mp4",
        "walk.mp4:Video",
    ),
    (
        "Rental agreement.pdf",
        r#""bytes": 310000"#,
        "Rental agreement.pdf | PDF · 310.0 kB | document icon-m-file-pdf",
        "Rental agreement.pdf:",
    ),
    (
        "Morning song.mp3",
        r#""bytes": 3100000"#,
        "Morning song.mp3 | Audio · 3.1 MB | document icon-m-file-audio",
        "Morning song.mp3:",
    ),
    // Contact's name and address, not the capture's file name.
    (
        "contact-1.vcf",
        r#""bytes": 300"#,
        "Alice Peer | alice@example.org | avatar Alice Peer #00875a",
        "nothing",
    ),
    // No contact in it: core sends it as a file.
    (
        "empty.vcf",
        r#""bytes": 300"#,
        "empty.vcf | File · 300 B | document icon-m-file-vcard",
        "nothing",
    ),
    (
        "checklist-3.xdc",
        r#""bytes": 86000, "appsEnabled": true"#,
        "Checklist | App · 86.0 kB | app 1",
        "nothing",
    ),
    // No name in its manifest; no icon either: drawn mark.
    (
        "bare.xdc",
        r#""bytes": 86000, "appsEnabled": true"#,
        "bare.xdc | App · 86.0 kB | app 3",
        "nothing",
    ),
    // Apps off: a file, as in the chat.
    (
        "checklist-3.xdc",
        r#""bytes": 86000"#,
        "checklist-3.xdc | File · 86.0 kB | document icon-m-file-other",
        "checklist-3.xdc:",
    ),
    (
        "backup-photos.zip",
        r#""bytes": 18000000"#,
        "backup-photos.zip | File · 18.0 MB | document icon-m-file-archive-folder",
        "backup-photos.zip:",
    ),
    // Gone, or not weighed: no size, no dangling dot.
    (
        "notes",
        r#""bytes": 0"#,
        "notes | File | document icon-m-file-other",
        "notes:",
    ),
    // Every mark a path has to survive.
    (
        "100% #1 é?.png",
        r#""bytes": 2400000"#,
        "100% #1 é?.png | Picture · 2.4 MB | picture 1 true",
        "100% #1 é?.png:Image",
    ),
    // Qt on phone can't draw it: another app's.
    (
        "IMG_0012.HEIC",
        r#""bytes": 2400000"#,
        "IMG_0012.HEIC | Picture · 2.4 MB | picture 3 true",
        "IMG_0012.HEIC:",
    ),
    // States: 16, 17.
    (
        "shrinking.mov",
        r#""bytes": 9000000, "originalBytes": 24000000, "preparing": true, "progress": 0.42"#,
        "Making video smaller | 24.0 MB → ~9.0 MB | frame video/quicktime",
        "shrinking.mov:Video",
    ),
    (
        "huge.zip",
        r#""bytes": 31000000, "tooLarge": true, "limitBytes": 24000000"#,
        "huge.zip | 31.0 MB. Over 24.0 MB, sending may fail. | document icon-m-file-archive-folder",
        "huge.zip:",
    ),
];

/// Files the cases name, in `dir`.
fn write_files(dir: &Path) {
    let picture = std::fs::read(common::a_real_picture()).expect("read the art");
    for name in ["IMG_2041.png", "100% #1 é?.png"] {
        std::fs::write(dir.join(name), &picture).expect("write the picture");
    }
    std::fs::write(
        dir.join("contact-1.vcf"),
        "BEGIN:VCARD\r\nEMAIL:alice@example.org\r\nFN:Alice Peer\r\nEND:VCARD\r\n",
    )
    .expect("write the card");
    std::fs::write(dir.join("empty.vcf"), "BEGIN:VCARD\r\nEND:VCARD\r\n").expect("write a card");
    a_zip(
        &dir.join("checklist-3.xdc"),
        &[
            ("index.html", b"<html/>"),
            ("manifest.toml", b"name = \"Checklist\"\n"),
            ("icon.png", &picture),
        ],
    );
    a_zip(&dir.join("bare.xdc"), &[("index.html", b"<html/>")]);
}

#[test]
fn a_picked_file_says_what_it_is_and_opens() {
    let shipped = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml");
    let steps =
        run("qml-card", &shipped, |plan, engine, steps, temp| {
            let dir: PathBuf = temp.to_path_buf();
            write_files(&dir);
            let s = steps.clone();
            plan.after(1, move || {
            for (index, (file, given, _, _)) in CASES.iter().enumerate() {
                // Card narrower in the last: warning has to wrap.
                let width = if index == 17 { 215 } else { 540 };
                // Picker's URL, escaped, and a plain path both: as pickers hand them.
                let path = if index % 2 == 0 {
                    let escaped = [("%", "%25"), (" ", "%20"), ("#", "%23"), ("?", "%3F")]
                        .iter()
                        .fold((*file).to_string(), |name, (raw, code)| name.replace(raw, code));
                    format!("file://{}/{escaped}", dir.display())
                } else {
                    format!("{}/{file}", dir.display())
                };
                let given = format!(
                    r#"{{"width": {width}, "filePath": "{path}", "fileName": "{file}", {given}}}"#
                );
                let url = common::component_url("AttachmentBar.qml");
                let loaded = call(engine, "show", &[text(&url), text(&given)]);
                common::record(&s, &format!("load {index}"), loaded);
            }
        });
            let s = steps;
            plan.until(1, 30, move |last| {
                if call(engine, "settled", &[]) != QString::from("true") && !last {
                    return false;
                }
                for index in 0..CASES.len() {
                    let at = [QVariant::from(i32::try_from(index).expect("few"))];
                    common::record(&s, &format!("told {index}"), call(engine, "told", &at));
                    common::record(&s, &format!("tap {index}"), call(engine, "tap", &at));
                    common::record(&s, &format!("look {index}"), call(engine, "look", &at));
                }
                for index in [16, 17] {
                    let at = [QVariant::from(index)];
                    common::record(&s, &format!("cancel {index}"), call(engine, "cancel", &at));
                }
                // SAFETY: as `call`.
                unsafe { (*engine).quit() };
                true
            });
        });

    let value = |label: &str| common::value_of(&steps, label);
    for (index, (file, _, told, tapped)) in CASES.iter().enumerate() {
        assert_eq!(value(&format!("load {index}")), "ok", "{file}");
        assert_eq!(
            value(&format!("told {index}")),
            *told,
            "{file}: words, tile"
        );
        assert_eq!(value(&format!("tap {index}")), *tapped, "{file}: tap");
    }
    // Plain card: no fill, second line quiet, one line.
    assert_eq!(
        value("look 0"),
        "fill=none tall=true lit=false lines=1 cut=false fits=true over=false beside=true cross=true"
    );
    // Fill as far as shrinking is, behind whole card.
    assert_eq!(
        value("look 16"),
        "fill=227/540 tall=true lit=false lines=1 cut=false fits=true over=false beside=true cross=true"
    );
    // Warning lit, wrapped not cut, higher than ×: card as tall as it needs.
    assert_eq!(
        value("look 17"),
        "fill=none tall=true lit=true lines=more cut=false fits=true over=true beside=true cross=true"
    );
    assert_eq!(
        value("cancel 16"),
        "stopped;cancelled;",
        "first press of a shrinking video's button drops the file"
    );
    assert_eq!(value("cancel 17"), "cancelled;cancelled;");
}

#[test]
fn a_tap_opens_the_file_and_sharing_sits_beside_the_pinned_message() {
    let tree = common::qml_tree_without_enter_key();
    let page = common::page_url_in(&tree, "ConversationPage.qml");
    let steps = run("qml-card-page", &tree, move |plan, engine, steps, _| {
        let s = steps.clone();
        plan.after(1, move || {
            common::record(&s, "load", call(engine, "load", &[text(&page)]));
        });
        let s = steps.clone();
        plan.after(1, move || {
            common::record(&s, "row-bare", call(engine, "row", &[]));
            common::record(&s, "apps", call(engine, "apps", &[]));
            for (label, file) in [("photo", "my photo.jpg"), ("song", "my song.mp3")] {
                let path = format!("/tmp/piirit-fake/{file}");
                call(engine, "attach", &[text(&path)]);
                common::record(&s, &format!("open-{label}"), call(engine, "open", &[]));
            }
            common::record(&s, "stack", call(engine, "stack", &[]));
            call(engine, "share", &[QVariant::from(3600)]);
        });
        let s = steps.clone();
        plan.after(1, move || {
            common::record(&s, "row-alone", call(engine, "row", &[]));
            common::record(&s, "row-narrow", call(engine, "narrow", &[]));
            call(engine, "pin", &[]);
        });
        let s = steps.clone();
        plan.after(1, move || {
            common::record(&s, "row-both", call(engine, "row", &[]));
            common::record(&s, "tap-sharing", call(engine, "tapSharing", &[]));
            call(engine, "share", &[QVariant::from(0)]);
        });
        let s = steps;
        plan.after(1, move || {
            common::record(&s, "row-pinned", call(engine, "row", &[]));
            // SAFETY: as `call`.
            unsafe { (*engine).quit() };
        });
    });

    let value = |label: &str| common::value_of(&steps, label);
    assert_eq!(value("load"), "ok");
    // Not in the chat yet: viewer shows it alone (message 0), nothing copied.
    let photo = value("open-photo");
    assert!(
        photo.starts_with("GalleryPage.qml{")
            && photo.contains(r#""messageId":0"#)
            && photo.contains(r#""chatId":0"#)
            && photo.contains(r#""fileUrl":"file:///tmp/piirit-fake/my%20photo.jpg""#)
            && photo.contains(r#""viewType":"Image""#)
            && photo.ends_with("}| "),
        "{photo}"
    );
    assert_eq!(
        value("open-song"),
        " file:///tmp/piirit-fake/my%20song.mp3",
        "a picked file was not handed to its app as it is"
    );

    assert_eq!(value("apps"), "false true");
    assert_eq!(
        value("stack"),
        "card=true reply=true list=true editing=false after=true"
    );
    assert_eq!(
        value("row-bare"),
        "pinned=none sharing=none words=Sharing location rows=0 under=true"
    );
    assert_eq!(
        value("row-alone"),
        "pinned=none sharing=0..540 words=Sharing location · 1 h left rows=1 under=true"
    );
    assert_eq!(value("row-narrow"), "words=true time=false true true");
    // One row for both, ending where the page does, not overlapping.
    let both = value("row-both");
    let edge = both
        .split("pinned=0..")
        .nth(1)
        .and_then(|rest| rest.split(' ').next())
        .unwrap_or_default();
    assert!(
        edge.parse::<f64>()
            .is_ok_and(|edge| edge > 270.0 && edge < 540.0),
        "sharing takes more than half of the pinned message's row, or nothing: {both}"
    );
    assert_eq!(
        both,
        format!("pinned=0..{edge} sharing={edge}..540 words=1 h rows=1 under=true")
    );
    assert_eq!(
        value("tap-sharing"),
        r#"LocationShareDialog.qml{"sharing":true}|"#,
        "tap on the sharing does not lead to where it is stopped"
    );
    assert_eq!(
        value("row-pinned"),
        "pinned=0..540 sharing=none words= rows=1 under=true"
    );
}
