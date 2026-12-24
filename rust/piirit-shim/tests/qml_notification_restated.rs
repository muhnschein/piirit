//! Notification follows its chat once up: edited message shows edited text, deleted one comes
//! off, and once nothing there is unread it comes down. All in place, no banner, sound or
//! vibration, light left on (#547, #548): nothing arrived.
//! One the reader swiped away stays away until something new arrives.

// Qt harness: see qml_chat_row.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, {})
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function set(property, value) {
            loader.item[property] = value
            return 'ok'
        }
        function arrived(chatId, name, sender, preview) {
            loader.item.arrived(chatId, name, sender, preview, '')
            return 'ok'
        }
        function restated(chatId, name, sender, preview, unread) {
            loader.item.restated(chatId, name, sender, preview, unread)
            return 'ok'
        }
        // Platform takes it down: swiped away (1), expired (0).
        function closeOutside(chatId, reason) {
            loader.item.notes[chatId].closeOutside(reason)
            return 'ok'
        }
        // What one chat's notification is saying, how many it counts,
        // what pops up over the top, and how often it was published.
        function state(chatId) {
            var note = loader.item.notes[chatId]
            if (!note) { return 'none' }
            return note.summary + '/' + note.body + '/' + note.itemCount
                + '/' + note.previewBody + '/' + note.publishCount
                + '/' + note.isPublished + '/' + note.hints['x-nemo-feedback']
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_notification_follows_edits_and_deletions_in_its_chat() {
    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }

    piirit_shim::register_qml_types();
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
    macro_rules! arrived {
        ($chat:expr, $preview:expr) => {
            call!(
                "arrived",
                $chat,
                QString::from("Ada"),
                QString::from(""),
                QString::from($preview)
            )
        };
    }
    macro_rules! restated {
        ($chat:expr, $preview:expr, $unread:expr) => {
            call!(
                "restated",
                $chat,
                QString::from("Ada"),
                QString::from(""),
                QString::from($preview),
                $unread
            )
        };
    }

    let mut plan = common::Plan::default();

    plan.after(1, move || unsafe {
        record!(
            "load",
            call!("load", QString::from(common::component_url("Notifier.qml")))
        );
        call!("set", QString::from("appActive"), false);
        call!("set", QString::from("detail"), 0);

        // Edited: new text, in place, no banner.
        arrived!(7, "see you there");
        record!("arrived", call!("state", 7));
        restated!(7, "see you tomorrow", 1);
        record!("edited", call!("state", 7));
        // Restated unchanged: no publish.
        restated!(7, "see you tomorrow", 1);
        record!("unchanged", call!("state", 7));

        // Two up, one deleted: earlier stays, count 1. Other deleted: drops.
        arrived!(9, "first");
        arrived!(9, "second");
        restated!(9, "first", 1);
        record!("one-deleted", call!("state", 9));
        restated!(9, "older message", 0);
        record!("all-deleted", call!("state", 9));

        // Nothing up: silent.
        restated!(11, "edited elsewhere", 1);
        record!("never-up", call!("state", 11));
        // Nor if reader dismissed it.
        restated!(9, "edited later", 2);
        record!("after-down", call!("state", 9));

        // Three up, reader swipes it away, sender edits one: stays down.
        arrived!(13, "one");
        arrived!(13, "two");
        arrived!(13, "three");
        call!("closeOutside", 13, 1);
        restated!(13, "three, edited", 3);
        record!("swiped-edited", call!("state", 13));
        // Next arrival: news again, counted from one.
        arrived!(13, "four");
        record!("swiped-then-arrival", call!("state", 13));
        // Expired the same.
        call!("closeOutside", 13, 0);
        restated!(13, "four, edited", 1);
        record!("expired-edited", call!("state", 13));
    });

    plan.after(1, move || unsafe {
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let context = format!("steps: {steps:?}");
    let value = |label: &str| {
        steps.iter().find(|(step, _)| *step == label).map_or_else(
            || panic!("no step {label}. {context}"),
            |(_, value)| value.clone(),
        )
    };
    assert_eq!(value("load"), "ok", "{context}");
    assert_eq!(
        value("arrived"),
        "Ada/see you there/1/see you there/1/true/chat,chat_exists",
        "{context}"
    );
    assert_eq!(
        value("edited"),
        "Ada/see you tomorrow/1//2/true/communication_led",
        "an edit did not change the notification in place, without a banner. {context}"
    );
    assert_eq!(
        value("unchanged"),
        "Ada/see you tomorrow/1//2/true/communication_led",
        "a restatement that changes nothing published again. {context}"
    );
    assert_eq!(
        value("one-deleted"),
        "Ada/first/1//3/true/communication_led",
        "a deleted message is still counted, or still said. {context}"
    );
    assert_eq!(
        value("all-deleted"),
        "Ada/first/1//3/false/communication_led",
        "the notification stayed up with nothing unread under it. {context}"
    );
    assert_eq!(
        value("never-up"),
        "none",
        "a restatement raised a notification. {context}"
    );
    assert_eq!(
        value("after-down"),
        "Ada/first/1//3/false/communication_led",
        "a notification taken down came back up on a restatement. {context}"
    );
    assert_eq!(
        value("swiped-edited"),
        "Ada/three/3/three/3/false/chat,chat_exists",
        "a notification the reader swiped away came back when a message under it was edited. \
         {context}"
    );
    assert_eq!(
        value("swiped-then-arrival"),
        "Ada/four/1/four/4/true/chat,chat_exists",
        "after a swipe, the next arrival was not announced afresh, counted from one. {context}"
    );
    assert_eq!(
        value("expired-edited"),
        "Ada/four/1/four/4/false/chat,chat_exists",
        "an expired notification came back when a message under it was edited. {context}"
    );
}
