//! Chat pictures, sounds, files, apps: pages of their own, from rows on contact and group pages.
//!
//! Headless vs stub Silica and recording double, group seeded with one of each kind. Checks wiring:
//! gallery draws a tile per picture/video, tap opens the page the conversation opens for that kind;
//! files list names file and size, keeps a copy under sender's name where reader saves files; audio
//! and apps lists draw conversation's own rows, tap on app runs it; kind with none says so; rows
//! on both detail pages open each kind's own page or apps, no Apps row while apps off; audio and
//! files rows sit under age headings.
//!
//! Long press on tile or row offers Show in chat and Delete. Show in chat walks stack down to this
//! chat's conversation, tells it the message, pops to it (stack here hands back a detail page that
//! can't be asked, maybe another chat's conversation, then this chat's). None below (#410): chat
//! opened at message through chat list, else pushed. Delete waits out platform's
//! countdown, then asks core; row gone once core agrees.

// Qt harness: see qml_chat_list.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    // `qt_method!` params match dispatcher (`piirit-shim/src/lib.rs`).
    clippy::needless_pass_by_value
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::Value;

mod common;

/// Silica's `pageStack`, recorded not performed: which page a tap opened, for which media kind.
///
/// Pages under media page are objects probe QML made and handed over (a `QVariant` carries a QML
/// object); `previousPage` answers with them in turn: first a detail page that can't be asked to
/// show a message, then another chat's conversation if set, then this chat's if set.
#[derive(QObject, Default)]
#[allow(non_snake_case)]
struct PageStackProbe {
    base: qt_base_class!(trait QObject),
    /// `push:ChatMediaPage.qml(gallery)|push:GalleryPage.qml(at=10,newestFirst=true)|pop|...`
    log: qt_property!(QString; NOTIFY log_changed),
    log_changed: qt_signal!(),
    /// Contact page under media page.
    detail: qt_property!(QVariant),
    /// Another chat's conversation under that (group's, contact page opened from its Members).
    other: qt_property!(QVariant),
    /// This chat's conversation, lowest.
    chat: qt_property!(QVariant),
    /// Delete dialog, asking which kind of delete: `push` hands it back as Silica hands back the
    /// page it made, and test picks on it.
    chooser: qt_property!(QVariant),
    /// Steps down so far.
    hops: qt_property!(u32),
    push: qt_method!(fn(&mut self, page: QString, properties: QVariantMap) -> QVariant),
    previousPage: qt_method!(fn(&mut self, page: QVariant) -> QVariant),
    pop: qt_method!(fn(&mut self, page: QVariant)),
}

#[allow(non_snake_case)]
impl PageStackProbe {
    fn note(&mut self, entry: &str) {
        let current = self.log.to_string();
        self.log = format!("{current}{entry}|").into();
        self.log_changed();
    }

    fn push(&mut self, page: QString, properties: QVariantMap) -> QVariant {
        let page = page.to_string();
        let name = page.rsplit('/').next().unwrap_or(&page).to_string();
        let kind =
            QString::from_qvariant(properties.value(QString::from("kind"), QVariant::default()))
                .map_or(String::new(), |kind| kind.to_string());
        // Delete dialog carries no kind; it's asked with whether core would take a deletion for
        // everyone of this message, all of it worth reading back.
        let everyone = bool::from_qvariant(
            properties.value(QString::from("canDeleteForEveryone"), QVariant::default()),
        )
        .map(|gate| format!("{}everyone={gate}", if kind.is_empty() { "" } else { "," }))
        .unwrap_or_default();
        // Gallery: message it opens at, and in grid order.
        let at =
            i32::from_qvariant(properties.value(QString::from("messageId"), QVariant::default()))
                .map(|id| format!("at={id}"))
                .unwrap_or_default();
        let order = bool::from_qvariant(
            properties.value(QString::from("newestFirst"), QVariant::default()),
        )
        .map(|newest| format!(",newestFirst={newest}"))
        .unwrap_or_default();
        // Map: where it opens, under what heading.
        let text = |key: &str| {
            QString::from_qvariant(properties.value(QString::from(key), QVariant::default()))
                .map(|value| format!(",{key}={value}"))
                .unwrap_or_default()
        };
        let map = format!("{}{}{}", text("query"), text("heading"), text("subheading"));
        // Conversation: which chat, at which message.
        let number = |key: &str, label: &str| {
            i32::from_qvariant(properties.value(QString::from(key), QVariant::default()))
                .map(|value| format!(",{label}={value}"))
                .unwrap_or_default()
        };
        let find = if name == "ConversationPage.qml" {
            format!(
                "{}{}",
                number("chatId", "chat"),
                number("findMessageId", "find")
            )
        } else {
            String::new()
        };
        // Web view page pushed before engine got its profile: marked (#406).
        let unprepared = name.starts_with("Webxdc") && !piirit_shim::web_engine_prepared();
        let mark = if unprepared { "unprepared " } else { "" };
        self.note(&format!(
            "{mark}push:{name}({kind}{everyone}{at}{order}{map}{find})"
        ));
        if name == "DeleteMessageDialog.qml" {
            return self.chooser.clone();
        }
        QVariant::default()
    }

