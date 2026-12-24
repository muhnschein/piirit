//! Message link whose label is not its address asks first, showing address (#401), as does
//! one with `user:password@` (#463); other plain link opens at once. Bubble and message page
//! both; dialog opens address on accept.
//!
//! Opening reads back from Qt's own log: offscreen platform opens nothing, says what it was asked.

// Qt harness: see qml_voice.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use std::sync::Mutex;

use piirit_shim::DeltaChatCore;
use qmetaobject::log::{install_message_handler, QMessageLogContext, QtMsgType};
use qmetaobject::*;

mod common;

/// Qt's messages while test runs.
static QT_MESSAGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

extern "C" fn keep_message(_: QtMsgType, _: &QMessageLogContext, message: &QString) {
    if let Ok(mut messages) = QT_MESSAGES.lock() {
        messages.push(message.to_string());
    }
}

/// Addresses Qt was asked to open so far.
fn opened() -> Vec<String> {
    QT_MESSAGES
        .lock()
        .map(|messages| {
            messages
                .iter()
                .filter_map(|line| line.split("openUrl() for '").nth(1))
                .filter_map(|rest| rest.split('\'').next())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        width: 540
        height: 900
        // Silica's `pageStack`, recorded not performed.
        property QtObject pageStack: QtObject {
            property string log: ''
            function push(page, properties) {
                log += ('' + page).split('/').pop() + '(' + properties.url + ')|'
                return null
            }
        }
        function pushed() { var was = pageStack.log; pageStack.log = ''; return was }
        Loader { id: loader; width: 540; height: 900 }
        function load(url, properties) {
            loader.setSource('', {})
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
            return item ? '' + item[property] : 'missing:' + name
        }
        // Tap on link in label, as Qt reports it.
        function tapLink(name, link) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.linkActivated(link)
            return 'ok'
        }
        function accept() { loader.item.accepted(); return 'ok' }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_labelled_link_shows_its_address_before_it_opens() {
    let temp = common::temp_tree("open-link");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    install_message_handler(Some(keep_message));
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
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);
    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method($name.into(), &[$(QVariant::from($arg)),*]);
            QString::from_qvariant(result).map(|value| value.to_string()).unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }
    let asked = "piirit-ask:https://evil.example/login";
    let direct = "https://example.org/a";
    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        // Bubble.
        record!(
            "bubble",
            call!(
                "load",
                QString::from(common::component_url("MessageDelegate.qml")),
                QString::from(r#"{"width": 540, "messageText": "x"}"#)
            )
        );
        record!(
            "bubble-asked",
            call!(
                "tapLink",
                QString::from("messageLabel"),
                QString::from(asked)
            )
        );
        record!("bubble-asked-push", call!("pushed"));
        record!(
            "bubble-plain",
            call!(
                "tapLink",
                QString::from("messageLabel"),
                QString::from(direct)
            )
        );
        record!("bubble-plain-push", call!("pushed"));
        record!("bubble-opened", opened().join(","));
        // Message page.
        record!(
            "page",
            call!(
                "load",
                QString::from(common::page_url("MessagePage.qml")),
                QString::from(r#"{"accountId": 1, "messageId": 11, "senderName": "Ada"}"#)
            )
        );
        record!(
            "page-asked",
            call!("tapLink", QString::from("bodyLabel"), QString::from(asked))
        );
        record!("page-asked-push", call!("pushed"));
        record!(
            "page-plain",
            call!("tapLink", QString::from("bodyLabel"), QString::from(direct))
        );
        record!("page-plain-push", call!("pushed"));
        record!("page-opened", opened().join(","));
        // Dialog: real address shown, opened on accept only.
        record!(
            "dialog",
            call!(
                "load",
                QString::from(common::page_url("OpenLinkDialog.qml")),
                QString::from(r#"{"url": "https://evil.example/login"}"#)
            )
        );
        record!(
            "dialog-address",
            call!(
                "get",
                QString::from("openLinkAddress"),
                QString::from("text")
            )
        );
        record!(
            "dialog-address-format",
            call!(
                "get",
                QString::from("openLinkAddress"),
                QString::from("textFormat")
            )
        );
        record!(
            "dialog-question",
            call!(
                "get",
                QString::from("openLinkQuestion"),
                QString::from("text")
            )
        );
        record!("dialog-unopened", opened().join(","));
        record!("dialog-accept", call!("accept"));
        record!("dialog-opened", opened().join(","));
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");
    for page in ["bubble", "page", "dialog"] {
        assert_eq!(value(page), "ok", "{page} did not load. {context}");
    }
    assert_eq!(
        (value("bubble-asked-push"), value("page-asked-push")),
        (
            "OpenLinkDialog.qml(https://evil.example/login)|".to_string(),
            "OpenLinkDialog.qml(https://evil.example/login)|".to_string()
        ),
        "a labelled link did not ask first with its real address. {context}"
    );
    assert_eq!(
        (
            value("bubble-plain-push"),
            value("bubble-opened"),
            value("page-plain-push"),
            value("page-opened")
        ),
        (
            String::new(),
            direct.to_string(),
            String::new(),
            format!("{direct},{direct}")
        ),
        "a plain link did not open at once, or a labelled one opened without asking. {context}"
    );
    assert_eq!(
        (
            value("dialog-address"),
            value("dialog-address-format"),
            value("dialog-question")
        ),
        (
            "https://evil.example/login".to_string(),
            // Text.PlainText.
            "0".to_string(),
            "Do you want to open this link?".to_string()
        ),
        "the dialog does not show the real address as plain text. {context}"
    );
    assert_eq!(
        (value("dialog-unopened"), value("dialog-opened")),
        (
            format!("{direct},{direct}"),
            format!("{direct},{direct},https://evil.example/login")
        ),
        "the dialog opened the address before it was accepted, or not on accept. {context}"
    );
}

/// Sent messages drawn as bubble draws them; each one link only, so its first char is link.
const LINKS_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        ChatMessages { id: chat; account_id: 1; chat_id: 1 }
        Column {
            Repeater {
                id: rows
                model: chat.rows
                Text {
                    property string sent: model.text
                    width: 4000
                    textFormat: Text.StyledText
                    text: model.styled_text
                }
            }
        }
        function send(text) { chat.send(text); return 'ok' }
        // Link Qt hands to `onLinkActivated` for tap on first char of sent text.
        function tapped(text) {
            for (var i = 0; i < rows.count; i++) {
                var row = rows.itemAt(i)
                if (row && row.sent === text) { return row.linkAt(2, row.height / 2) }
            }
            return 'missing'
        }
    }
";

#[test]
fn qt_takes_the_address_the_message_gave_and_no_other() {
    let temp = common::temp_tree("open-link-qt");
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(LINKS_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    // (sent, link Qt must hand over).
    let cases: [(&str, &str); 6] = [
        // Quote used to end href; message's own second href won, unmarked (#401).
        (
            "[https://bank.example/](https://bank.example/'href='https://evil.example/)",
            "piirit-ask:https://bank.example/%27href=%27https://evil.example/",
        ),
        (
            "[x](https://a.example/\"href=\"https://evil.example/)",
            "piirit-ask:https://a.example/%22href=%22https://evil.example/",
        ),
        // Qt reads href raw: `&amp;` would reach browser as is.
        ("https://x.example/?a=1&b=2", "https://x.example/?a=1&b=2"),
        (
            "[x](https://x.example/?a=1&b=2)",
            "piirit-ask:https://x.example/?a=1&b=2",
        ),
        (
            "[https://x.example/a](https://x.example/a)",
            "https://x.example/a",
        ),
        // Plain, host after userinfo (#463).
        (
            "https://bank.example:a@evil.example/",
            "piirit-ask:https://bank.example:a@evil.example/",
        ),
    ];
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let tapped: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    let mut plan = common::Plan::default();
    // One at a time: model takes no send while one is out.
    for (sent, _) in cases {
        plan.after(1, move || unsafe {
            (*engine_ptr).invoke_method("send".into(), &[QVariant::from(QString::from(sent))]);
        });
    }
    let seen = tapped.clone();
    plan.until(1, 30, move |last| unsafe {
        let links: Vec<String> = cases
            .iter()
            .map(|(sent, _)| {
                let result = (*engine_ptr)
                    .invoke_method("tapped".into(), &[QVariant::from(QString::from(*sent))]);
                QString::from_qvariant(result)
                    .map(|value| value.to_string())
                    .unwrap_or_default()
            })
            .collect();
        let done = !links.iter().any(|link| link == "missing");
        if done || last {
            *seen.borrow_mut() = links;
            (*engine_ptr).quit();
        }
        done
    });
    plan.run();
    engine.exec();

    let want: Vec<String> = cases.iter().map(|(_, link)| (*link).to_string()).collect();
    assert_eq!(
        *tapped.borrow(),
        want,
        "a tap did not hand Qt the address as sent, marked when its label is not the address"
    );
}

const HOST_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        width: 540
        height: 960
        Loader { id: loader; width: 540; height: 960 }
        function load(url, properties) {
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
        // Host line: text, shown, where it ends against dialog's height.
        function hostLine() {
            var host = findIn(loader.item, 'openLinkHost')
            if (!host) { return 'missing:openLinkHost' }
            var end = host.mapToItem(loader.item, 0, host.height).y
            return [host.text, host.visible, Math.round(end) <= loader.item.height].join('|')
        }
        // Host line and whether Open is offered, for address given to dialog.
        function hostFor(address) {
            loader.item.url = address
            return loader.item.host + '|' + loader.item.canAccept
        }
    }
";

#[test]
fn the_host_a_link_opens_is_on_the_dialogs_first_screen() {
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(HOST_QML));
    // Userinfo a reader takes for the site (#452).
    let url = format!("https://bank.example:{}@evil.example/", "a".repeat(3000));
    let properties = serde_json::json!({ "url": url }).to_string();
    let dialog = common::page_url("OpenLinkDialog.qml");
    let loaded = {
        let args = [
            QVariant::from(QString::from(dialog)),
            QVariant::from(QString::from(properties)),
        ];
        QString::from_qvariant(engine.invoke_method("load".into(), &args))
            .map(|v| v.to_string())
            .unwrap_or_default()
    };
    assert_eq!(loaded, "ok");
    let mut call = |name: &str, arg: &str| {
        let args = [QVariant::from(QString::from(arg))];
        let args: &[QVariant] = if arg.is_empty() { &[] } else { &args };
        QString::from_qvariant(engine.invoke_method(name.into(), args))
            .map(|v| v.to_string())
            .unwrap_or_default()
    };
    assert_eq!(
        call("hostLine", ""),
        "evil.example|true|true",
        "the host the link opens is not on its own line on the first screen"
    );
    // (address, host|Open offered): as Qt hands it to the browser and the browser reads it.
    let cases = [
        ("https://evil.example/login", "evil.example|true"),
        ("HTTP://User:Pass@Evil.Example:8443/x", "evil.example|true"),
        (
            "https://bank.example%40x@evil.example/",
            "evil.example|true",
        ),
        // Qt sends `\` as `%5C`: userinfo, not a path.
        ("https://bank.example\\@evil.example/", "evil.example|true"),
        // Browser skips extra slashes; Qt finds no host here.
        ("https:///bank.example:a@evil.example/", "evil.example|true"),
        ("https:///BANK.example/", "bank.example|true"),
        ("https://bank.example?@evil.example/", "bank.example|true"),
        ("https://bank.example#@evil.example/", "bank.example|true"),
        ("https://[::1]:8080/", "[::1]|true"),
        // Host as Qt decodes it.
        ("https://%65vil.example/", "evil.example|true"),
        (
            "https://bank.example%2eevil.example/",
            "bank.example.evil.example|true",
        ),
        ("https://2130706433/", "127.0.0.1|true"),
        // Lookalikes: Cyrillic `а`; U+2215 for `/`; U+3002, a full stop to DNS (#464).
        ("https://b\u{430}nk.com/", "xn--bnk-6cd.com|true"),
        (
            "https://bank.com\u{2215}login.example.com/",
            "bank.xn--comlogin-0f7d.example.com|true",
        ),
        (
            "https://bank.com\u{3002}evil.example/",
            "bank.com.evil.example|true",
        ),
        // Real names too, whatever their top domain.
        (
            "https://B\u{dc}CHER.example:8443/",
            "xn--bcher-kva.example|true",
        ),
        (
            "https://b\u{fc}cher.de/\u{fc}?\u{fc}",
            "xn--bcher-kva.de|true",
        ),
        (
            "https://\u{4f8b}\u{5b50}.\u{6d4b}\u{8bd5}/",
            "xn--fsqu00a.xn--0zwm56d|true",
        ),
        ("https://b\u{fc}cher.de./", "xn--bcher-kva.de|true"),
        // Cherokee: lower-cased first, letters Qt's IDNA refuses.
        (
            "https://\u{13aa}\u{13e2}\u{13e2}\u{13de}\u{13ac}.com/",
            "xn--g9de3mpaa.com|true",
        ),
        // ASCII all along, path in other script.
        ("https://example.org/\u{430}", "example.org|true"),
        // Qt can't parse it: opens nothing, not offered.
        ("https://a@b@evil.example/", "|false"),
        // As Qt 5.6 hands over label it refuses; opens nothing.
        ("https:///.com/", "|false"),
        ("https:///bank..com/", "|false"),
        ("mailto:ada@example.org", "|true"),
    ];
    let got: Vec<(&str, String)> = cases
        .iter()
        .map(|(address, _)| (*address, call("hostFor", address)))
        .collect();
    let want: Vec<(&str, String)> = cases
        .iter()
        .map(|(address, host)| (*address, (*host).to_string()))
        .collect();
    assert_eq!(got, want, "the host shown is not the one the link opens");
}
