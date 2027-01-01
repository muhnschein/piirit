//! Received contact card tapped, in conversation and in chat's Files list: reader asked by name,
//! nothing kept before yes; then core imports card, chat opens over page tapped on (open further
//! down: back to it). Without yes: nothing. Card without key (core before 2.73 took such for a
//! contact): page says so (#599).

use serde_json::{json, Value};

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        // Silica's `pageStack`: dialog made for real, else push recorded.
        property QtObject pageStack: QtObject {
            property string log: ''
            function push(page, properties) {
                var name = ('' + page).split('/').pop()
                if (name === 'InviteDialog.qml') {
                    dialog.setSource(page, properties)
                    log += 'ask:' + findIn(dialog.item, 'inviteQuestion').name + '|'
                    return dialog.item
                }
                log += name + '(account=' + properties.accountId
                       + ',opened=' + (properties.chatId > 0)
                       + ',name=' + properties.chatName + ')|'
                lastChat = properties.chatId
                return null
            }
            // Under page: every chat as contact page and as profile `openIn`'s conversation.
            function find(wanted) {
                var busy = { holdsChat: true, accountId: 1, chatId: 2, pausesQuickActions: true }
                if (recording && wanted(busy)) { return busy }
                for (var chat = 1; chat < 600; chat++) {
                    var pages = [{ accountId: 1, chatId: chat },
                                 { holdsChat: true, accountId: openIn, chatId: chat }]
                    for (var i = 0; i < pages.length; i++) {
                        if (wanted(pages[i])) { return pages[i] }
                    }
                }
                return null
            }
            function pop(page, operation) {
                // Fake core numbers each new chat one up.
                log += 'back(conversation=' + (page.holdsChat === true)
                       + ',same=' + (page.chatId === lastChat + 1)
                       + ',slides=' + (operation !== PageStackAction.Immediate) + ')|'
            }
            function pushAttached(page, properties) { return null }
            function nextPage(page) { return null }
            function previousPage(page) { return null }
        }
        property int lastChat: 0
        property int openIn: 2
        property bool recording: false
        function openBelow(account, above) { openIn = account; recording = above }
        function pushed() { var was = pageStack.log; pageStack.log = ''; return was }
        Loader { id: loader; width: 540; height: 960 }
        Loader { id: dialog; width: 540; height: 960 }
        function load(url, properties) {
            loader.setSource(url, JSON.parse(properties))
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function findIn(node, name, messageId) {
            if (!node) { return null }
            if (node.objectName === name
                    && (messageId === undefined || node.messageId === messageId)) {
                return node
            }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name, messageId)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                    ? findIn(node.contentItem, name, messageId) : null
        }
        function bubble(messageId) { return findIn(loader.item, 'messageDelegate', messageId) }
        function row(messageId) { return findIn(loader.item, 'mediaRow' + messageId) }
        function shown(messageId) {
            var media = row(messageId)
            return '' + (bubble(messageId) !== null || (media !== null && media.fileUrl != ''))
        }
        function tap(messageId) {
            if (bubble(messageId)) { bubble(messageId).tapped(0, 0) } else { row(messageId).clicked() }
        }
        // Page under dialog, until `back`.
        function accept() {
            loader.item.status = PageStatus.Inactive
            dialog.item.accepted()
        }
        function back() { loader.item.status = PageStatus.Active }
        function failure() { return loader.item.errorMessage }
    }
";

const PAGES: [(&str, &str, &str); 2] = [
    (
        "chat",
        "ConversationPage.qml",
        r#"{"accountId": 1, "chatId": 2, "chatName": "group"}"#,
    ),
    (
        "files",
        "ChatMediaPage.qml",
        r#"{"accountId": 1, "chatId": 2, "kind": "files"}"#,
    ),
];