    /// Page below: detail page first, other chat's conversation and this chat's under it (those
    /// set), nothing under that.
    fn previousPage(&mut self, _page: QVariant) -> QVariant {
        self.hops += 1;
        let below: Vec<&QVariant> = [&self.detail, &self.other, &self.chat]
            .into_iter()
            .filter(|page| !page.is_null())
            .collect();
        usize::try_from(self.hops - 1)
            .ok()
            .and_then(|at| below.get(at).copied())
            .cloned()
            .unwrap_or_default()
    }

    fn pop(&mut self, _page: QVariant) {
        self.hops = 0;
        self.note("pop");
    }
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import 'file://__COMPONENTS__'
    Item {
        function setLocations(on) { Settings.locationStreamingEnabled = on; return 'ok' }
        function setApps(on) { Settings.webxdcEnabled = on; return 'ok' }
        Loader { id: loader }
        function load(url, properties) {
            loader.setSource('', {})
            loader.setSource(url, properties)
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function loadMedia(url, chatId, kind) {
            return load(url, { accountId: 1, chatId: chatId, kind: kind })
        }
        function loadDetail(url, chatId) {
            return load(url, { accountId: 1, chatId: chatId, chatName: 'from the list' })
        }
        // Pages under media page, as stack answers: contact's page (chat's id and name, can't
        // show a message), then conversation, which can and remembers which.
        QtObject {
            id: detailBelow
            objectName: 'detailBelow'
            property int chatId: 2
            property string chatName: 'Anna'
        }
        QtObject {
            id: chatBelow
            objectName: 'chatBelow'
            property int chatId: 2
            property int shown: 0
            function showMessage(messageId) { shown = messageId }
        }
        // Group's conversation under a contact page opened from its Members.
        QtObject {
            id: otherBelow
            objectName: 'otherBelow'
            property int chatId: 99
            property string chatName: 'the group'
            property int shown: 0
            function showMessage(messageId) { shown = messageId }
        }
        property QtObject listPage: QtObject {
            property int accountId: 1
            property string log: ''
            function openChatAbove(chatId, chatName, file, text, messageId) {
                log += 'above:' + chatId + ':' + chatName + ':' + messageId + '|'
            }
        }
        property QtObject appWindow: QtObject {
            property QtObject chatList: listPage
            property QtObject transcriber: null
        }
        // The dialog Delete leads to, as the stack hands it back:
        // which kind of delete is asked there, and this is the answer.
        QtObject {
            id: chooser
            objectName: 'chooser'
            signal picked(bool forEveryone)
            function pick(forEveryone) { picked(forEveryone) }
        }
        function armStack() {
            pageStack.detail = detailBelow
            pageStack.chat = chatBelow
            pageStack.chooser = chooser
            return 'ok'
        }
        function pickDelete(forEveryone) { chooser.pick(forEveryone); return 'ok' }
        function shownInChat() { return '' + chatBelow.shown }
        // Contact page opened from group's Members: group's conversation under it, this chat's
        // under that (`mine`) or not; window's list's profile (0: no list).
        function armOther(mine, listAccount) {
            pageStack.hops = 0
            chatBelow.shown = 0
            pageStack.other = otherBelow
            pageStack.chat = mine ? chatBelow : null
            listPage.accountId = listAccount
            appWindow.chatList = listAccount > 0 ? listPage : null
            return 'ok'
        }
        function disarmOther() {
            pageStack.hops = 0
            pageStack.other = null
            pageStack.chat = chatBelow
            listPage.accountId = 1
            appWindow.chatList = listPage
            return 'ok'
        }
        function shownElsewhere() {
            return chatBelow.shown + ':' + otherBelow.shown + ':' + listPage.log
        }
        // The wait before a deletion, turned down from four seconds.
        function hurry(ms) { loader.item.pendingDelay = ms; return 'ok' }
        // Swipe back: Deactivating is when waits end.
        function leave() { loader.item.status = PageStatus.Deactivating; return 'ok' }
        // Where the platform says downloads go, pointed at a directory
        // of this test's own: a saved file goes there.
        function setDownloads(folder) { StandardPaths.download = folder; return 'ok' }
        // `data` rather than `children`: the model is a plain QObject, so
        // it is not among an Item's visual children at all.
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            // A row's menu is not among its children.
            if (node.menu) {
                var inMenu = findIn(node.menu, name)
                if (inMenu) { return inMenu }
            }
            return null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        function click(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        // Every item named so, once each (walk meets list rows twice): headings share a name.
        function allIn(node, name, found) {
            if (!node) { return found }
            if (node.objectName === name && found.indexOf(node) < 0) { found.push(node) }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) { allIn(kids[i], name, found) }
            if (node.contentItem && node.contentItem !== node) { allIn(node.contentItem, name, found) }
            return found
        }
        /// Texts of the shown ones, joined.
        function shownTexts(name) {
            return allIn(loader.item, name, []).filter(function(item) { return item.visible })
                .map(function(item) { return item.text }).join(',')
        }
        // A part of one particular row, since every row has one.
        function getIn(rowName, name, property) {
            var item = findIn(findIn(loader.item, rowName), name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        // A menu item of one particular row, since every row has one.
        function clickIn(rowName, itemName) {
            var row = findIn(loader.item, rowName)
            if (!row) { return 'missing:' + rowName }
            var item = findIn(row.menu, itemName)
            if (!item) { return 'missing:' + itemName }
            item.clicked()
            return 'ok'
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_chats_media_has_pages_of_its_own_behind_rows() {
    let temp = std::env::temp_dir().join(format!("piirit-chat-media-page-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // File fake says group holds, so a copy of it can be made.
    let fake_dir = std::path::Path::new("/tmp/piirit-fake");
    std::fs::create_dir_all(fake_dir).expect("create the fake's file dir");
    // Under its hash, as real core keeps received file: sender's name is on message; copy carries
    // it.
    std::fs::write(
        fake_dir.join("6f5902ac237024bdd0c176cb93063dc4.pdf"),
        b"%PDF-1.4 notes",
    )
    .expect("write the fake pdf");
    let downloads = temp.join("Downloads");

    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let stack_box = QObjectBox::new(PageStackProbe::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.set_object_property("pageStack".into(), stack_box.pinned());
    // Components dir imported so probe can write settings.
    let components =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components");
    engine.load_data(QByteArray::from(
        PROBE_QML
            .replace("__COMPONENTS__", &components.display().to_string())
            .as_str(),
    ));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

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
    macro_rules! get {
        ($name:expr, $property:expr) => {
            call!("get", QString::from($name), QString::from($property))
        };
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }

    let media_page = common::page_url("ChatMediaPage.qml");
    let contact_page = common::page_url("ContactPage.qml");
    let group_page = common::page_url("GroupPage.qml");
    let downloads_for_probe = downloads.to_string_lossy().into_owned();

    let mut plan = common::Plan::default();

    // Group gallery: picture, video.
    let page = media_page.clone();
    plan.after(1, move || unsafe {
        record!(
            "load-gallery",
            call!(
                "loadMedia",
                QString::from(page.clone()),
                2,
                QString::from("gallery")
            )
        );
    });

    plan.after(2, move || unsafe {
        record!("gallery-loaded", get!("media", "loaded"));
        record!("gallery-count", get!("media", "count"));
        record!("gallery-busy", get!("mediaBusy", "running"));
        record!("gallery-placeholder", get!("placeholder", "enabled"));
        // Newest first.
        record!("first-tile", get!("mediaTile15", "objectName"));
        record!("second-tile", get!("mediaTile10", "objectName"));
        record!("video-thumb", get!("mediaTile15", "fileUrl"));
        record!("video-mark", get!("mediaTile15", "isVideo"));
        record!(
            "video-read-as",
            call!(
                "getIn",
                QString::from("mediaTile15"),
                QString::from("tileThumbnail"),
                QString::from("requestedMime")
            )
        );
        record!("picture-thumb", get!("mediaTile10", "fileUrl"));
        record!("picture-mark", get!("mediaTile10", "isVideo"));
        record!("open-picture", call!("click", QString::from("mediaTile10")));
        record!("open-video", call!("click", QString::from("mediaTile15")));
        // Show in chat from video tile: conversation two pages down told which message, popped to.
        record!("arm-stack", call!("armStack"));
        record!(
            "show-in-chat",
            call!(
                "clickIn",
                QString::from("mediaTile15"),
                QString::from("showItem")
            )
        );
        record!("shown-in-chat", call!("shownInChat"));
        // Group's conversation in between: passed over for this chat's.
        record!("arm-other", call!("armOther", true, 1));
        record!(
            "show-past-other",
            call!(
                "clickIn",
                QString::from("mediaTile15"),
                QString::from("showItem")
            )
        );
        record!("shown-past-other", call!("shownElsewhere"));
        // Only the group's: this chat opened at message, through list, else pushed.
        record!("arm-none", call!("armOther", false, 1));
        record!(
            "show-none",
            call!(
                "clickIn",
                QString::from("mediaTile15"),
                QString::from("showItem")
            )
        );
        record!("shown-none", call!("shownElsewhere"));
        record!("arm-other-profile", call!("armOther", false, 2));
        record!(
            "show-other-profile",
            call!(
                "clickIn",
                QString::from("mediaTile15"),
                QString::from("showItem")
            )
        );
        record!("arm-no-list", call!("armOther", false, 0));
        record!(
            "show-no-list",
            call!(
                "clickIn",
                QString::from("mediaTile15"),
                QString::from("showItem")
            )
        );
        record!("disarm-other", call!("disarmOther"));
        // Delete from picture tile: countdown over it, row stays while it runs, goes after.
        record!("hurry", call!("hurry", 200));
        record!(
            "delete-picture",
            call!(
                "clickIn",
                QString::from("mediaTile10"),
                QString::from("deleteItem")
            )
        );
        // Delete kind asked before countdown.
        record!("countdown-before-pick", get!("mediaRemorse", "active"));
        record!("pick-delete", call!("pickDelete", false));
        record!("countdown-up", get!("mediaRemorse", "active"));
        record!("count-while-waiting", get!("media", "count"));
    });

    let page = media_page.clone();
    plan.after(2, move || unsafe {
        record!("count-after-delete", get!("media", "count"));
        record!("video-still-there", get!("mediaTile15", "objectName"));
        // Files list: document, named, sized.
        record!(
            "load-files",
            call!(
                "loadMedia",
                QString::from(page.clone()),
                2,
                QString::from("files")
            )
        );
    });

    let folder = downloads_for_probe;
    plan.after(2, move || unsafe {
        record!("files-count", get!("media", "count"));
        record!("file-name", get!("fileName", "text"));
        record!("file-size", get!("fileDetail", "text"));
        record!("file-icon", get!("documentIcon", "source"));
        record!("file-page-type", get!("documentPdf", "mimeType"));
        record!("file-page-source", get!("documentPdf", "source"));
        record!("file-page-stored", get!("documentPage", "source"));
        record!("file-page-twice", get!("attachmentPage", "objectName"));
        record!("file-caption", get!("rowCaption", "text"));
        record!("file-open", get!("openItem", "visible"));
        record!("files-title", get!("pageHeader", "title"));
        call!("setDownloads", QString::from(folder.clone()));
        record!("save", call!("click", QString::from("saveItem")));
        // Delete, then leave before the wait is up: goes on the way out, not lost.
        record!("long-wait", call!("hurry", 600_000));
        record!(
            "delete-file",
            call!(
                "clickIn",
                QString::from("mediaRow12"),
                QString::from("deleteItem")
            )
        );
        record!("pick-file-delete", call!("pickDelete", false));
        record!("leave-files", call!("leave"));
    });

    // Copy made off Qt thread; notice comes at least a loop turn later, so read here, not right
    // after tap. Before next list loads, which takes down page that would show it.
    let page = media_page.clone();
    plan.after(1, move || unsafe {
        record!("saved-notice", get!("noticeLabel", "text"));
        record!("files-after-leave", get!("media", "count"));
        record!(
            "load-audio",
            call!(
                "loadMedia",
                QString::from(page.clone()),
                2,
                QString::from("audio")
            )
        );
    });

    let page = media_page.clone();
    plan.after(1, move || unsafe {
        record!("audio-count", get!("media", "count"));
        record!("audio-row", get!("mediaRow13", "objectName"));
        record!("audio-label", get!("audioLabel", "text"));
        record!("audio-time", get!("audioTime", "text"));
        record!(
            "load-apps",
            call!(
                "loadMedia",
                QString::from(page.clone()),
                2,
                QString::from("apps")
            )
        );
    });

    let page = media_page.clone();
    plan.after(2, move || unsafe {
        record!("apps-count", get!("media", "count"));
        record!("app-name", get!("webxdcName", "text"));
        record!("open-app", call!("click", QString::from("mediaRow14")));
        // Chat with nothing of kind.
        record!(
            "load-empty",
            call!(
                "loadMedia",
                QString::from(page.clone()),
                1,
                QString::from("gallery")
            )
        );
    });

    let page = media_page;
    plan.after(2, move || unsafe {
        record!("empty-loaded", get!("media", "loaded"));
        record!("empty-count", get!("media", "count"));
        record!("empty-placeholder", get!("placeholder", "enabled"));
        record!("empty-text", get!("placeholder", "text"));
        record!(
            "load-sections",
            call!(
                "loadMedia",
                QString::from(page.clone()),
                2,
                QString::from("audio")
            )
        );
    });

    let page = contact_page;
    plan.after(2, move || unsafe {
        // Fake core's messages are from 2023: all under one heading.
        record!(
            "date-section",
            call!("shownTexts", QString::from("dateSection"))
        );
        // Contact rows, apps off.
        record!(
            "load-contact",
            call!("loadDetail", QString::from(page.clone()), 1)
        );
    });

    let page = group_page;
    plan.after(2, move || unsafe {
        record!(
            "contact-media-names",
            ["galleryRow", "audioRow", "filesRow"]
                .map(|row| {
                    call!(
                        "getIn",
                        QString::from(row),
                        QString::from("doorLabel"),
                        QString::from("text")
                    )
                })
                .join(",")
        );
        record!("contact-apps", get!("appsRow", "visible"));
        for row in ["galleryRow", "audioRow", "filesRow"] {
            record!(row, call!("click", QString::from(row)));
        }
        // Location streaming off (experimental, as in Delta Chat): no map row.
        record!("contact-map-off", get!("mapRow", "visible"));
        record!("locations-on", call!("setLocations", true));
        // Chat's map: core readies app first, page follows.
        record!("contact-map", call!("click", QString::from("mapRow")));
    });
    let stack_early = std::ptr::addr_of!(stack_box);
    plan.until(1, 10, move |last| unsafe {
        // SAFETY: fires only while `exec()` runs; `stack_box` outlives it.
        let done = (*stack_early)
            .pinned()
            .borrow()
            .log
            .to_string()
            .contains("heading=");
        if !(done || last) {
            return false;
        }
        // Group page, apps on.
        record!("apps-on", call!("setApps", true));
        record!(
            "load-group",
            call!("loadDetail", QString::from(page.clone()), 2)
        );
        true
    });

    plan.after(2, move || unsafe {
        record!("group-apps", get!("appsRow", "visible"));
        record!(
            "group-apps-mark",
            call!(
                "getIn",
                QString::from("appsRow"),
                QString::from("appMark"),
                QString::from("visible")
            )
        );
        record!(
            "open-group-media",
            call!("click", QString::from("audioRow"))
        );
        record!("open-apps", call!("click", QString::from("appsRow")));
        call!("setLocations", false);
        record!("group-map-off", get!("mapRow", "visible"));
        call!("setLocations", true);
        record!("open-map", call!("click", QString::from("mapRow")));
    });
    let stack_ptr = std::ptr::addr_of!(stack_box);
    plan.until(1, 10, move |last| {
        // SAFETY: fires only while `exec()` runs; `stack_box` outlives it.
        let log = unsafe { (*stack_ptr).pinned().borrow().log.to_string() };
        let done = log.matches("heading=").count() == 2;
        if done || last {
            unsafe { (*engine_ptr).quit() };
        }
        done
    });

    plan.run();
    engine.exec();

    let navigation = stack_box.pinned().borrow().log.to_string();
    assert_pages(&steps, &navigation, &common::calls(&journal));
    assert_eq!(
        std::fs::read(downloads.join("Piirit").join("notes.pdf"))
            .ok()
            .as_deref(),
        Some(&b"%PDF-1.4 notes"[..]),
        "Save to device did not put a copy of the file, under the name the \
         sender gave it, in Piirit's folder in Downloads"
    );
    let _ = std::fs::remove_dir_all(&temp);
}

/// What each page showed, opened, asked.
#[allow(clippy::too_many_lines)]
fn assert_pages(steps: &[(&str, String)], navigation: &str, calls: &[(String, Value)]) {
    let names: Vec<&str> = calls.iter().map(|(name, _)| name.as_str()).collect();
    let context = format!("steps: {steps:?}\nnavigation: {navigation}\ncalls: {names:?}");
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };

    for label in [
        "load-gallery",
        "open-picture",
        "open-video",
        "arm-stack",
        "show-in-chat",
        "hurry",
        "delete-picture",
        "pick-delete",
        "load-files",
        "save",
        "long-wait",
        "delete-file",
        "pick-file-delete",
        "leave-files",
        "load-audio",
        "load-apps",
        "open-app",
        "load-empty",
        "load-sections",
        "load-contact",
        "galleryRow",
        "audioRow",
        "filesRow",
        "apps-on",
        "load-group",
        "open-group-media",
        "open-apps",
    ] {
        assert_eq!(value(label), "ok", "step {label} failed. {context}");
    }

    // Gallery: both rows, newest first, each with its file, video marked as one.
    for (label, expected, complaint) in [
        ("gallery-loaded", "true", "the gallery never loaded"),
        (
            "gallery-count",
            "2",
            "the gallery does not hold the picture and the video",
        ),
        (
            "gallery-busy",
            "false",
            "the gallery is still said to be loading",
        ),
        (
            "gallery-placeholder",
            "false",
            "a gallery with pictures in it says it has none",
        ),
        (
            "first-tile",
            "mediaTile15",
            "the newest item is not the first tile",
        ),
        ("second-tile", "mediaTile10", "the picture has no tile"),
        ("video-mark", "true", "the video is not marked as one"),
        (
            "video-read-as",
            "video/mp4",
            "the thumbnailer is asked to read the video as a picture (#495)",
        ),
        ("picture-mark", "false", "the picture is marked as a video"),
    ] {
        assert_eq!(value(label), expected, "{complaint}. {context}");
    }
    assert!(
        value("video-thumb").ends_with("clip.mp4"),
        "the video's tile does not show the video. {context}"
    );
    assert!(
        value("picture-thumb").ends_with("photo.jpg"),
        "the picture's tile does not show the picture. {context}"
    );

    // Show in chat popped; Delete kept row until core agreed.
    for (label, expected, complaint) in [
        (
            "shown-in-chat",
            "15",
            "Show in chat did not tell the conversation which message",
        ),
        (
            "shown-past-other",
            "15:0:",
            "Show in chat stopped at another chat's conversation (a group's, under a member's page)",
        ),
        (
            "shown-none",
            "0:0:above:2:Anna:15|",
            "Show in chat with no conversation of this chat below did not open it at the message",
        ),
        (
            // Missing, not "false": countdown built first time a tile asks for one, and the asking
            // tap is page's answer, not menu entry.
            "countdown-before-pick",
            "missing:mediaRemorse",
            "Delete started a countdown before the reader had said which \
             kind of delete it is",
        ),
        (
            "countdown-up",
            "true",
            "Delete did not put the platform's countdown up over the tile",
        ),
        (
            "count-while-waiting",
            "2",
            "the picture went before its countdown had run",
        ),
        (
            "count-after-delete",
            "1",
            "the picture is still listed after the core deleted it",
        ),
        (
            "video-still-there",
            "mediaTile15",
            "deleting the picture took the video with it",
        ),
    ] {
        assert_eq!(value(label), expected, "{complaint}. {context}");
    }
    assert!(
        navigation.contains("push:DeleteMessageDialog.qml(everyone=false)"),
        "Delete did not ask which kind of delete it is, or offered to \
         delete somebody else's picture for everyone -- which the core \
         refuses. {context}"
    );
    assert!(
        calls.contains(&("delete_messages".to_string(), serde_json::json!([1, [10]]))),
        "the core was not asked to delete the picture. {context}"
    );
    assert!(
        !calls
            .iter()
            .any(|(name, _)| name == "delete_messages_for_all"),
        "the picture was deleted for everybody in the chat, and the \
         reader asked for it to go from their own phone. {context}"
    );

    // Files list: document, size, icon, sender, Downloads copy.
    for (label, expected, complaint) in [
        (
            "files-count",
            "1",
            "the files list does not hold the document",
        ),
        ("file-name", "notes.pdf", "the file is not named"),
        ("files-title", "Files", "the files page is not headed Files"),
        (
            "files-after-leave",
            "0",
            "a delete still waiting when the page was left was lost",
        ),
        ("file-size", "20.5 kB", "the file's size is not said"),
        (
            "saved-notice",
            "Saved to Downloads/Piirit",
            "saving did not say where the copy went",
        ),
    ] {
        assert_eq!(value(label), expected, "{complaint}. {context}");
    }
    assert!(
        value("file-icon").contains("icon-m-file-pdf"),
        "a PDF is not drawn with the theme's PDF icon. {context}"
    );
    // Page over icon: thumbnailer asked for the PDF's own file, as a PDF.
    assert_eq!(
        value("file-page-type"),
        "application/pdf",
        "the thumbnailer is not told the file is a PDF. {context}"
    );
    assert_eq!(
        value("file-page-source"),
        "file:///tmp/piirit-fake/6f5902ac237024bdd0c176cb93063dc4.pdf",
        "the thumbnailer is not asked for the PDF's first page. {context}"
    );
    assert_eq!(
        value("file-page-twice"),
        "missing:attachmentPage",
        "the files row drew the page a second time, as a chat bubble does. {context}"
    );
    assert_eq!(
        value("file-page-stored"),
        "",
        "a PDF was read as an office file. {context}"
    );
    assert!(
        value("file-caption").starts_with("Ada Lovelace · "),
        "the row does not say who sent the file and when. {context}"
    );
    assert_eq!(
        value("file-open"),
        "true",
        "a file's menu no longer offers to open it in another app. {context}"
    );

    // Audio: player row; apps: name from core.
    for (label, expected, complaint) in [
        (
            "audio-count",
            "1",
            "the audio list does not hold the voice message",
        ),
        ("audio-row", "mediaRow13", "the voice message has no row"),
        (
            "audio-label",
            "Voice message",
            "the voice message is not drawn as one",
        ),
        // Message's length said before play: player not made until play pressed, so has none.
        (
            "audio-time",
            "0:00 / 0:04",
            "the voice message does not say how long it is",
        ),
        ("apps-count", "1", "the apps list does not hold the app"),
        ("app-name", "Checkers", "the app is not named"),
    ] {
        assert_eq!(value(label), expected, "{complaint}. {context}");
    }

    // Nothing of kind: said so.
    for (label, expected, complaint) in [
        ("empty-loaded", "true", "an empty gallery never loaded"),
        ("empty-count", "0", "a chat with no pictures has some"),
        (
            "empty-placeholder",
            "true",
            "an empty gallery does not say it is empty",
        ),
        (
            "empty-text",
            "No pictures or videos yet",
            "the empty gallery says the wrong thing",
        ),
    ] {
        assert_eq!(value(label), expected, "{complaint}. {context}");
    }

    // Rows under age headings: one heading over the list, its group's name.
    assert_eq!(
        value("date-section"),
        "Older",
        "audio sits under no age heading, or one per row. {context}"
    );

    // Rows on both detail pages: no Apps row while apps off, nor Map while streaming off.
    for (label, expected, complaint) in [
        (
            "contact-media-names",
            "Gallery,Audio,Files",
            "the contact page has no Gallery, Audio and Files rows",
        ),
        (
            "contact-apps",
            "missing:appsRow",
            "the contact page offers apps while they are off",
        ),
        (
            "contact-map-off",
            "missing:mapRow",
            "the contact page offers the map while location streaming is off",
        ),
        ("locations-on", "ok", "location streaming was not turned on"),
        (
            "group-map-off",
            "missing:mapRow",
            "the group page offers the map while location streaming is off",
        ),
        (
            "group-apps",
            "true",
            "the group page offers no apps while they are on",
        ),
        ("group-apps-mark", "true", "the apps row draws no mark"),
    ] {
        assert_eq!(value(label), expected, "{complaint}. {context}");
    }

    // Each tap opened right page: gallery at tapped picture/video (grid order), app page, tile's
    // kind page, and Delete the dialog asking delete kind (as conversation asks too).
    assert_eq!(
        navigation,
        "push:GalleryPage.qml(at=10,newestFirst=true)|\
         push:GalleryPage.qml(at=15,newestFirst=true)|pop|pop|\
         push:ConversationPage.qml(,chat=2,find=15)|push:ConversationPage.qml(,chat=2,find=15)|\
         push:DeleteMessageDialog.qml(everyone=false)|\
         push:DeleteMessageDialog.qml(everyone=false)|push:WebxdcPage.qml(at=14)|\
         push:ChatMediaPage.qml(gallery,everyone=true)|push:ChatMediaPage.qml(audio,everyone=true)|\
         push:ChatMediaPage.qml(files,everyone=true)|\
         push:WebxdcPage.qml(at=101,query=?bounds=60.1,24.9,60.2,25,heading=from the list,\
         subheading=Map)|\
         push:ChatMediaPage.qml(audio,everyone=true)|push:ChatMediaPage.qml(apps,everyone=true)|\
         push:NoLocationsPage.qml(,heading=from the list,subheading=Map)|",
        "a tap did not open the right page, or Show in chat did not pop \
         back to the conversation, or the map row opened no chat map framing its locations, \
         or a chat with none a map all the same. {context}"
    );

    // Each page asked core for its kinds.
    let asked: Vec<Value> = calls
        .iter()
        .filter(|(name, _)| name == "get_chat_media")
        .map(|(_, params)| params.clone())
        .collect();
    for wanted in [
        serde_json::json!([1, 2, "Image", "Gif", "Video"]),
        serde_json::json!([1, 2, "File", "Vcard", null]),
        serde_json::json!([1, 2, "Audio", "Voice", null]),
        serde_json::json!([1, 2, "Webxdc", null, null]),
        serde_json::json!([1, 1, "Image", "Gif", "Video"]),
    ] {
        assert!(
            asked.contains(&wanted),
            "the core was not asked for {wanted}. {context}"
        );
    }
}
