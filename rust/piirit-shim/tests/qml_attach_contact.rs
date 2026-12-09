//! Sending a contact, from where it starts: attach tray's Contact, the picker it opens, and
//! Share on a contact's page.
//!
//! Tray only asks. Picker: tap makes the card, reports its file, leaves. Contact page: chat is
//! picked first, card made after (backing out of picker leaves no file); a contact without key
//! goes as its address in the field, as reference clients. Core side: `send_contact.rs`.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::{json, Value};

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property QtObject pageStack: QtObject {
            property string log: ''
            function name(page) { return ('' + page).split('/').pop() }
            function push(page, properties) {
                log += 'push:' + name(page) + ':' + JSON.stringify(properties) + '|'
                return name(page) === 'ChatPickerPage.qml' ? probe.chatPicker : null
            }
            function replace(page, properties) {
                log += 'replace:' + name(page) + ':' + JSON.stringify(properties) + '|'
            }
            function pop() { log += 'pop|' }
        }
        property QtObject chatPicker: QtObject { signal chatPicked(int chatId, string chatName) }
        // Chat list of another profile: not the one to land on.
        property QtObject appWindow: QtObject {
            property var chatList: null
        }
        property QtObject otherList: QtObject {
            property int accountId: 1
            property string log: ''
            function openChatAbove(chatId, chatName, file, text) {
                log += 'above:' + chatId + ':' + chatName + ':' + file + ':' + text + '|'
            }
        }
        property string asked: ''
        property string pickedPath: ''
        Loader { id: loader }
        function load(url, properties) {
            loader.source = ''
            loader.setSource(url, JSON.parse(properties))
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
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            return null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + property.split('.').reduce(function(at, key) { return at[key] }, item)
        }
        function own(property) { return '' + loader.item[property] }
        function set(property, value) { loader.item[property] = value; return 'ok' }
        function tap(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        function watchTray() {
            loader.item.contactRequested.connect(function () { asked += 'contact;' })
            return 'ok'
        }
        function watchPicker() {
            loader.item.picked.connect(function (path) { pickedPath = path })
            return 'ok'
        }
        function askedSoFar() { return asked }
        function picked() { return pickedPath }
        function pickChat(chatId, chatName) { chatPicker.chatPicked(chatId, chatName); return 'ok' }
        function useList() { appWindow.chatList = otherList; return 'ok' }
        function listLog() { var was = otherList.log; otherList.log = ''; return was }
        function stackLog() { var was = pageStack.log; pageStack.log = ''; return was }
    }
";

