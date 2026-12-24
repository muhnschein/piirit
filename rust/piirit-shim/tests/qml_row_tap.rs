//! Message is one surface: tap opens whatever it must, long press anywhere (picture
//! included) opens its menu.
//!
//! Nothing in row takes press but few small controls needing one; those pass long
//! press to row. A picture taking press itself would block row menu on long press.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        width: 540
        height: 400

        property string raised: ''
        ListModel { id: rows }
        Loader { id: list; width: 540; height: 400 }

        function row(viewType, path, downloadState) {
            return {
                message_id: 7, text: '', styled_text: '', is_outgoing: false,
                is_info: false, state: 16,
                timestamp: 1700000000, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                quote_text: '', quote_author: '', file_path: path,
                file_name: 'holiday.png', view_type: viewType,
                image_width: 0, image_height: 0, reactions: '',
                download_state: downloadState, loaded: true,
                has_location: false, starts_location: false, sender_id: 0
            }
        }
        function loadList(url, picture) {
            rows.append(row('Image', picture, 'Done'))
            list.setSource(url, { model: rows })
            if (list.status !== Loader.Ready) { return 'load-failed' }
            list.item.openRequested.connect(
                function(fileUrl, fileName, viewType, previewWidth, messageId) {
                    // Id: gallery opens at this message.
                    raised = 'open:' + viewType + ':' + fileName + ':' + (previewWidth > 0)
                             + ':' + messageId
                })
            list.item.downloadRequested.connect(function(id) {
                raised = 'download:' + id
            })
            list.item.appRequested.connect(function(id) {
                raised = 'app:' + id
            })
            list.item.locationRequested.connect(function(id, sender) {
                raised = 'location:' + id + ':' + sender
            })
            return 'ok'
        }
        function setApps(on) { list.item.appsEnabled = on; return 'ok' }
        function setLocations(on) { list.item.locationsEnabled = on; return 'ok' }
        // Text with a point, or core's notice that sender shares live.
        function showLocated(notice) {
            var located = row('Text', '', 'Done')
            located.text = notice ? 'Location streaming enabled by Ada.' : 'https://osm.org'
            located.is_info = notice
            located.has_location = !notice
            located.starts_location = notice
            located.sender_id = 10
            rows.set(0, located)
            raised = ''
            return 'ok'
        }
        function show(viewType, path, downloadState) {
            rows.set(0, row(viewType, path, downloadState))
            raised = ''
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
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            return null
        }
        // Two lines: labelled link, then words.
        function showLink(notice) {
            var linked = row('Text', '', 'Done')
            linked.text = 'here\nwords'
            linked.styled_text = '<a href=\'piirit-ask:https://a.example\'>here</a><br>words'
            linked.is_info = notice
            rows.set(0, linked)
            list.item.markdownMode = 0
            raised = ''
            return 'ok'
        }
        // Silica's `pageStack`: dialog that asks about a labelled link.
        property QtObject pageStack: QtObject {
            function push(page, properties) { raised = 'ask:' + properties.url }
        }
        // Finger on first letter of body line `line`.
        function tapLine(line) {
            var row = findIn(list.item, 'messageRow')
            var label = findIn(row, 'messageLabel')
            var at = row.mapFromItem(label, 2, label.height / 2 * line + 5)
            row.mouseX = at.x
            row.mouseY = at.y
            row.clicked()
            var was = raised
            raised = ''
            return was
        }
        // Footer of a message core lists `days` after the day it was sent: saved copy.
        function footer(days) {
            var saved = row('Text', '', 'Done')
            var sent = new Date(saved.timestamp * 1000)
            saved.day_number = Date.UTC(sent.getFullYear(), sent.getMonth(), sent.getDate())
                               / 86400000 + days
            rows.set(0, saved)
            var text = findIn(findIn(list.item, 'messageRow'), 'footerLabel').text
            var date = Qt.formatDate(sent, Qt.DefaultLocaleShortDate)
            return text.replace(date, 'DATE').replace(Qt.formatTime(sent, 'hh:mm'), 'TIME')
        }
        // Menu entries that would copy the message elsewhere.
        function copies() {
            var row = findIn(list.item, 'messageRow')
            return findIn(row.menu, 'forwardItem').visible + ','
                   + findIn(row.menu, 'saveMessageItem').visible
        }
        // The row's own tap, as Silica raises it for a press anywhere on
        // the row.
        function tapRow() {
            var row = findIn(list.item, 'messageRow')
            if (!row) { return 'missing:messageRow' }
            row.clicked()
            return raised
        }
        // A long press on a control that takes presses for itself.
        function holdControl(name) {
            var row = findIn(list.item, 'messageRow')
            if (!row) { return 'missing:messageRow' }
            var control = findIn(row, name)
            if (!control) { return 'missing:' + name }
            control.pressAndHold()
            return '' + row.menuOpen
        }
        // Row's picture Qt gave up on.
        function pictureFailed() {
            var preview = findIn(list.item, 'attachment')
            return preview ? '' + preview.pictureFailed : 'missing:attachment'
        }
        function menuOpen() {
            var row = findIn(list.item, 'messageRow')
            return row ? '' + row.menuOpen : 'missing:messageRow'
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_tap_opens_the_attachment_and_a_long_press_anywhere_opens_the_menu() {
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }

    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));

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
    macro_rules! show {
        ($kind:expr, $path:expr, $state:expr) => {
            call!(
                "show",
                QString::from($kind),
                QString::from($path),
                QString::from($state)
            )
        };
    }

    // Picture Qt reads, and one it can't: cut after half its header.
    let temp = common::temp_tree("row-tap");
    let broken = temp.join("holiday.png");
    let picture = common::a_real_picture();
    let header = std::fs::read(&picture).expect("read the picture");
    std::fs::write(&broken, header.get(..18).expect("header")).expect("write broken");
    let broken = broken.to_string_lossy().into_owned();

    let mut plan = common::Plan::default();

    plan.after(1, move || unsafe {
        record!(
            "load",
            call!(
                "loadList",
                QString::from(common::component_url("ConversationList.qml")),
                QString::from(picture.as_str())
            )
        );
    });
    plan.after(1, move || unsafe {
        record!("picture-tap", call!("tapRow"));
        record!("menu-before", call!("menuOpen"));
        show!("Image", broken.as_str(), "Done");
    });
    // Decode fails on Qt's reader thread: wait for it, not the clock.
    plan.until(1, 20, move |last| unsafe {
        if call!("pictureFailed") != "true" && !last {
            return false;
        }
        record!("broken-tap", call!("tapRow"));
        show!("Video", "/tmp/clip.mp4", "Done");
        true
    });
    plan.after(1, move || unsafe {
        record!("video-tap", call!("tapRow"));
        show!("File", "/tmp/report.pdf", "Done");
    });
    plan.after(1, move || unsafe {
        record!("file-tap", call!("tapRow"));
        show!("Voice", "/tmp/note.ogg", "Done");
    });
    plan.after(1, move || unsafe {
        // Sound plays where it sits: tap on row opens nothing;
        // long press on its play button is still the menu.
        record!("voice-tap", call!("tapRow"));
        record!(
            "voice-hold",
            call!("holdControl", QString::from("audioPlayButton"))
        );
        show!("Text", "", "Available");
    });
    plan.after(1, move || unsafe {
        // Message limit held back: whole row asks for rest.
        record!("held-tap", call!("tapRow"));
        record!("held-copies", call!("copies"));
        show!("Text", "", "Done");
    });
    plan.after(1, move || unsafe {
        record!("here-copies", call!("copies"));
        record!("footer", call!("footer", 0));
        record!("footer-saved", call!("footer", 10));
        call!("showLink", false);
    });
    plan.after(1, move || unsafe {
        record!("link-tap", call!("tapLine", 0));
        record!("words-tap", call!("tapLine", 1));
        call!("showLink", true);
    });
    plan.after(1, move || unsafe {
        record!("notice-link-tap", call!("tapLine", 0));
        show!("Text", "", "Done");
    });
    plan.after(1, move || unsafe {
        record!("text-tap", call!("tapRow"));
        // Webxdc app, apps off: nothing to run, so row hands the .xdc on like any file. Every
        // probe row is called holiday.png, this one too.
        show!("Webxdc", "/tmp/checkers.xdc", "Done");
    });
    plan.after(1, move || unsafe {
        record!("xdc-tap-off", call!("tapRow"));
        record!("apps-on", call!("setApps", true));
    });
    plan.after(1, move || unsafe {
        // Apps on: run here, not handed to whatever system thinks opens .xdc.
        record!("xdc-tap-on", call!("tapRow"));
        call!("showLocated", false);
    });
    plan.after(1, move || unsafe {
        // Location streaming off (experimental, as in Delta Chat): no map.
        record!("point-tap-off", call!("tapRow"));
        record!("locations-on", call!("setLocations", true));
    });
    plan.after(1, move || unsafe {
        // Map of row's own point; then of sender's newest, from their notice.
        record!("point-tap", call!("tapRow"));
        call!("showLocated", true);
    });
    plan.after(1, move || unsafe {
        record!("notice-tap", call!("tapRow"));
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
        value("picture-tap"),
        "open:Image:holiday.png:true:7",
        "a tap on a picture's row did not open the picture, at the width \
         the row drew it, with the message it belongs to (where the \
         gallery opens). {context}"
    );
    assert_eq!(
        value("broken-tap"),
        "open:File:holiday.png:true:7",
        "a tap on a picture that can't be decoded opened the gallery, which \
         shows nothing, rather than handing the file on. {context}"
    );
    assert_eq!(
        value("menu-before"),
        "false",
        "a tap opened the menu. {context}"
    );
    assert_eq!(
        value("video-tap"),
        "open:Video:holiday.png:true:7",
        "a tap on a video's row did not open the video. {context}"
    );
    assert_eq!(
        value("file-tap"),
        "open:File:holiday.png:true:7",
        "a tap on a file's row did not open the file. {context}"
    );
    assert_eq!(
        value("voice-tap"),
        "",
        "a tap on a voice message's row opened something: it plays where \
         it sits. {context}"
    );
    assert_eq!(
        value("voice-hold"),
        "true",
        "a long press on the play button did not reach the row's menu. {context}"
    );
    assert_eq!(
        value("held-tap"),
        "download:7",
        "a tap on a held-back message did not ask for the rest of it. {context}"
    );
    assert_eq!(
        (value("held-copies"), value("here-copies")),
        ("false,false".to_string(), "true,true".to_string()),
        "a held-back message offers to forward or save what is only its file's name and size. \
         {context}"
    );
    assert_eq!(
        (value("link-tap"), value("words-tap")),
        ("ask:https://a.example".to_string(), String::new()),
        "a tap on a link did not follow it, or one beside it did. {context}"
    );
    assert_eq!(
        (value("footer"), value("footer-saved")),
        ("TIME".to_string(), "DATE TIME".to_string()),
        "a message listed under another day than its own does not say when it was sent. {context}"
    );
    assert_eq!(
        value("notice-link-tap"),
        "",
        "a tap on a core notice opened a link nobody sees. {context}"
    );
    // Text with a link handler keeps a press on a link to itself: row hears no long press.
    let bubble = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../qml/components/MessageDelegate.qml"),
    )
    .expect("read the bubble");
    assert!(
        !bubble.contains("onLinkActivated"),
        "holding a link opens it instead of the message's menu"
    );
    assert_eq!(
        value("text-tap"),
        "",
        "a tap on a plain text message did something. {context}"
    );
    assert_eq!(
        value("xdc-tap-off"),
        "open:Webxdc:holiday.png:true:7",
        "a tap on a .xdc did not hand it on where apps are off, so the \
         reader has a row that does nothing. {context}"
    );
    assert_eq!(value("apps-on"), "ok", "apps were not turned on. {context}");
    assert_eq!(
        value("xdc-tap-on"),
        "app:7",
        "a tap on a webxdc did not ask to run it. {context}"
    );
    assert_eq!(
        value("point-tap-off"),
        "",
        "a point opened a map while location streaming is off. {context}"
    );
    assert_eq!(value("locations-on"), "ok", "{context}");
    assert_eq!(
        value("point-tap"),
        "location:7:10",
        "a tap on a row with a point did not ask for its map. {context}"
    );
    assert_eq!(
        value("notice-tap"),
        "location:7:10",
        "a tap on live sharing's notice did not ask for its sender's map. {context}"
    );
}
