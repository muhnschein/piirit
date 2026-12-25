//! Shared from elsewhere on phone. Desktop file puts app in share sheet; platform calls app's
//! D-Bus objects (`qml/share/ShareTarget.qml`). Pinned (our part): file, text, link and contact
//! taken out, reach window, window asks which chat (only when a profile exists), chosen chat
//! opens carrying them, once: chat already open takes them on its page. Bus is a stub: whether
//! phone offers app is a device question (`docs/HARBOUR.md`).

// Qt harness: see qml_startup.rs.
#![allow(unsafe_code, unused_unsafe, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Root stands in for window while `ShareTarget.qml` loads alone: a `Loader`-built component
/// reads ids from file that loaded it, which is how it reaches `appWindow` in the real one.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: appWindow

        property string log: ''
        property int accountId: 0

        function activate() { log += 'activate;' }
        function shareInto(filePath, text) { log += 'share:' + filePath + '|' + text + ';' }

        // Silica's stack: pages on it, bottom first; names, or the real chat page.
        property QtObject pageStack: QtObject {
            property var pages: []
            property Item currentPage: null
            property int depth: 0
            property var given: ({})
            function push(page, properties) {
                given = properties
                pages.push(('' + page).split('/').pop())
                picker = asking.createObject(appWindow)
                return picker
            }
            function replace(page, properties) { pages.pop(); return push(page, properties) }
            property bool moving: false
            function pop(to) {
                if (moving) { return null }
                do { pages.pop() } while (to && pages.length > 0 && pages[pages.length - 1] !== to)
                return picker
            }
            function find(test) {
                for (var i = pages.length - 1; i >= 0; i--) {
                    var page = pages[i] === 'CallPage.qml' ? staying
                               : typeof pages[i] === 'string' ? named : pages[i]
                    if (test(page)) { return page }
                }
                return null
            }
        }
        property Item picker: null
        // Any page but a chat.
        Item { id: named; property int chatId: 3; property int accountId: 7 }
        Item { id: staying; property bool pausesQuickActions: true }
        Component { id: asking; Item { signal chatPicked(int chatId, string chatName) } }

        Loader { id: target }
        Loader { id: window }
        Loader { id: chat }

        function load(targetUrl, windowUrl, chatUrl) {
            target.setSource(targetUrl, {})
            window.setSource(windowUrl, {})
            chat.setSource(chatUrl, { accountId: 7, chatId: 3, status: PageStatus.Active })
            return [target, window, chat].every(function (one) {
                return one.status === Loader.Ready
            }) ? 'ok' : 'load-failed'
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
        /// Platform's call: a method's object, and what is shared as JSON.
        function share(method, resources) {
            findIn(target.item, method).share({ resources: JSON.parse(resources) })
            var out = log
            log = ''
            return out
        }
        /// Window takes a share while `lower` is over the list (`chat`: chat 3, then names);
        /// reader picks chat `chatId`.
        /// Answers stack and what the new page was given.
        function pick(account, lower, chatId, path, words) {
            window.item.accountId = account
            pageStack.given = {}
            pageStack.pages = ['ChatListPage.qml'].concat(
                lower.split(',').filter(String).map(function (name) {
                    return name === 'chat' ? chat.item : name
                }))
            window.item.shareInto(path, words)
            if (account > 0) {
                var asked = pageStack.given
                if (asked.accountId !== account || asked.closeOnPick !== false) {
                    return 'wrong picker'
                }
                pageStack.given = {}
                picker.chatPicked(chatId, 'Ada')
            }
            var names = pageStack.pages.map(function (page) {
                return typeof page === 'string' ? page : 'open chat'
            })
            return names.join(',') + ' ' + JSON.stringify(pageStack.given)
        }
        // Page in front, and what it was told went wrong.
        function inFront(on) {
            pageStack.currentPage = on === 'yes' ? chat.item : null
            return chat.item.errorMessage
        }
        // Page with no place for it (Settings): what window said instead, and how often.
        function saidOverPage() {
            pageStack.currentPage = named
            var notice = findIn(target.item, 'shareNotice')
            return notice.shown + ' ' + notice.shownText
        }
        function field(text) {
            var item = findIn(chat.item, 'messageField')
            if (text.length > 0) { item.text = text }
            return item.text
        }
        // What chats left with a reply or file unsent write to (`ConversationPage.leaveRest`).
        function leftInChats() { return typeof window.item.leftInChats }
        // What every play button plays through.
        function sounds() { return typeof window.item.sounds.toggle }
        function moving(on) { pageStack.moving = on === 'yes'; return 'ok' }
        function attached() { return '' + chat.item.attachmentPath }
        function dropBar() { chat.item.dropAttachment(); return 'ok' }
        function named(path) { return chat.item.displayName(path) }
        function edit(id, text) { chat.item.beginEdit(id, text); return 'ok' }
        function cancelEdit() { chat.item.cancelEdit(); return 'ok' }
    }