/// What the page stack was asked, with the card's path (it carries the time) cut to its shape.
fn shape(log: &str, captures: &std::path::Path) -> String {
    let dir = format!("{}/contact-", captures.display());
    let mut out = String::new();
    let mut rest = log;
    while let Some(at) = rest.find(&dir) {
        out.push_str(&rest[..at]);
        out.push_str("<card>");
        let after = &rest[at + dir.len()..];
        rest = after.find(".vcf").map_or("", |end| &after[end + 4..]);
    }
    out.push_str(rest);
    out
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_contact_is_attached_from_the_tray_and_shared_from_its_page() {
    let temp = std::env::temp_dir().join(format!("piirit-attach-contact-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let captures = temp.join("cache/piirit/piirit/captures");

    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    }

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
    let steps = common::Steps::default();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            QString::from_qvariant((*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            ))
            .unwrap_or_default()
        }};
    }
    macro_rules! text {
        ($value:expr) => {
            QString::from($value)
        };
    }

    let mut plan = common::Plan::default();

    // Tray.
    let recorded = steps.clone();
    plan.after(1, move || unsafe {
        let tray = text!(common::component_url("AttachButton.qml"));
        common::record(&recorded, "tray-load", call!("load", tray, text!("{}")));
        call!("watchTray");
        call!("set", text!("open"), true);
    });
    // Tick later: tray fades in (see qml_components.rs).
    let recorded = steps.clone();
    plan.after(1, move || unsafe {
        common::record(
            &recorded,
            "tray-entry",
            format!(
                "{} {}",
                call!("get", text!("attachContact"), text!("visible")),
                call!("get", text!("attachContact"), text!("icon.source"))
            )
            .into(),
        );
        call!("tap", text!("attachContact"));
        common::record(&recorded, "tray-asked", call!("askedSoFar"));
        common::record(&recorded, "tray-closed", call!("own", text!("open")));

        // Picker.
        let page = text!(common::page_url("AttachContactPage.qml"));
        common::record(
            &recorded,
            "picker-load",
            call!("load", page, text!(r#"{"accountId": 1}"#)),
        );
        call!("watchPicker");
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        common::record(
            &recorded,
            "picker-rows",
            call!("get", text!("contacts"), text!("count")),
        );
        // First row: Ada, contact 10.
        common::record(&recorded, "picker-tap", call!("tap", text!("contactRow")));
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        common::record(&recorded, "picker-picked", call!("picked"));
        common::record(&recorded, "picker-stack", call!("stackLog"));

        // Contact page of chat 1 (Ada).
        let page = text!(common::page_url("ContactPage.qml"));
        common::record(
            &recorded,
            "page-load",
            call!(
                "load",
                page,
                text!(r#"{"accountId": 1, "chatId": 1, "chatName": "from the list"}"#)
            ),
        );
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        common::record(
            &recorded,
            "share-entry",
            format!(
                "{} {}",
                call!("get", text!("shareContact"), text!("visible")),
                call!("get", text!("shareContact"), text!("text"))
            )
            .into(),
        );
        call!("tap", text!("shareContact"));
        common::record(&recorded, "share-picker", call!("stackLog"));
        call!("pickChat", 5, text!("chat 5"));
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        common::record(&recorded, "share-lands", call!("stackLog"));
        // With the profile's chat list at hand: through it.
        call!("useList");
        call!("pickChat", 6, text!("chat 6"));
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        common::record(&recorded, "share-via-list", call!("listLog"));
        common::record(&recorded, "share-not-stack", call!("stackLog"));
        // No key: no card, their address as text.
        call!("set", text!("isKeyContact"), false);
        call!("pickChat", 7, text!("chat 7"));
    });
    let recorded = steps.clone();
    plan.after(2, move || unsafe {
        common::record(&recorded, "share-address", call!("listLog"));
        common::record(&recorded, "page-error", call!("own", text!("errorMessage")));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let steps = steps.borrow();
    let value = |label: &str| common::value_of(&steps, label);
    let context = format!("steps: {steps:?}");

    assert_eq!(value("tray-load"), "ok", "the tray did not load. {context}");
    assert_eq!(
        value("tray-entry"),
        "true image://theme/icon-m-contact",
        "the open tray does not offer a contact, under the system's contact icon. {context}"
    );
    assert_eq!(
        (value("tray-asked"), value("tray-closed")),
        ("contact;", "false"),
        "the contact entry does not ask for a contact once and put the tray away. {context}"
    );

    assert_eq!(
        value("picker-load"),
        "ok",
        "the contact picker did not load. {context}"
    );
    assert_eq!(
        value("picker-rows"),
        "2",
        "the picker does not list the profile's contacts. {context}"
    );
    assert_eq!(
        value("picker-tap"),
        "ok",
        "the picker has no contact to tap. {context}"
    );
    assert_eq!(
        shape(value("picker-picked"), &captures),
        "<card>",
        "tapping a contact did not report its card file. {context}"
    );
    assert_eq!(
        value("picker-stack"),
        "pop|",
        "the picker did not leave once the contact was picked. {context}"
    );

    assert_eq!(
        value("page-load"),
        "ok",
        "the contact page did not load. {context}"
    );
    assert_eq!(
        value("share-entry"),
        "true Share",
        "the contact page's pulley does not offer to share the contact. {context}"
    );
    assert_eq!(
        value("share-picker"),
        r#"push:ChatPickerPage.qml:{"accountId":1,"closeOnPick":false,"title":"Send to","emptyText":"No chats yet"}|"#,
        "Share does not ask which chat, on a picker that stays until the chat opens. {context}"
    );
    assert_eq!(
        shape(value("share-lands"), &captures),
        r#"replace:ConversationPage.qml:{"accountId":1,"chatId":5,"chatName":"chat 5","sharedFile":"<card>","sharedText":""}|"#,
        "the picked chat does not open in the picker's place with the card on its bar. {context}"
    );
    assert_eq!(
        (
            shape(value("share-via-list"), &captures).as_str(),
            value("share-not-stack")
        ),
        ("above:6:chat 6:<card>:|", ""),
        "with the chat list at hand the chat must open through it (it tracks the open chat for \
         notifications). {context}"
    );
    assert_eq!(
        value("share-address"),
        "above:7:chat 7::ada@example.org|",
        "a contact without key is not shared as its address. {context}"
    );
    assert_eq!(
        value("page-error"),
        "",
        "sharing reported an error. {context}"
    );

    // One card per share that needs one: picker's, two from the page; none for the address.
    let asked: Vec<Value> = common::calls(&journal)
        .iter()
        .filter(|(name, _)| name == "make_vcard")
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(
        asked,
        vec![json!([1, [10]]), json!([1, [10]]), json!([1, [10]])],
        "the core was not asked for Ada's card once per card sent. {context}"
    );
}
