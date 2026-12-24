//! Who is told of an arrival, what they see, and where a tap goes.
//!
//! Open chat: no notice. Stale notice trains reader to ignore the next. Detail is
//! reader's choice (lock screen shows it). Tap returns to its chat, also after second chat list
//! (archived, other profile) came and went: its notifier must not take tap name with it.

// Qt harness: see qml_chat_row.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Nemo.DBus 2.0
    Item {
        id: probe
        property string opened: ''
        property string notifierUrl: ''
        Loader { id: loader }
        // Window's tap adaptor first, as app builds it before any chat list.
        function load(url, tapsUrl) {
            var taps = Qt.createComponent(tapsUrl).createObject(probe)
            if (!taps) { return 'taps-failed' }
            taps.chatRequested.connect(function(accountId, chatId) {
                opened = accountId + ':' + chatId
            })
            notifierUrl = url
            loader.setSource(url, {})
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            return 'ok'
        }
        // Second chat list's notifier: comes, goes (archived list popped).
        function secondList() {
            var other = Qt.createComponent(notifierUrl).createObject(probe)
            if (!other) { return 'second-failed' }
            other.destroy()
            return 'ok'
        }
        function set(property, value) {
            loader.item[property] = value
            return 'ok'
        }
        function arrived(chatId, name, sender, preview) {
            loader.item.arrived(chatId, name, sender, preview, '')
            return 'ok'
        }
        function arrivedPictured(chatId, name, sender, preview, picture) {
            loader.item.arrived(chatId, name, sender, preview, picture)
            return 'ok'
        }
        // Picture platform shows beside text (image-path hint).
        function pictured(chatId) {
            var note = loader.item.notes[chatId]
            return note ? note.icon : 'none'
        }
        function published() {
            return '' + loader.item.publishedCount()
        }
        // What one chat's notification is currently saying.
        function saying(chatId) {
            var note = loader.item.notes[chatId]
            return note ? note.summary + '/' + note.body : 'none'
        }
        function counted(chatId) {
            var note = loader.item.notes[chatId]
            return note ? '' + note.itemCount : 'none'
        }
        function nameOf(chatId) {
            return loader.item.nameOf(chatId)
        }
        // What lipstick does with a tap: calls the method the
        // notification's remote action names, on the name and path it
        // names, with the arguments it carries. Whatever adaptor holds that
        // path on the bus answers.
        function tap(chatId) {
            opened = ''
            var note = loader.item.notes[chatId]
            if (!note || !note.remoteActions || note.remoteActions.length === 0) {
                return 'no-action'
            }
            var action = note.remoteActions[0]
            if (!(action.service in StubBus.names)) { return 'no-name:' + action.service }
            var adaptor = StubBus.objects[action.path]
            if (!adaptor) { return 'no-object:' + action.path }
            if (adaptor.iface !== action.iface) { return 'wrong-iface:' + action.iface }
            if (typeof adaptor[action.method] !== 'function') {
                return 'no-method:' + action.method
            }
            // Nemo's adaptor calls only a method taking as many arguments as came.
            if (adaptor[action.method].length !== action.arguments.length) {
                return 'wrong-arguments:' + JSON.stringify(action.arguments)
            }
            adaptor[action.method].apply(adaptor, action.arguments)
            return opened
        }
        function identity(chatId) {
            var note = loader.item.notes[chatId]
            return note ? note.appName + '/' + note.appIcon + '/' + note.category : 'none'
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_message_is_announced_unless_the_reader_is_already_in_that_chat() {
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
        ($chat:expr, $name:expr, $sender:expr, $preview:expr) => {
            call!(
                "arrived",
                $chat,
                QString::from($name),
                QString::from($sender),
                QString::from($preview)
            )
        };
    }

    macro_rules! arrived_pictured {
        ($chat:expr, $name:expr, $preview:expr, $picture:expr) => {
            call!(
                "arrivedPictured",
                $chat,
                QString::from($name),
                QString::from(""),
                QString::from($preview),
                QString::from($picture)
            )
        };
    }

    let mut plan = common::Plan::default();

    plan.after(1, move || unsafe {
        record!(
            "load",
            call!(
                "load",
                QString::from(common::component_url("Notifier.qml")),
                QString::from(common::component_url("NotifierTaps.qml"))
            )
        );
        call!("set", QString::from("appActive"), true);
        call!("set", QString::from("accountId"), 3);
        call!("set", QString::from("viewingChatId"), 0);
        call!("set", QString::from("detail"), 0);

        // Nobody reading: both chats notify. Group names sender.
        arrived_pictured!(7, "Ada", "see you there", "/pictures/ada.jpg");
        arrived!(9, "Hikers", "Bob", "ping");
        record!("ada-picture", call!("pictured", 7));
        record!("hikers-picture", call!("pictured", 9));
        record!("two-chats", call!("published"));
        record!("ada-says", call!("saying", 7));
        record!("hikers-say", call!("saying", 9));
        record!("identity", call!("identity", 7));
        record!("one-counted", call!("counted", 7));

        // Second message counts up on same notice.
        arrived!(7, "Ada", "", "and another");
        record!("still-two-chats", call!("published"));
        record!("two-counted", call!("counted", 7));

        // Into Ada's chat drops Ada's notice, not Bob's. Count restarts.
        call!("set", QString::from("viewingChatId"), 7);
        record!("after-opening-ada", call!("published"));

        // Second Ada message on screen: not news.
        arrived!(7, "Ada", "", "still here");
        record!("while-reading-ada", call!("published"));

        // Same with app in background: news again (on screen is not seen), first since notice
        // came down.
        call!("set", QString::from("appActive"), false);
        arrived!(7, "Ada", "", "and again");
        record!("while-backgrounded", call!("published"));
        record!("counted-again", call!("counted", 7));

        // Detail less: chat only, or "something arrived". Name kept aside for page.
        call!("set", QString::from("detail"), 1);
        arrived_pictured!(11, "Grace", "the secret is", "/pictures/grace.jpg");
        record!("name-only", call!("saying", 11));
        record!("name-only-picture", call!("pictured", 11));
        call!("set", QString::from("detail"), 2);
        arrived_pictured!(13, "Eve", "psst", "/pictures/eve.jpg");
        record!("arrival-only", call!("saying", 13));
        record!("arrival-only-picture", call!("pictured", 13));
        record!("name-kept", call!("nameOf", 13));

        // Tap returns to chat, in its profile, via name adaptor owns.
        record!("tap", call!("tap", 13));
        record!("second-list", call!("secondList"));
    });

    // Second notifier's destroy() deferred: its teardown lands before this step.
    plan.after(1, move || unsafe {
        record!("tap-after-second-list", call!("tap", 13));

        // Off: pending drop, arrivals silent. On: news again.
        record!("before-off", call!("published"));
        call!("set", QString::from("enabled"), false);
        call!("set", QString::from("off"), true);
        record!("after-off", call!("published"));
        arrived!(17, "Linus", "", "anyone there?");
        record!("while-off", call!("published"));
        record!("nothing-said", call!("saying", 17));
        call!("set", QString::from("off"), false);
        call!("set", QString::from("enabled"), true);
        arrived!(17, "Linus", "", "hello again");
        record!("after-on", call!("published"));
        record!("said-again", call!("saying", 17));

        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    assert_outcome(&steps);
}

/// Who notified, what said, where tap went.
#[allow(clippy::too_many_lines)]
fn assert_outcome(steps: &[(&str, String)]) {
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(value("load"), "ok", "the notifier did not load. {context}");
    assert_eq!(
        value("two-chats"),
        "2",
        "two chats talking at once did not each get a notification. {context}"
    );
    assert_eq!(
        value("ada-says"),
        "Ada/see you there",
        "the notification does not carry the chat and the message. {context}"
    );
    assert_eq!(
        value("hikers-say"),
        "Hikers/Bob: ping",
        "a group's notification does not say who in it wrote, or the \
         second chat's notification was overwritten by the first. {context}"
    );
    assert_eq!(
        value("identity"),
        "Piirit/harbour-piirit/x-nemo.messaging.im",
        "the notification does not say which app it is from, with the \
         app's icon, as a message. {context}"
    );
    assert_eq!(
        value("one-counted"),
        "1",
        "a first message is not counted as one. {context}"
    );
    assert_eq!(
        value("still-two-chats"),
        "2",
        "a second message in a chat raised a second notification for it. {context}"
    );
    assert_eq!(
        value("two-counted"),
        "2",
        "a second message in a chat was not counted on its notification. {context}"
    );
    assert_eq!(
        value("after-opening-ada"),
        "1",
        "opening a chat did not take its notification down, or took the \
         other chat's down with it. {context}"
    );
    assert_eq!(
        value("while-reading-ada"),
        "1",
        "a message was announced into the face of someone already reading \
         that chat. {context}"
    );
    assert_eq!(
        value("while-backgrounded"),
        "2",
        "a message arriving while the app was in the background went \
         unannounced because that chat happened to be the last one open. \
         {context}"
    );
    assert_eq!(
        value("counted-again"),
        "1",
        "the count did not start over after the notification came down. {context}"
    );
    assert_eq!(
        value("name-only"),
        "Grace/1 new message(s)",
        "with the chat only asked for, the notification says more, or \
         less. {context}"
    );
    assert_eq!(
        value("arrival-only"),
        "1 new message(s)/",
        "with only an arrival asked for, the notification names the chat. {context}"
    );
    assert_eq!(
        (value("ada-picture"), value("hikers-picture")),
        ("/pictures/ada.jpg".to_string(), String::new()),
        "the notification does not show the chat's picture, or shows one for \
         a chat that has none. {context}"
    );
    assert_eq!(
        value("name-only-picture"),
        "/pictures/grace.jpg",
        "with the chat named, its picture is missing. {context}"
    );
    assert_eq!(
        value("arrival-only-picture"),
        "",
        "with only an arrival asked for, the chat's picture gives the chat \
         away. {context}"
    );
    assert_eq!(
        value("name-kept"),
        "Eve",
        "the chat's name was not kept for the page to open it under. {context}"
    );
    assert_eq!(
        value("tap"),
        "3:13",
        "a tap on the notification did not come back to its chat, in its profile (chat \
         ids are per profile). {context}"
    );
    assert_eq!(
        value("tap-after-second-list"),
        "3:13",
        "after a second chat list came and went, a tap on the notification \
         went nowhere. {context}"
    );
    assert_ne!(
        value("before-off"),
        "0",
        "nothing was up to take down, so turning notifications off proves \
         nothing here. {context}"
    );
    assert_eq!(
        value("after-off"),
        "0",
        "notifications turned off left the ones already up. {context}"
    );
    assert_eq!(
        (value("while-off"), value("nothing-said")),
        ("0".to_string(), "none".to_string()),
        "a message arriving with notifications off was announced. {context}"
    );
    // Detail setting "something arrived" only.
    assert_eq!(
        (value("after-on"), value("said-again")),
        ("1".to_string(), "1 new message(s)/".to_string()),
        "notifications turned back on did not announce the next arrival. \
         {context}"
    );
}
