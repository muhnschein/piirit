//! Contact page of somebody there is no 1:1 chat with (group member, who reacted): who they are
//! and Send message; nothing on a chat. Chat made by the button alone. Blocked from there: page
//! goes, not the chat under it.

#![allow(clippy::expect_used)]

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property string log: ''
        property QtObject pageStack: QtObject {
            property var open: [list, members, loader.item]
            property var currentPage: loader.item
            function completeAnimation() {}
            function push(page, properties) {
                var name = ('' + page).split('/').pop()
                log += name + ':' + properties.chatId + ':' + properties.chatName + '|'
                return name === 'BlockContactDialog.qml' ? dialog : null
            }
            function find(matches) {
                return open.slice().reverse().filter(function(page) { return matches(page) })[0]
            }
            function previousPage(page) { return open[open.indexOf(page) - 1] }
            function pop(page) { log += 'pop to ' + page.objectName + '|' }
        }
        QtObject { id: dialog; signal accepted() }
        // No chat of their own either: 0, as the contact page.
        QtObject { id: list; objectName: 'list'; property int chatId: 0 }
        QtObject { id: members; objectName: 'members'; property int chatId: 0 }
        Loader { id: loader; width: 540; height: 960 }
        function load(url, contactId) { return open(url, 0, contactId) }
        function open(url, chatId, contactId) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: 1, chatId: chatId, personId: contactId,
                                    chatName: 'from the row', status: PageStatus.Active })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                   ? findIn(node.contentItem, name) : null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            return item ? '' + item[property] : 'missing:' + name
        }
        /// Named ones that show, of those asked for.
        function showing(names) {
            return names.split(' ').filter(function(name) {
                var item = findIn(loader.item, name)
                return !item || item.visible
            }).join(' ')
        }
        function headings() {
            var out = []
            var walk = function(node) {
                for (var i = 0; node && node.children && i < node.children.length; i++) {
                    var one = node.children[i]
                    if (!one.visible) { continue }
                    if (['In this chat', 'Settings', 'Chats in common'].indexOf(one.text) >= 0) {
                        out.push(one.text)
                        // Stub's own label inside repeats it.
                        continue
                    }
                    walk(one)
                }
            }
            walk(loader.item)
            return out.join(', ')
        }
        function click(name) { findIn(loader.item, name).clicked(null) }
        function rename(contactId, name) {
            findIn(loader.item, 'chat').rename_contact(contactId, name)
        }
        function block() { dialog.accepted() }
        function said() { return log }
    }
";

const PARTS: &str = "messageButton callButtons doors notifications disappearing encryptionLabel \
                     statusLabel commonChatsRow encryptionInfo deleteChat blockContact \
                     shareContact editName";