#[test]
fn a_received_contact_card_opens_a_chat_with_its_contact() {
    let probe = Probe::new("contact-card");
    let cards = probe.temp().to_path_buf();
    let card =
        |key: &str| format!("BEGIN:VCARD\r\nEMAIL:bob@example.org\r\nFN:Bob\r\n{key}END:VCARD\r\n");
    std::fs::write(cards.join("card-20.vcf"), card("KEY:data:abc\r\n")).expect("write card");
    std::fs::write(cards.join("card-21.vcf"), card("")).expect("write card");
    let mut probe = probe
        .env("PIIRIT_FAKE_CARDS", &cards)
        .core()
        .stubs()
        .load(PROBE_QML)
        .start();
    let tree = common::qml_tree_without_enter_key();

    for (label, page, properties) in PAGES {
        let url = common::page_url_in(&tree, page);
        let key = move |step: &str| format!("{label}-{step}");
        probe.after(1, move |qml| {
            qml.record(&key("load"), call!(qml, "load", url.as_str(), properties));
        });
        // Card without key first: its failure is gone by next tap in chat.
        for message in [21, 20] {
            probe.until(1, 30, move |qml, last| {
                last || call!(qml, "shown", message) == "true"
            });
            // Asked, and left at that; asked again.
            probe.after(0, move |qml| {
                call!(qml, "tap", message);
                qml.record(&key(&format!("asked{message}")), call!(qml, "pushed"));
                if message == 20 {
                    call!(qml, "tap", message);
                    call!(qml, "pushed");
                }
            });
            probe.after(1, move |qml| {
                call!(qml, "accept");
            });
            probe.after(1, move |qml| {
                // Dialog still leaving: Silica would drop push.
                qml.record(&key(&format!("under{message}")), call!(qml, "pushed"));
                call!(qml, "back");
                qml.record(&key(&format!("opened{message}")), call!(qml, "pushed"));
                qml.record(&key(&format!("failure{message}")), call!(qml, "failure"));
            });
        }
        // Chat open further down: back to it, no second page with a draft of its own. Page with
        // voice recording in between must stay.
        for recording in [false, true] {
            probe.after(0, move |qml| {
                call!(qml, "openBelow", 1, recording);
                call!(qml, "tap", 20);
                call!(qml, "pushed");
            });
            probe.after(1, |qml| {
                call!(qml, "accept");
            });
            probe.after(1, move |qml| {
                let step = if recording { "recording" } else { "open" };
                qml.record(&key(&format!("under-{step}")), call!(qml, "pushed"));
                call!(qml, "back");
                qml.record(&key(step), call!(qml, "pushed"));
                call!(qml, "openBelow", 2, false);
            });
        }
    }
    probe.run();

    let context = format!("steps: {:?}", probe.steps());
    for (label, _, _) in PAGES {
        let value = |step: &str| probe.value(&format!("{label}-{step}"));
        assert_eq!(value("load"), "ok", "{context}");
        for message in [20, 21] {
            assert_eq!(
                value(&format!("asked{message}")),
                "ask:Chat with Bob?|",
                "a tap on a contact card did not ask. {context}"
            );
            assert_eq!(value(&format!("under{message}")), "", "{context}");
        }
        assert_eq!(
            value("opened20"),
            "ConversationPage.qml(account=1,opened=true,name=Bob)|",
            "the contact's chat did not open. {context}"
        );
        assert_eq!(
            (value("under-open").as_str(), value("open").as_str()),
            ("", "back(conversation=true,same=true,slides=true)|"),
            "a chat open further down was not returned to. {context}"
        );
        assert_eq!(
            (value("under-recording"), value("recording")),
            (String::new(), value("opened20")),
            "a page with a voice recording was closed. {context}"
        );
        assert_eq!(
            (value("opened21").as_str(), value("failure21").as_str()),
            ("", "card without key"),
            "a card without key opened a chat, or nobody said why not. {context}"
        );
    }
    assert_eq!(
        probe.value("chat-failure20"),
        "",
        "an old failure stayed. {context}"
    );
    // Same contact both times, and only after yes.
    let asked: Vec<(String, Value)> = probe
        .calls()
        .into_iter()
        .filter(|(method, _)| method == "import_vcard" || method == "create_chat_by_contact_id")
        .collect();
    let import = |message: u32| {
        let path = cards.join(format!("card-{message}.vcf"));
        ("import_vcard".to_owned(), json!([1, path]))
    };
    let chat = || ("create_chat_by_contact_id".to_owned(), json!([1, 77]));
    let once = [
        import(21),
        import(20),
        chat(),
        import(20),
        chat(),
        import(20),
        chat(),
    ];
    assert_eq!(asked, [once.clone(), once].concat(), "{context}");
}
