//! #511: no tinted strip. Problem is plain text under page's content, which ends above it; a
//! page's short word is Silica's `Notice`; system's long words over a picture get dark behind.
//!
//! Every page with a `Banner`, loaded alone vs stub Silica. Seen: where boxes end. Unseen: look,
//! and where real `Notice` lands (stub draws nothing).

// Qt harness: see qml_chat_info_attached.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        property QtObject pageStack: QtObject {
            property var currentPage: null
            function push(page, properties) { return null }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
            function previousPage(page) { return null }
            function pop() {}
        }
        Loader { id: loader }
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
            return null
        }
        function load(url, properties) {
            loader.setSource('', {})
            loader.setSource(url, properties)
            return loader.status === Loader.Ready
        }
        // Beside `text`: what scrolls, draws a web page or is tapped, and shares pixels with it,
        // or draws outside its box.
        function under(text) {
            var found = []
            var beside = text.parent.children
            for (var i = 0; i < beside.length; i++) {
                var item = beside[i]
                var content = item.contentY !== undefined || item.url !== undefined
                              || item.objectName === 'view'
                              || item.objectName === 'fromPhoneButton'
                if (content && item.visible && item.y + item.height > text.y + 0.5
                        && item.y < text.y + text.height) {
                    found.push(item.objectName || ('' + item))
                }
                if (item.contentY !== undefined && item.visible && !item.clip) {
                    found.push('unclipped ' + (item.objectName || item))
                }
            }
            return found.join(',')
        }
        // A page told something went wrong, then no longer.
        function problem(url, properties, name) {
            if (!load(url, properties)) { return 'load-failed' }
            var page = loader.item
            if (page.drew === false) { page.drew = true }
            var text = findIn(page, name)
            if (!text) { return 'missing:' + name }
            page.errorMessage = ''
            var before = text.height
            page.errorMessage = 'cannot copy a.jpg to Downloads: No space left on device (os error 28)'
            var said = text.visible && text.height > 0 && text.text === page.errorMessage
            var hidden = under(text)
            var strip = findIn(text, 'textBackdrop').visible
            page.errorMessage = ''
            return [before, said, hidden, strip, text.height].join('|')
        }
        // List under a search field and its error text: rows stay in its box?
        function rowsStayIn(url, properties) {
            if (!load(url, properties)) { return 'load-failed' }
            var list = listIn(loader.item)
            return list ? '' + list.clip : 'no-list'
        }
        function listIn(node) {
            if (!node) { return null }
            if (node.delegate !== undefined && node.contentY !== undefined) { return node }
            for (var i = 0; node.children && i < node.children.length; i++) {
                var hit = listIn(node.children[i])
                if (hit) { return hit }
            }
            return null
        }
        // Viewer whose copy is done, then failed.
        function copied(url, properties, name) {
            if (!load(url, properties)) { return 'load-failed' }
            var page = loader.item
            var notice = findIn(page, 'notice')
            var failure = findIn(page, name)
            findIn(page, 'saver').saved('/tmp/a.jpg')
            var saved = [notice.shown, notice.shownText, failure.visible].join('|')
            findIn(page, 'saver').error('no space left')
            var failed = [notice.shown, failure.visible, failure.text,
                          findIn(failure, 'textBackdrop').visible].join('|')
            // Second try done: failure not left under the notice.
            findIn(page, 'saver').saved('/tmp/a.jpg')
            // Viewer's close button stays free: long translations reach across to it.
            var close = findIn(page, 'closeButton')
            var end = close ? close.y + close.height : 0
            var free = close === null
                       || (close.height > 0 && failure.y >= end
                           && notice.shownOffset + Theme.paddingLarge >= end)
            return [saved, failed, failure.visible, free].join('|')
        }
        // Chat scrolled up, a message arrived below: way back stays free under the notice.
        function overJumpButton(url, properties) {
            if (!load(url, properties)) { return 'load-failed' }
            var page = loader.item
            var button = findIn(page, 'jumpButton')
            var list = listIn(page)
            list.stickToBottom = false
            list.missedCount = 1
            page.say('Copied to clipboard')
            var notice = findIn(page, 'notice')
            return [button.visible, button.height > 0,
                    page.height + notice.shownOffset - Theme.paddingLarge <= button.y].join('|')
        }
        // What page says once `name` is told `what`, a problem up: notice lies over the window,
        // so its offset must clear the text (and in a chat, field and bars).
        function says(url, properties, name, what, first, second) {
            if (!load(url, properties)) { return 'load-failed' }
            var page = loader.item
            if (page.drew === false) { page.drew = true }
            page.errorMessage = 'not started'
            var teller = name.length > 0 ? findIn(page, name) : page
            if (!teller) { return 'missing:' + name }
            teller[what](first, second)
            var notice = findIn(page, 'notice') || findIn(page, 'goneNotice')
            var text = findIn(page, 'errorLabel').parent
            return [notice.shown, notice.shownText, text.height > 0,
                    page.height + notice.shownOffset === text.y].join('|')
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn problems_are_plain_text_below_the_page_and_short_words_are_silicas_notice() {
    let temp = std::env::temp_dir().join(format!("piirit-notices-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let tree = common::qml_tree_without_enter_key();

    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    let mut ask = |method: &str, page: &str, properties: &str, more: &[&str]| {
        let mut map = QVariantMap::default();
        for pair in properties.split(',').filter(|pair| !pair.is_empty()) {
            let (key, value) = pair.split_once('=').expect("key=value");
            let value = value
                .parse::<i32>()
                .map_or_else(|_| QVariant::from(QString::from(value)), QVariant::from);
            map.insert(key.into(), value);
        }
        let mut arguments = vec![
            QVariant::from(QString::from(common::page_url_in(&tree, page))),
            QVariant::from(map),
        ];
        arguments.extend(more.iter().map(|text| QVariant::from(QString::from(*text))));
        QString::from_qvariant(engine.invoke_method(method.into(), &arguments))
            .unwrap_or_default()
            .to_string()
    };

    let chat = "accountId=1,chatId=1";
    // App drawn: before, its error stands on the page, not at the foot.
    let web_app = "accountId=1,messageId=10,drew=true";
    let mut wrong = Vec::new();
    for (page, properties, name) in [
        ("BackupPage.qml", "accountId=1", "errorBanner"),
        ("BlockedContactsPage.qml", "accountId=1", "errorBanner"),
        ("CallsPage.qml", "accountId=1", "errorBanner"),
        ("ChatListPage.qml", "accountId=1", "errorBanner"),
        (
            "ChatMediaPage.qml",
            "accountId=1,chatId=1,kind=files",
            "errorBanner",
        ),
        ("ChatPickerPage.qml", "accountId=1", "errorBanner"),
        ("ContactPage.qml", "accountId=1,contactId=10", "errorBanner"),
        ("ConversationPage.qml", chat, "errorBanner"),
        ("EncryptionPage.qml", chat, "errorBanner"),
        ("GroupPage.qml", chat, "errorBanner"),
        ("MessagePage.qml", "accountId=1,messageId=10", "failure"),
        ("ProfilePage.qml", "accountId=1", "errorBanner"),
        ("ProfilesPage.qml", "", "errorBanner"),
        ("QrPage.qml", "accountId=1", "errorBanner"),
        ("SecondDevicePage.qml", "accountId=1", "errorBanner"),
        ("SettingsMessagesPage.qml", "accountId=1", "errorBanner"),
        ("WebxdcPage.qml", web_app, "errorBanner"),
        ("WebxdcStorePage.qml", "", "errorBanner"),
    ] {
        // Height before, said, content under the text, strip behind it, height after.
        let answer = ask("problem", page, properties, &[name]);
        if answer != "0|true||false|0" {
            wrong.push(format!("{page}: {answer}"));
        }
    }
    for page in [
        "AddMembersPage.qml",
        "AttachContactPage.qml",
        "BlockContactPage.qml",
        "NewChatPage.qml",
    ] {
        let answer = ask("rowsStayIn", page, "accountId=1", &[]);
        if answer != "true" {
            wrong.push(format!("{page} rows in their box: {answer}"));
        }
    }
    let picture = "fileUrl=file:///tmp/a.jpg,fileName=a.jpg";
    let gallery = format!("accountId=1,chatId=1,messageId=10,viewType=Image,{picture}");
    for (page, properties, name) in [
        ("PicturePage.qml", picture, "failure"),
        ("GalleryPage.qml", gallery.as_str(), "viewerFailure"),
    ] {
        let answer = ask("copied", page, properties, &[name]);
        if answer != "1|Saved to Downloads/Piirit|false|1|true|no space left|true|false|true" {
            wrong.push(format!("{page}: {answer}"));
        }
    }
    let answer = ask("overJumpButton", "ConversationPage.qml", chat, &[]);
    if answer != "true|true|true" {
        wrong.push(format!("notice over the chat's jump button: {answer}"));
    }
    for (page, properties, told, words) in [
        (
            "ConversationPage.qml",
            chat,
            ["attachmentSaver", "saved", "/tmp/a", ""],
            "Saved to Downloads/Piirit",
        ),
        (
            "ChatListPage.qml",
            "accountId=1,quickChatPending=1",
            ["quickChat", "error", "not found", ""],
            "That chat no longer exists.",
        ),
        (
            "ChatMediaPage.qml",
            "accountId=1,chatId=1,kind=files",
            ["view", "noticed", "Copied to clipboard", ""],
            "Copied to clipboard",
        ),
        (
            "EncryptionPage.qml",
            chat,
            ["copyFingerprints", "clicked", "", ""],
            "Copied to clipboard",
        ),
        (
            "MessagePage.qml",
            "accountId=1,messageId=10",
            ["copyItem", "clicked", "", ""],
            "Copied",
        ),
        (
            "ProfilePage.qml",
            "accountId=1",
            ["profile", "saved", "", ""],
            "Saved",
        ),
        (
            "WebxdcPage.qml",
            web_app,
            ["", "offer", "", "words"],
            "Copied to clipboard",
        ),
        (
            "WebxdcPage.qml",
            web_app,
            ["handoverSaver", "saved", "/tmp/a", ""],
            "Saved to Downloads/Piirit",
        ),
    ] {
        let answer = ask("says", page, properties, &told);
        if answer != format!("1|{words}|true|true") {
            wrong.push(format!("{page} told {told:?}: {answer}"));
        }
    }
    let _ = std::fs::remove_dir_all(&temp);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
