//! Old classic-email chats, stubs since core 2.71 (migration 171): 1:1 with keyless address,
//! group nobody is in. Pages claim no encryption there, share no keyless card, offer no delete
//! for everyone (core refuses it for unencrypted messages). Encrypted chats: `qml_group_page`,
//! `qml_contact_page`.

// Qt harness: see qml_chat_list.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    // `qt_method!` params match dispatcher: piirit-shim/src/lib.rs.
    clippy::needless_pass_by_value
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Silica `pageStack`, recorded: page pushed, and its delete-for-everyone gate if it has one.
#[derive(QObject, Default)]
struct PageStackProbe {
    base: qt_base_class!(trait QObject),
    log: qt_property!(QString; NOTIFY log_changed),
    log_changed: qt_signal!(),
    push: qt_method!(fn(&mut self, page: QString, properties: QVariantMap) -> QVariant),
}

impl PageStackProbe {
    fn push(&mut self, page: QString, properties: QVariantMap) -> QVariant {
        let page = page.to_string();
        let name = page.rsplit('/').next().unwrap_or(&page);
        let everyone = bool::from_qvariant(
            properties.value(QString::from("canDeleteForEveryone"), QVariant::default()),
        )
        .map(|gate| format!("(everyone={gate})"))
        .unwrap_or_default();
        let current = self.log.to_string();
        self.log = format!("{current}push:{name}{everyone}|").into();
        self.log_changed();
        QVariant::default()
    }
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader }
        function load(url, properties) {
            loader.setSource('', {})
            loader.setSource(url, properties)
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
        function clickIn(rowName, itemName) {
            var row = findIn(loader.item, rowName)
            if (!row) { return 'missing:' + rowName }
            var item = findIn(row.menu, itemName)
            if (!item) { return 'missing:' + itemName }
            row.menu.tap(item)
            return 'ok'
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn old_classic_email_chats_claim_no_encryption_and_offer_nothing_core_refuses() {
    let temp =
        std::env::temp_dir().join(format!("piirit-unencrypted-chats-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        // Stubs: chat 1 Ada's 1:1, chat 2 the group, chat 4 (below).
        std::env::set_var("PIIRIT_FAKE_UNENCRYPTED", "1,2,4");
        // File 12, video 15: sent from here.
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_FAKE_OWN_MESSAGES", "12,15");
        // Chat 3: 1:1 request, takes nothing either, but has a key. Chat 4: old classic-email
        // request, never accepted: keyless.
        std::env::set_var("PIIRIT_FAKE_REQUESTS", "3,4");
        // Chat 5: device messages, takes nothing, no key needed.
        std::env::set_var("PIIRIT_FAKE_DEVICE_CHATS", "5");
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
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let stack_ptr = std::ptr::addr_of!(stack_box);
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
    macro_rules! opened {
        () => {{
            let log = (*stack_ptr).pinned().borrow().log.to_string();
            (*stack_ptr).pinned().borrow_mut().log = QString::default();
            log
        }};
    }

    let mut plan = common::Plan::default();
    let group = common::page_url("GroupPage.qml");
    let contact = common::page_url("ContactPage.qml");
    let media = common::page_url("ChatMediaPage.qml");
    let chat_props = |chat: i32| {
        let mut map = QVariantMap::default();
        map.insert("accountId".into(), 1.into());
        map.insert("chatId".into(), chat.into());
        map.insert("chatName".into(), QString::from("from the list").into());
        map
    };

    let url = group;
    plan.after(1, move || unsafe {
        record!(
            "group-load",
            call!("load", QString::from(url.clone()), chat_props(2))
        );
    });
    plan.after(2, move || unsafe {
        record!("group-loaded", get!("chat", "loaded"));
        record!("group-stub", get!("chat", "keyless"));
        record!("group-info", get!("encryptionInfo", "visible"));
        record!("group-label", get!("encryptionLabel", "visible"));
        call!("click", QString::from("galleryRow"));
        record!("group-media", opened!());
    });

    let url = contact.clone();
    plan.after(1, move || unsafe {
        record!(
            "contact-load",
            call!("load", QString::from(url.clone()), chat_props(1))
        );
    });
    plan.after(2, move || unsafe {
        record!("contact-loaded", get!("chat", "loaded"));
        record!("contact-stub", get!("chat", "keyless"));
        record!("contact-label", get!("encryptionLabel", "visible"));
        // Core's own words there say "No encryption": kept.
        record!("contact-info", get!("encryptionInfo", "visible"));
        record!("contact-share", get!("shareContact", "visible"));
        call!("click", QString::from("filesRow"));
        record!("contact-media", opened!());
    });

    let url = contact.clone();
    plan.after(1, move || unsafe {
        call!("load", QString::from(url.clone()), chat_props(3));
    });
    plan.after(2, move || unsafe {
        record!("request-writable", get!("chat", "can_send"));
        record!("request-stub", get!("chat", "keyless"));
        record!("request-label", get!("encryptionLabel", "visible"));
        opened!();
    });
    let url = contact.clone();
    plan.after(1, move || unsafe {
        call!("load", QString::from(url.clone()), chat_props(4));
    });
    plan.after(2, move || unsafe {
        record!("old-request-keyless", get!("chat", "keyless"));
        record!("old-request-label", get!("encryptionLabel", "visible"));
        record!("old-request-share", get!("shareContact", "visible"));
        opened!();
    });
    let url = contact;
    plan.after(1, move || unsafe {
        call!("load", QString::from(url.clone()), chat_props(5));
    });
    plan.after(2, move || unsafe {
        record!("device-writable", get!("chat", "can_send"));
        record!("device-keyless", get!("chat", "keyless"));
        opened!();
    });

    // Own file row, own video tile, delete: for everyone only where chat takes messages.
    for (label, kind, row, can) in [
        ("media-stub", "files", "mediaRow12", false),
        ("media-writable", "files", "mediaRow12", true),
        ("tile-stub", "gallery", "mediaTile15", false),
        ("tile-writable", "gallery", "mediaTile15", true),
    ] {
        let url = media.clone();
        plan.after(1, move || unsafe {
            let mut props = QVariantMap::default();
            props.insert("accountId".into(), 1.into());
            props.insert("chatId".into(), 2.into());
            props.insert("kind".into(), QString::from(kind).into());
            props.insert("canDeleteForEveryone".into(), can.into());
            call!("load", QString::from(url.clone()), props);
            opened!();
        });
        plan.after(2, move || unsafe {
            call!("clickIn", QString::from(row), QString::from("deleteItem"));
            record!(label, opened!());
        });
    }

    plan.after(1, move || unsafe {
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.as_str())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");
    for (label, expected, complaint) in [
        ("group-load", "ok", "the group page did not load"),
        ("group-loaded", "true", "the group never loaded"),
        (
            "group-stub",
            "true",
            "a group nobody is in is not taken for an old stub",
        ),
        (
            "group-info",
            "false",
            "the old group offers encryption info, where core claims encryption for it",
        ),
        (
            "group-label",
            "false",
            "the old group says it is end-to-end encrypted",
        ),
        (
            "group-media",
            "push:ChatMediaPage.qml(everyone=false)|",
            "the old group's media page offers delete for everyone",
        ),
        ("contact-load", "ok", "the contact page did not load"),
        ("contact-loaded", "true", "the contact chat never loaded"),
        (
            "contact-stub",
            "true",
            "a 1:1 that takes nothing, not a request, is not taken for keyless",
        ),
        (
            "contact-label",
            "false",
            "the keyless contact is said to be end-to-end encrypted",
        ),
        (
            "contact-info",
            "true",
            "core's encryption info, which says there is none, is gone",
        ),
        (
            "contact-share",
            "false",
            "Share sends a card without a key, which nobody can write to",
        ),
        (
            "contact-media",
            "push:ChatMediaPage.qml(everyone=false)|",
            "the keyless chat's media page offers delete for everyone",
        ),
        (
            "request-writable",
            "false",
            "a contact request takes messages, so the next two prove nothing",
        ),
        (
            "request-stub",
            "false",
            "a contact request, keyed but not accepted, is taken for keyless",
        ),
        (
            "request-label",
            "true",
            "a contact request hides that it is end-to-end encrypted",
        ),
        (
            "old-request-keyless",
            "true",
            "an old request from a keyless address is taken for keyed",
        ),
        (
            "old-request-label",
            "false",
            "an old keyless request says it is end-to-end encrypted",
        ),
        (
            "old-request-share",
            "false",
            "an old keyless request offers Share, a card without a key",
        ),
        ("device-writable", "false", "the device chat takes messages"),
        (
            "device-keyless",
            "false",
            "the device chat is taken for a keyless one",
        ),
        (
            "media-stub",
            "push:DeleteMessageDialog.qml(everyone=false)|",
            "an own message in a chat that takes none is offered delete for everyone",
        ),
        (
            "media-writable",
            "push:DeleteMessageDialog.qml(everyone=true)|",
            "an own message in a writable chat is not offered delete for everyone",
        ),
        (
            "tile-stub",
            "push:DeleteMessageDialog.qml(everyone=false)|",
            "an own video in a chat that takes none is offered delete for everyone",
        ),
        (
            "tile-writable",
            "push:DeleteMessageDialog.qml(everyone=true)|",
            "an own video in a writable chat is not offered delete for everyone",
        ),
    ] {
        assert_eq!(value(label), expected, "{complaint}. {context}");
    }
}
