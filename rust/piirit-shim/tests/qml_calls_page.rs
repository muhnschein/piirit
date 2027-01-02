//! Calls with one contact, behind Calls row on their page: chat's calls newest first, each saying
//! which way it went and what became of it, plus a first row to call from.
//!
//! Vs fake core, call ringing in from contact before page opens. Checks wiring: page lists chat's
//! call in chat's own words; call row names contact as plain text and places call through window;
//! tap on a still-ringing call takes it up, not calls back. Row shown only while calls are on:
//! `qml_contact_page.rs`.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property string asked: ''

        // The window, as the page reaches it: what it was asked to do.
        QtObject {
            id: appWindow
            function placeCall(accountId, chatId, video) {
                probe.asked += 'place:' + accountId + ':' + chatId
                               + (video ? ':video' : '') + ';'
                return true
            }
            function showCall() { probe.asked += 'show;' }
            function pickUpCall(accountId, chatId, messageId) {
                probe.asked += 'pickUp:' + accountId + ':' + chatId + ':' + messageId + ';'
            }
        }

        Loader { id: holder; width: 540; height: 960 }

        function findIn(node, test) {
            if (!node) { return null }
            if (test(node)) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], test)
                if (hit) { return hit }
            }
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, test)
            }
            return null
        }
        function named(root, name) {
            return findIn(root, function (node) { return node.objectName === name })
        }
        function load(url) {
            // Phone on 12-hour clock.
            Format.lc_timeformat24h = '12'
            holder.setSource(url, { accountId: 1, chatId: 1, contactName: 'Ada <b>Lovelace</b>' })
            return holder.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function get(name, property) {
            var hit = named(holder.item, name)
            return hit ? '' + hit[property] : 'missing:' + name
        }
        function tap(name) {
            var hit = named(holder.item, name)
            if (!hit) { return 'missing:' + name }
            hit.clicked()
            return 'ok'
        }
        // The first call's row: what it says, and a tap on it.
        function firstRow() {
            return findIn(holder.item, function (node) {
                return node.objectName.indexOf('callRow') === 0
            })
        }
        function rowSays() {
            var row = firstRow()
            if (!row) { return 'no row' }
            return named(row, 'callTitle').text + '|' + named(row, 'callDetail').text
                   + '|' + named(row, 'callWhen').text
        }
        function rowIcon() { return icon(named(firstRow(), 'callIcon')) }
        function icon(image) { return image.sourceSize.width + ' ' + image.source }
        function videoIcon() { return icon(named(holder.item, 'videoCallActionIcon')) }
        function tapRow() {
            var row = firstRow()
            if (!row) { return 'no row' }
            row.clicked()
            return asked
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_contacts_calls_are_listed_and_called_from_their_own_page() {
    let temp = std::env::temp_dir().join(format!("piirit-calls-page-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("PIIRIT_FAKE_INCOMING_CALL_MS", "300");
    std::env::set_var("PIIRIT_FAKE_INCOMING_CALL_VIDEO", "1");
    std::env::set_var("TZ", "UTC");

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_handle = engine.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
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
            steps_handle.push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    plan.after(1, move || {
        // No setting written first: calls on for everybody, as in reference clients (#119).
        record!(
            "load",
            call!("load", QString::from(common::page_url("CallsPage.qml")))
        );
    });

    // Call rings when fake core's timer fires: wait for its row, filled (message read after).
    plan.until(1, 30, move |last| {
        let row = call!("rowSays");
        if (row == "no row" || row.starts_with('|')) && !last {
            return false;
        }
        record!(
            "title",
            call!("get", QString::from("callList"), QString::from("count"))
        );
        record!("row", call!("rowSays"));
        record!(
            "action",
            call!(
                "get",
                QString::from("callActionLabel"),
                QString::from("text")
            )
        );
        record!(
            "action-format",
            call!(
                "get",
                QString::from("callActionLabel"),
                QString::from("textFormat")
            )
        );
        record!(
            "action-enabled",
            call!("get", QString::from("callAction"), QString::from("enabled"))
        );
        record!(
            "video-action",
            call!(
                "get",
                QString::from("videoCallActionLabel"),
                QString::from("text")
            )
        );
        record!("row-icon", call!("rowIcon"));
        record!("video-icon", call!("videoIcon"));
        record!("video-call", call!("tap", QString::from("videoCallAction")));
        record!("call", call!("tap", QString::from("callAction")));
        record!("after-call", call!("tapRow"));
        engine_handle.quit();
        true
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(
        value("load"),
        "ok",
        "the Calls page did not load. {context}"
    );
    assert_eq!(
        value("title"),
        "1",
        "the chat's one call is not listed. {context}"
    );
    let row = value("row");
    assert!(
        row.starts_with("Incoming call|Ringing…|") && row.ends_with(" 11:13 PM"),
        "the call's row does not say which way it went, how it stands, \
         and when: {row}. {context}"
    );
    assert_eq!(
        value("action"),
        "Call Ada <b>Lovelace</b>",
        "the row to call from does not name the contact. {context}"
    );
    assert_eq!(
        value("action-format"),
        "0",
        "the contact's name is drawn as markup. {context}"
    );
    assert_eq!(
        value("action-enabled"),
        "true",
        "a contact a call can be placed with cannot be called -- on a \
         phone that has never touched a setting, which is every phone \
         now that calls are not experimental. {context}"
    );
    assert_eq!(
        value("video-action"),
        "Video call Ada <b>Lovelace</b>",
        "the row to place a video call from does not name the contact. {context}"
    );
    for label in ["row-icon", "video-icon"] {
        assert!(
            value(label).starts_with("64 image://piirit/ink?file=")
                && value(label).contains("/qml/art/video-call.svg&ink=%23ffffff&"),
            "{label} is not the outlined video call icon, drawn at its size. {context}"
        );
    }
    assert_eq!(value("video-call"), "ok", "{context}");
    assert_eq!(value("call"), "ok", "{context}");
    let asked = value("after-call");
    assert!(
        asked.starts_with("place:1:1:video;place:1:1;") && asked.contains(";pickUp:1:1:"),
        "calling placed no call, or a tap on a call still ringing did not \
         take it up: {asked}. {context}"
    );
}