/// Parts that show, once `name` is on the page and chats in common are in (or tries ran out).
fn shows(probe: &mut Probe, label: &'static str, name: &'static str) {
    probe.until(1, 20, move |qml, last| {
        let shown = call!(qml, "get", "nameLabel", "name");
        let ready = call!(qml, "get", "chat", "loaded") == "true"
            && call!(qml, "get", "commonChatsRow", "visible") == "true";
        if (shown != name || !ready) && !last {
            return false;
        }
        qml.record(
            label,
            format!(
                "{shown} | {} | {}",
                call!(qml, "showing", PARTS),
                call!(qml, "headings")
            ),
        );
        true
    });
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_contact_without_a_chat_has_a_page_and_no_chat_till_asked() {
    let mut probe = Probe::new("contact-without-chat")
        // Ada's chat 1 a channel: no 1:1 chat with her, nor member0 (1000), member1 (no key).
        .env("PIIRIT_FAKE_CHANNELS", "1")
        .env("PIIRIT_FAKE_CROWD", "2")
        .env("PIIRIT_FAKE_KEYLESS", "1001")
        .core()
        .stubs()
        .load(PROBE_QML)
        .start();
    let page = common::page_url("ContactPage.qml");

    probe.until(1, 30, |qml, _| common::ready(qml.core()));
    let url = page.clone();
    probe.after(0, move |qml| {
        qml.record("load", call!(qml, "load", url, 10));
        qml.record(
            "at-once",
            format!(
                "{} | {} | {}",
                call!(qml, "get", "nameLabel", "name"),
                call!(qml, "showing", PARTS),
                call!(qml, "get", "contactMenu", "visible")
            ),
        );
    });
    shows(&mut probe, "ada", "ada");
    probe.after(0, |qml| {
        call!(qml, "rename", 10, "Countess");
    });
    shows(&mut probe, "renamed", "Countess");
    probe.after(0, |qml| {
        call!(qml, "click", "blockContact");
        call!(qml, "block");
    });
    probe.until(1, 20, |qml, last| {
        let said = call!(qml, "said");
        if !said.contains("pop") && !last {
            return false;
        }
        qml.record("blocked", said);
        true
    });
    let url = page.clone();
    probe.after(0, move |qml| {
        call!(qml, "load", url, 10);
    });
    shows(&mut probe, "blocked-again", "Countess");
    // Chat 3, archived: hers too.
    let url = page.clone();
    probe.after(0, move |qml| {
        call!(qml, "open", url, 3, 0);
    });
    shows(&mut probe, "blocked-with-chat", "Countess");

    let url = page.clone();
    probe.after(0, move |qml| {
        call!(qml, "load", url, 1001);
    });
    shows(&mut probe, "keyless", "member1");
    probe.after(0, move |qml| {
        call!(qml, "load", page, 1000);
    });
    shows(&mut probe, "other", "member0");
    probe.after(0, |qml| {
        call!(qml, "click", "messageButton");
    });
    probe.until(1, 20, |qml, last| {
        let said = call!(qml, "said");
        if !said.contains("Conversation") && !last {
            return false;
        }
        qml.record("sent", said);
        true
    });
    probe.run();

    let steps = format!("{:?}", probe.steps());
    let value = |label: &str| probe.value(label);
    assert_eq!(value("load"), "ok", "{steps}");
    assert_eq!(
        value("at-once"),
        "from the row |  | false",
        "before core answered: no name, or more claimed than known. {steps}"
    );
    let everything = "messageButton encryptionLabel statusLabel commonChatsRow encryptionInfo \
                      blockContact shareContact editName | Chats in common";
    assert_eq!(value("ada"), format!("ada | {everything}"), "{steps}");
    assert_eq!(
        value("renamed"),
        format!("Countess | {everything}"),
        "{steps}"
    );
    assert_eq!(
        value("blocked"),
        "BlockContactDialog.qml:undefined:undefined|pop to members|",
        "{steps}"
    );
    assert_eq!(
        value("blocked-again"),
        format!(
            "Countess | {}",
            everything
                .replace("messageButton ", "")
                .replace(" blockContact", "")
        ),
        "blocked already: nothing to block, no chat to make. {steps}"
    );
    assert_eq!(
        value("blocked-with-chat"),
        "Countess | callButtons doors notifications disappearing encryptionLabel statusLabel \
         commonChatsRow encryptionInfo deleteChat shareContact editName | In this chat, Settings, \
         Chats in common",
        "{steps}"
    );
    assert_eq!(
        value("keyless"),
        "member1 | commonChatsRow encryptionInfo blockContact editName | Chats in \
         common",
        "{steps}"
    );
    assert_eq!(
        value("sent"),
        "BlockContactDialog.qml:undefined:undefined|pop to members|ConversationPage.qml:501:member0|",
        "{steps}"
    );
    let made: Vec<String> = probe
        .calls()
        .iter()
        .filter(|(method, _)| method == "create_chat_by_contact_id")
        .map(|(_, params)| params.to_string())
        .collect();
    assert_eq!(made, ["[1,1000]"], "a chat was made unasked. {steps}");
}