";

const PNG: &str = "/tmp/piirit-shared.png";
const VCARD: &str = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Lovelace;Ada\r\nEND:VCARD\r\n";

struct Probe(QmlEngine);

impl Probe {
    fn call(&mut self, name: &str, args: &[&str]) -> String {
        let args: Vec<QVariant> = args.iter().map(|arg| QString::from(*arg).into()).collect();
        let said = self.0.invoke_method(name.into(), &args);
        QString::from_qvariant(said).unwrap_or_default().to_string()
    }

    fn pick(&mut self, account: i32, lower: &str, chat: i32, path: &str, words: &str) -> String {
        let said = self.0.invoke_method(
            "pick".into(),
            &[
                account.into(),
                QString::from(lower).into(),
                chat.into(),
                QString::from(path).into(),
                QString::from(words).into(),
            ],
        );
        QString::from_qvariant(said).unwrap_or_default().to_string()
    }
}

#[test]
fn what_is_shared_reaches_the_chat_the_reader_picks() {
    let temp = common::temp_tree("qml-share");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // `EnterKey` has no stub; window reaches pages using it.
    let tree = common::qml_tree_without_enter_key();

    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    common::register_dbus_enum();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.set_property(
        "rpcServerPath".into(),
        QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    engine.load_data(QByteArray::from(PROBE_QML));
    let mut probe = Probe(engine);

    let url = |file: &str| format!("file://{}", tree.join(file).display());
    assert_eq!(
        probe.call(
            "load",
            &[
                &url("share/ShareTarget.qml"),
                &url("piirit.qml"),
                &url("pages/ConversationPage.qml"),
            ],
        ),
        "ok"
    );

    what_the_platform_hands_over(&mut probe, &temp.join("cache"));
    what_the_window_does_with_it(&mut probe, &temp.join("cache/piirit/piirit/captures"));
}

fn what_the_platform_hands_over(probe: &mut Probe, cache: &std::path::Path) {
    let took = |file: &str, text: &str| format!("activate;share:{file}|{text};");
    // Gallery, file manager: plain path. File URL: some apps.
    let png = format!("[\"{PNG}\"]");
    assert_eq!(probe.call("share", &["shareFiles", &png]), took(PNG, ""));
    let png_url = format!("[\"file://{PNG}\"]");
    assert_eq!(
        probe.call("share", &["shareFiles", &png_url]),
        took(&format!("file://{PNG}"), "")
    );
    // Notes: text with a name of its own.
    let note = r#"[{"data": "hello there", "name": "note.txt", "type": "text/plain"}]"#;
    assert_eq!(
        probe.call("share", &["shareText", note]),
        took("", "hello there")
    );
    // Browser's link: no `name`, no `data` (#556). Sheet's both entries.
    let link =
        r#"[{"type": "text/x-url", "linkTitle": "A page", "status": "https://example.org/"}]"#;
    for method in ["shareText", "shareFiles"] {
        assert_eq!(
            probe.call("share", &[method, link]),
            took("", "https://example.org/"),
            "{method}"
        );
    }
    // Nothing shared: no chat to open.
    assert_eq!(probe.call("share", &["shareFiles", "[]"]), "");
    assert_eq!(probe.call("share", &["shareText", "[{}, null]"]), "");

    // People's contact: a file, not its code in message field (#558). Twice: first one may wait
    // on another chat's bar.
    let captures = cache.join("piirit/piirit/captures");
    let contact = serde_json::json!([
        {"name": "AdaLovelace.vcf", "data": VCARD, "type": "text/x-vcard"}
    ])
    .to_string();
    for name in ["AdaLovelace.vcf", "AdaLovelace-2.vcf"] {
        let file = captures.join(name);
        assert_eq!(
            probe.call("share", &["shareText", &contact]),
            took(&file.to_string_lossy(), "")
        );
        assert_eq!(std::fs::read_to_string(file).expect("card"), VCARD);
    }
    // Notes' vNote: a file too.
    let vnote = serde_json::json!([{"name": "Milk.vnt", "data": "BEGIN:VNOTE"}]).to_string();
    assert_eq!(
        probe.call("share", &["shareText", &vnote]),
        took(&captures.join("Milk.vnt").to_string_lossy(), "")
    );
    // Known by type alone.
    let unnamed = serde_json::json!([{"data": VCARD, "type": "text/vcard"}]).to_string();
    assert_eq!(
        probe.call("share", &["shareText", &unnamed]),
        took(&captures.join("contact.vcf").to_string_lossy(), "")
    );

    // Contact that cannot be written: app opens and says so.
    std::fs::remove_dir_all(&captures).expect("captures gone");
    std::fs::write(&captures, "").expect("file in their place");
    probe.call("inFront", &["yes"]);
    assert_eq!(probe.call("share", &["shareText", &contact]), "activate;");
    assert_eq!(probe.call("inFront", &["no"]), "not saved");
    assert_eq!(probe.call("saidOverPage", &[]), "0 ");
    assert_eq!(probe.call("share", &["shareText", &contact]), "activate;");
    assert_eq!(
        probe.call("saidOverPage", &[]),
        "1 The file could not be saved."
    );
    std::fs::remove_file(&captures).expect("file gone");
    std::fs::create_dir_all(&captures).expect("captures back");
}

fn what_the_window_does_with_it(probe: &mut Probe, captures: &std::path::Path) {
    assert_eq!(probe.call("leftInChats", &[]), "object");
    assert_eq!(probe.call("sounds", &[]), "function");
    // No profile yet: no chat to ask about.
    assert_eq!(probe.pick(0, "", 3, PNG, ""), "ChatListPage.qml {}");
    // Chat not open: its page over the list, carrying the file.
    let opened = probe.pick(7, "", 3, PNG, "");
    let (stack, given) = opened.split_once(' ').expect("stack and properties");
    assert_eq!(stack, "ChatListPage.qml,ConversationPage.qml");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(given).expect("properties"),
        serde_json::json!({
            "accountId": 7, "chatId": 3, "chatName": "Ada", "sharedFile": PNG, "sharedText": ""
        })
    );

    // Under the picker already: back to its page, no second one (#555).
    let back = "ChatListPage.qml,open chat {}";
    assert_eq!(probe.pick(7, "chat", 3, PNG, ""), back);
    assert_eq!(probe.call("attached", &[]), PNG);
    // Named as sent (`local_path`): '%' decoded in a file URL alone (#465).
    assert_eq!(probe.call("named", &["/tmp/a%20b.jpg"]), "a%20b.jpg");
    assert_eq!(probe.call("named", &["file:///tmp/a%20b.jpg"]), "a b.jpg");
    // Pages still moving, Silica refuses: picker stays, nothing taken.
    probe.call("moving", &["yes"]);
    assert_eq!(
        probe.pick(7, "chat", 3, "/tmp/other.png", ""),
        "ChatListPage.qml,open chat,ChatPickerPage.qml {}"
    );
    probe.call("moving", &["no"]);
    assert_eq!(probe.call("attached", &[]), PNG);
    // Text after what is typed; file stays.
    probe.call("field", &["typed"]);
    assert_eq!(probe.pick(7, "chat", 3, "", "shared"), back);
    assert_eq!(probe.call("field", &[""]), "typed\nshared");
    assert_eq!(probe.call("attached", &[]), PNG);
    // Editing: edit's text untouched, share waits under it.
    probe.0.invoke_method(
        "edit".into(),
        &[5.into(), QString::from("sent words").into()],
    );
    assert_eq!(probe.pick(7, "chat", 3, "", "more"), back);
    assert_eq!(probe.call("field", &[""]), "sent words");
    probe.call("cancelEdit", &[]);
    assert_eq!(probe.call("field", &[""]), "typed\nshared\nmore");

    // Further down, under its contact's page: that page goes, words are not there twice (#601).
    assert_eq!(probe.pick(7, "chat,ContactPage.qml", 3, "", "last"), back);
    assert_eq!(probe.call("field", &[""]), "typed\nshared\nmore\nlast");

    // Photo just taken on bar: nowhere else, so back once the shared files are off it. One from
    // the gallery gives way.
    let photo = captures.join("photo-20261224-101500.jpg");
    std::fs::write(&photo, b"taken here").expect("write a capture");
    let photo_path = photo.to_string_lossy();
    for path in [&*photo_path, "/tmp/other.png", "/tmp/third.png"] {
        assert_eq!(probe.pick(7, "chat", 3, path, ""), back);
        assert_eq!(probe.call("attached", &[]), path);
    }
    probe.call("dropBar", &[]);
    assert_eq!(probe.call("attached", &[]), photo_path);
    assert!(photo.exists(), "the photo was deleted");
    probe.call("dropBar", &[]);
    assert_eq!(probe.call("attached", &[]), "");
    assert!(!photo.exists(), "a photo taken off the bar stayed");

    // Another chat, or same number in another profile: a page of its own.
    let own = "ChatListPage.qml,open chat,ConversationPage.qml ";
    assert!(probe.pick(7, "chat", 4, PNG, "").starts_with(own));
    assert!(probe.pick(8, "chat", 3, PNG, "").starts_with(own));
    // Its call over it: call page stays, closing it hangs up.
    assert!(probe
        .pick(7, "chat,CallPage.qml", 3, PNG, "")
        .starts_with("ChatListPage.qml,open chat,CallPage.qml,ConversationPage.qml "));
}
