//! Call ringing, answered, ended: what phone shows, what platform is told.
//!
//! `CallCenter.qml` is the window's: holds the one call, pushes call page over whatever is on
//! screen, tells platform what call is doing. Platform (ngfd rings, mce lights screen, notification
//! service, browser engine) is stubs recording asks. Checked: each asked right thing at right
//! moment -- ringing while it rings and not after, mic granted to call's own page and taken back,
//! phone kept awake exactly while a call is up, rung-out call left as a missed one.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Sailfish.WebEngine 1.0
    Item {
        id: probe

        // Silica's `pageStack` as the call page uses it: it pops itself
        // once the call is over. Recorded rather than performed, and in
        // QML rather than as a QObject on the Rust side, since a page
        // loaded by a Loader reads `pageStack` off the file the Loader
        // was declared in.
        property QtObject pageStack: QtObject {
            property string log: ''
            function pop() { log = log + 'pop;' }
            function find(test) { return null }
        }

        Loader { id: centerLoader }
        Loader { id: pageHolder; width: 540; height: 960 }
        // Window's other part of the call: its media.
        Loader { id: stageLoader; width: 540; height: 960 }
        // The stack the call page is pushed onto.
        QtObject {
            id: stack
            property bool busy: false
            property int pushes: 0
            // What each page said as it came up, one per push: read here
            // rather than a second later, when a page for a call already
            // over may have gone again.
            property var said: []
            function push(url, props) {
                pushes += 1
                props.appActive = true
                pageHolder.setSource(url, props)
                var status = probe.findIn(pageHolder.item, 'callStatus')
                said.push(status ? status.text : 'missing:callStatus')
                return pageHolder.item
            }
        }
        function load(url) {
            centerLoader.setSource(url, { stack: stack })
            if (centerLoader.status !== Loader.Ready) { return 'load-failed' }
            stageLoader.setSource(('' + url).replace('CallCenter', 'CallStage'),
                                  { center: centerLoader.item, appActive: true })
            if (stageLoader.status !== Loader.Ready) { return 'stage-failed' }
            // ngfd numbers the event it plays.
            find(centerLoader.item, 'feedback').reply = 42
            // The audio policy answers at once and takes what it is sent,
            // and the microphone watcher can tell, as on a phone: the
            // call's page comes up once its sound has its way out.
            find(centerLoader.item, 'resourceManager').replies = [9, 1, 1, 0, 'OK']
            var audio = find(centerLoader.item, 'callAudio')
            audio.micKnown = true
            audio.micOpen = false
            centerLoader.item.raise.connect(function () { probe.raises += 1 })
            return 'ok'
        }
        // How often the window was asked to come forward.
        property int raises: 0
        function raised() { return '' + probe.raises }
        // What ngfd answers Play with: a number, or 'none' for no answer.
        function ngfdReplies(value) {
            find(centerLoader.item, 'feedback').reply =
                value === 'none' ? undefined : parseInt(value)
            return 'ok'
        }
        // ngfd and mce's call logs, emptied, so a round reads only its own.
        function mark() {
            find(centerLoader.item, 'feedback').called = ''
            find(centerLoader.item, 'mce').called = ''
            return 'ok'
        }
        // ngfd saying what became of an event it plays.
        function ngfdStatus(id, status) {
            var feedback = find(centerLoader.item, 'feedback')
            if (typeof feedback.rcStatus !== 'function') { return 'missing:rcStatus' }
            feedback.rcStatus(id, status)
            return 'ok'
        }
        // mce saying the screen has come on.
        function displayOn() {
            var signals = find(centerLoader.item, 'mceSignals')
            if (!signals) { return 'missing:mceSignals' }
            signals.display_status_ind('on')
            return 'ok'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            // One per chat, made as they come.
            if (name === 'missedNote' && node.objectName === 'missedCalls') {
                return node.notes[Object.keys(node.notes)[0]]
            }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            if (node.item && node.item !== node) {
                return findIn(node.item, name)
            }
            return null
        }
        function find(root, name) { return findIn(root, name) }
        // Anything on the page or the window's call, by name.
        function get(name, property) {
            var hit = findIn(pageHolder.item, name) || findIn(stageLoader.item, name)
                      || findIn(centerLoader.item, name)
            if (!hit) { return 'missing:' + name }
            return '' + hit[property]
        }
        function tap(name) {
            var hit = findIn(pageHolder.item, name)
            if (!hit) { return 'missing:' + name }
            hit.clicked()
            return 'ok'
        }
        function actions(name) {
            var note = findIn(centerLoader.item, name)
            if (!note) { return 'missing:' + name }
            var names = []
            for (var i = 0; i < note.remoteActions.length; i++) {
                names.push(note.remoteActions[i].name)
            }
            return names.join(',')
        }
        function pushes() { return '' + stack.pushes }
        function held() { return '' + !pageHolder.item.backNavigation }
        function saidOnPush(index) {
            return index < stack.said.length ? stack.said[index] : 'not pushed'
        }
        function popped() { return probe.pageStack.log }
        function engine() { return WebEngine.notified }
        function callState() {
            var call = centerLoader.item.call
            return call.state + '|' + call.end_reason
        }
        // The other end hangs up, in the core's own words.
        function endedThere() {
            var call = centerLoader.item.call
            call.handle_event(1, 'CallEnded', JSON.stringify({
                kind: 'CallEnded', msg_id: call.message_id, chat_id: 1
            }))
            return call.state
        }
        function ring(messageId) {
            centerLoader.item.call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: messageId, chat_id: 1,
                place_call_info: 'v=0 other', has_video: false
            }))
            return centerLoader.item.call.state
        }
        function endRinging(messageId) {
            centerLoader.item.call.handle_event(1, 'CallEnded', JSON.stringify({
                kind: 'CallEnded', msg_id: messageId, chat_id: 1
            }))
            return centerLoader.item.call.state
        }
        // Declined here, from anywhere: a notification's button.
        function decline() {
            centerLoader.item.call.hang_up()
            return centerLoader.item.call.state
        }
        // The page going, as a pop takes it.
        function dropPage() { pageHolder.setSource('', {}); return 'ok' }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_call_rings_is_answered_on_its_page_and_ends_with_the_platform_told() {
    let temp = std::env::temp_dir().join(format!("piirit-call-page-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("PIIRIT_FAKE_INCOMING_CALL_MS", "2000");

    piirit_shim::register_qml_types();
    common::register_dbus_enum();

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
    macro_rules! get {
        ($name:expr, $property:expr) => {
            call!("get", QString::from($name), QString::from($property))
        };
    }

    let mut plan = common::Plan::default();
    plan.after(1, move || {
        record!(
            "load",
            call!(
                "load",
                QString::from(common::component_url("CallCenter.qml"))
            )
        );
        // Nothing yet: no ring, no wake lock, mce not told of a call not there.
        record!("idle-awake", get!("callKeepAlive", "enabled"));
        record!("idle-mce", get!("mce", "called"));
    });

    // Rings when fake core's timer fires: wait for its page and caller's name (core's later
    // answer), not the clock.
    plan.until(1, 30, move |last| {
        let up = call!("pushes") != "0" && !get!("ringNote", "summary").is_empty();
        if !up && !last {
            return false;
        }
        record!("pushes", call!("pushes"));
        record!("status", get!("callStatus", "text"));
        record!("ringing-buttons", get!("ringingButtons", "visible"));
        record!("hang-up-button", get!("hangUpButton", "visible"));
        record!("ring-published", get!("ringNote", "isPublished"));
        record!("ring-summary", get!("ringNote", "summary"));
        record!("ring-preview", get!("ringNote", "previewSummary"));
        record!("ring-urgency", get!("ringNote", "urgency"));
        record!("ring-body", get!("ringNote", "body"));
        record!("ring-actions", call!("actions", QString::from("ringNote")));
        record!("ringing-feedback", get!("feedback", "called"));
        record!("ringing-mce", get!("mce", "called"));
        record!("ringing-awake", get!("callKeepAlive", "enabled"));
        record!(
            "ringing-engine",
            piirit_shim::web_engine_prepared().to_string()
        );
        record!("ringing-lit", get!("callDisplay", "preventBlanking"));
        record!("clock", get!("callClock", "text"));
        record!("ringing-held", call!("held"));
        record!("mute-ringing", get!("muteSwitch", "visible"));
        record!("answer", call!("tap", QString::from("answerButton")));
        true
    });

    // Answered: page up, mic granted, nothing rings. Call host starts off core: waited on.
    plan.until(1, 30, move |last| {
        let up = get!("callView", "url").starts_with("http")
            && call!("engine").contains("embedui:perms");
        if !up && !last {
            return false;
        }
        record!("answered", call!("callState"));
        record!("view", get!("callView", "url"));
        record!("engine", call!("engine"));
        record!("answered-feedback", get!("feedback", "called"));
        record!("answered-mce", get!("mce", "called"));
        record!(
            "answered-engine",
            piirit_shim::web_engine_prepared().to_string()
        );
        record!("ring-after", get!("ringNote", "isPublished"));
        record!("answered-lit", get!("callDisplay", "preventBlanking"));
        record!("answered-awake", get!("callKeepAlive", "enabled"));
        record!("ringing-buttons-after", get!("ringingButtons", "visible"));
        record!("hang-up-answered", get!("hangUpButton", "visible"));
        record!("answered-held", call!("held"));
        record!("answered-line", get!("callLineBar", "visible"));
        record!("mute-answered", get!("muteSwitch", "visible"));
        record!("mute-tap", call!("tap", QString::from("muteSwitch")));
        record!("muted", get!("muteSwitch", "checked"));
        // Unseen, under a shield: stray tap reaches none of call page's controls.
        record!("view-opacity", get!("callViewLoader", "opacity"));
        true
    });

    plan.after(1, move || {
        record!("ended", call!("endedThere"));
        record!("ended-held", call!("held"));
        record!("ended-line", get!("callLineBar", "visible"));
        record!("ended-status", get!("overWhy", "text"));
        record!("ended-view", get!("callViewLoader", "status"));
        record!("revoked", call!("engine"));
    });

    // Said for a moment, then gone: page's own timer, started once core said how call ended.
    plan.until(1, 30, move |last| {
        let gone = call!("popped").matches("pop;").count() >= 1 && piirit_shim::core_settled();
        if !gone && !last {
            return false;
        }
        record!("popped", call!("popped"));
        record!("after", call!("callState"));
        record!("ended-view", get!("callViewLoader", "status"));
        record!("revoked", call!("engine"));
        record!("after-mce", get!("mce", "called"));
        record!("after-awake", get!("callKeepAlive", "enabled"));
        call!("dropPage");
        true
    });

    // Rings out after last page gone.
    plan.after(1, move || {
        record!("ring-again", call!("ring", 9100));
    });

    plan.after(1, move || {
        record!("pushes-again", call!("pushes"));
        record!("rang-out", call!("endRinging", 9100));
    });

    plan.after(1, move || {
        record!("missed", call!("callState"));
        record!("missed-published", get!("missedNote", "isPublished"));
        record!("missed-category", get!("missedNote", "category"));
        record!("missed-body", get!("missedNote", "body"));
        record!(
            "missed-actions",
            call!("actions", QString::from("missedNote"))
        );
        record!("missed-ring", get!("ringNote", "isPublished"));
        call!("dropPage");
        // Third call right after last page taken away, page not yet gone: shown once gone.
        record!("ring-third", call!("ring", 9200));
    });

    // Rings out too; page pops itself -- recorded, so still there, as while stack animates it
    // away.
    plan.after(1, move || {
        record!("pushes-third", call!("pushes"));
        call!("endRinging", 9200);
    });

    // Fourth rings while that page leaves: that page goes, not fourth's, which gets its own.
    plan.until(1, 30, move |last| {
        let gone = call!("popped").matches("pop;").count() >= 2 && piirit_shim::core_settled();
        if !gone && !last {
            return false;
        }
        record!("popped-third", call!("popped"));
        record!("ring-fourth", call!("ring", 9300));
        call!("dropPage");
        record!("fourth-kept", call!("callState"));
        true
    });

    plan.after(1, move || {
        record!("pushes-fourth", call!("pushes"));
        record!("fourth-ringing", get!("ringingButtons", "visible"));
        record!(
            "decline-fourth",
            call!("tap", QString::from("declineButton"))
        );
    });

    plan.until(1, 30, move |last| {
        let gone = call!("popped").matches("pop;").count() >= 3 && piirit_shim::core_settled();
        if !gone && !last {
            return false;
        }
        record!("popped-fourth", call!("popped"));
        call!("dropPage");
        true
    });

    // Fifth declined from notification before page up, stack still busy: page still comes, says
    // so, goes.
    plan.after(1, move || {
        call!("ring", 9400);
        record!("declined-fifth", call!("decline"));
    });

    // Read a second late: page's own push can lag on loaded machine. What page said is what it
    // said as it came up.
    plan.after(2, move || {
        record!("pushes-fifth", call!("pushes"));
        record!("fifth-status", call!("saidOnPush", 4));
    });

    plan.until(1, 30, move |last| {
        let gone = call!("popped").matches("pop;").count() >= 4 && piirit_shim::core_settled();
        if !gone && !last {
            return false;
        }
        record!("popped-fifth", call!("popped"));
        record!("after-fifth", call!("callState"));
        // Sixth rings while fifth's page is popped but not yet gone, declined before it goes
        // (#110). Held, not raced: page dropped only once call is over.
        record!("ring-sixth", call!("ring", 9500));
        record!("pushes-sixth-ringing", call!("pushes"));
        record!("declined-sixth", call!("decline"));
        call!("dropPage");
        true
    });

    // Its page comes once old one gone, says so, goes.
    plan.after(2, move || {
        record!("pushes-sixth", call!("pushes"));
        record!("sixth-status", call!("saidOnPush", 5));
    });

    plan.until(1, 30, move |last| {
        let gone = call!("popped").matches("pop;").count() >= 5 && piirit_shim::core_settled();
        if !gone && !last {
            return false;
        }
        record!("popped-sixth", call!("popped"));
        record!("after-sixth", call!("callState"));
        call!("dropPage");
        true
    });

    // Seventh, ngfd not answering (#98, #99): mce told it rings only once ngfd picked ringtone
    // or had 1 s to; told first, ngfd plays call-waiting beep instead.
    plan.after(1, move || {
        call!("ngfdReplies", QString::from("none"));
        call!("mark");
        record!("ring-seventh", call!("ring", 9600));
        record!("seventh-play", get!("feedback", "called"));
        record!("seventh-mce-early", get!("mce", "called"));
    });

    // Told by now (3 s; timers loose). Screen coming on lifts lock screen once, brings app
    // forward.
    plan.after(3, move || {
        record!("seventh-mce-late", get!("mce", "called"));
        let before: i32 = call!("raised").parse().unwrap_or(-1);
        record!("display-on", call!("displayOn"));
        call!("displayOn");
        let after: i32 = call!("raised").parse().unwrap_or(-1);
        record!("seventh-raises", (after - before).to_string());
        record!("seventh-unlocked", get!("mce", "called"));
        call!("decline");
        // Not for non-ringing call.
        call!("mark");
        call!("displayOn");
        record!("declined-seventh-mce", get!("mce", "called"));
    });

    plan.after(2, move || {
        call!("dropPage");
    });

    // Eighth: VoIP ringtone failed: phone's own, once.
    plan.after(1, move || {
        call!("ngfdReplies", QString::from("77"));
        call!("mark");
        record!("ring-eighth", call!("ring", 9700));
        record!("eighth-failed", call!("ngfdStatus", 77, 0));
        call!("ngfdStatus", 77, 0);
        record!("eighth-play", get!("feedback", "called"));
        call!("decline");
        record!("eighth-stopped", get!("feedback", "called"));
    });

    plan.after(2, move || {
        call!("dropPage");
        engine_handle.quit();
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
        "the call center did not load. {context}"
    );
    assert_eq!(value("idle-awake"), "false", "{context}");
    assert_eq!(
        value("idle-mce"),
        "",
        "mce was told about a call before there was one. {context}"
    );

    assert_eq!(
        value("pushes"),
        "1",
        "a ringing call did not bring up its page. {context}"
    );
    assert_eq!(value("status"), "Incoming call", "{context}");
    assert_eq!(value("ringing-buttons"), "true", "{context}");
    assert_eq!(value("hang-up-button"), "false", "{context}");
    assert_eq!(
        value("ring-published"),
        "true",
        "a ringing call raised no notification. {context}"
    );
    assert_eq!(
        value("ring-urgency"),
        "2",
        "a ringing call is not the critical notification a ringing phone is. {context}"
    );
    assert_eq!(value("ring-body"), "\u{1f4de} Incoming call", "{context}");
    assert_eq!(
        value("ring-summary"),
        "chat 1",
        "the ringing notification does not say who is calling: the name \
         came after it was raised, and it was never said again. {context}"
    );
    assert_eq!(value("ring-preview"), "chat 1", "{context}");
    assert_eq!(value("ring-actions"), "default,decline,answer", "{context}");
    assert!(
        value("ringing-feedback").contains("Play [{\"type\":\"s\",\"value\":\"voip_ringtone\"}"),
        "the phone was not asked to ring with its own VoIP ringtone: {}. {context}",
        value("ringing-feedback")
    );
    assert!(
        value("ringing-mce").contains("\"value\":\"ringing\""),
        "mce was not told a call is ringing: {}. {context}",
        value("ringing-mce")
    );
    assert_eq!(value("ringing-awake"), "true", "{context}");
    // Ring alone never starts Gecko; media loading gives it its profile first (#406).
    assert_eq!(value("ringing-engine"), "false", "{context}");
    assert_eq!(value("answered-engine"), "true", "{context}");
    assert_eq!(value("ringing-lit"), "true", "{context}");
    assert_eq!(
        [
            value("ringing-held"),
            value("answered-held"),
            value("ended-held")
        ],
        ["true", "false", "false"],
        "a ringing call can be swiped away, or a running one can't. {context}"
    );
    assert_eq!(
        [value("answered-line"), value("ended-line")],
        ["false", "false"],
        "the line is over the call's own page. {context}"
    );
    assert!(
        value("clock").len() == 5 && value("clock").as_bytes()[2] == b':',
        "the time of day is not on the call screen: {}. {context}",
        value("clock")
    );
    assert_eq!(
        value("mute-ringing"),
        "false",
        "a call not yet answered offers a microphone to switch. {context}"
    );
    assert_eq!(value("answer"), "ok", "{context}");

    assert!(
        value("answered").starts_with("starting|") || value("answered").starts_with("connecting|"),
        "answering on the page did not answer the call: {}. {context}",
        value("answered")
    );
    let view = value("view");
    assert!(
        view.starts_with("http://127.0.0.1:") && view.contains("#acceptCall="),
        "the call's page is not where the call is being answered: {view}. {context}"
    );
    let authority = view
        .strip_prefix("http://")
        .and_then(|rest| rest.split('/').next())
        .unwrap_or_default()
        .to_owned();
    let engine_said = value("engine");
    assert!(
        engine_said.contains("embedui:perms")
            && engine_said.contains("\"msg\":\"add\"")
            && engine_said.contains("\"type\":\"microphone\"")
            && engine_said.contains(&format!("\"uri\":\"http://{authority}\"")),
        "the call's page -- and only its origin -- was not granted the \
         microphone before it asked: {engine_said}. {context}"
    );
    assert!(
        value("answered-feedback").contains("Stop [{\"type\":\"u\",\"value\":42}]"),
        "the ringtone ngfd numbered was not stopped on answering: {}. {context}",
        value("answered-feedback")
    );
    assert!(
        value("answered-mce")
            .trim_end()
            .ends_with("\"value\":\"active\"},{\"type\":\"s\",\"value\":\"normal\"}]"),
        "mce was not told a call is up: {}. {context}",
        value("answered-mce")
    );
    assert_eq!(
        value("ring-after"),
        "false",
        "the ringing notification outlived the ringing. {context}"
    );
    assert_eq!(value("answered-lit"), "false", "{context}");
    assert_eq!(
        value("answered-awake"),
        "true",
        "the phone may sleep through a call. {context}"
    );
    assert_eq!(value("ringing-buttons-after"), "false", "{context}");
    assert_eq!(value("hang-up-answered"), "true", "{context}");
    assert_eq!(value("mute-answered"), "true", "{context}");
    assert_eq!(value("mute-tap"), "ok", "{context}");
    assert_eq!(
        value("muted"),
        "true",
        "the microphone switch did not switch the call's microphone off. {context}"
    );
    assert_eq!(
        value("view-opacity"),
        "0",
        "the call's own page, controls and all, is drawn over the call screen. {context}"
    );

    assert_eq!(value("ended"), "ended", "{context}");
    assert_eq!(value("ended-status"), "Call ended", "{context}");
    assert_eq!(
        value("ended-view"),
        "0",
        "the call's page outlived the call. {context}"
    );
    assert!(
        value("revoked").contains("\"msg\":\"remove\""),
        "the microphone was not taken back from the call's page: {}. {context}",
        value("revoked")
    );
    assert_eq!(
        value("popped"),
        "pop;",
        "the call page did not go by itself once the call was over. {context}"
    );
    assert_eq!(
        value("after"),
        "|",
        "the ended call was not let go. {context}"
    );
    assert!(
        value("after-mce")
            .trim_end()
            .ends_with("\"value\":\"none\"},{\"type\":\"s\",\"value\":\"normal\"}]"),
        "mce was not told the call is over: {}. {context}",
        value("after-mce")
    );
    assert_eq!(
        value("after-awake"),
        "false",
        "the phone was kept awake after the call. {context}"
    );

    assert_eq!(value("ring-again"), "ringing", "{context}");
    assert_eq!(
        value("pushes-again"),
        "2",
        "a second call, after the first page had gone, brought up no page. {context}"
    );
    assert_eq!(value("rang-out"), "ended", "{context}");
    assert_eq!(value("missed"), "ended|missed", "{context}");
    assert_eq!(
        value("missed-published"),
        "true",
        "a call that rang out left nothing behind. {context}"
    );
    assert_eq!(
        value("missed-category"),
        "x-nemo.call.missed",
        "a missed call is not in the phone's own category for one. {context}"
    );
    assert_eq!(value("missed-body"), "\u{1f4de} Missed call", "{context}");
    assert_eq!(value("missed-actions"), "default,callBack", "{context}");
    assert_eq!(value("missed-ring"), "false", "{context}");

    assert_eq!(value("ring-third"), "ringing", "{context}");
    assert_eq!(
        value("pushes-third"),
        "3",
        "a call that rang while the last page was on its way out was never \
         shown. {context}"
    );

    assert_eq!(value("popped-third"), "pop;pop;", "{context}");
    assert_eq!(value("ring-fourth"), "ringing", "{context}");
    assert_eq!(
        value("fourth-kept"),
        "ringing|",
        "a call that rang as the last call's page was going was declined \
         when that page went. {context}"
    );
    assert_eq!(
        value("pushes-fourth"),
        "4",
        "a call that rang as the last call's page was going was not shown \
         on a page of its own. {context}"
    );
    assert_eq!(value("fourth-ringing"), "true", "{context}");
    assert_eq!(value("decline-fourth"), "ok", "{context}");
    assert_eq!(value("popped-fourth"), "pop;pop;pop;", "{context}");

    assert_eq!(value("declined-fifth"), "ended", "{context}");
    assert_eq!(value("pushes-fifth"), "5", "{context}");
    assert_eq!(value("fifth-status"), "Declined call", "{context}");
    assert_eq!(
        value("popped-fifth"),
        "pop;pop;pop;pop;",
        "a page pushed for a call already over stayed up. {context}"
    );
    assert_eq!(
        value("after-fifth"),
        "|",
        "a page pushed for a call already over never let it go. {context}"
    );

    assert_eq!(value("ring-sixth"), "ringing", "{context}");
    assert_eq!(
        value("pushes-sixth-ringing"),
        "5",
        "a call that rang over the last call's leaving page was pushed on \
         top of it. {context}"
    );
    assert_eq!(value("declined-sixth"), "ended", "{context}");
    assert_eq!(
        value("pushes-sixth"),
        "6",
        "a call declined while the last call's page was still going never \
         got a page of its own (#110). {context}"
    );
    assert_eq!(value("sixth-status"), "Declined call", "{context}");
    assert_eq!(
        value("popped-sixth"),
        "pop;pop;pop;pop;pop;",
        "the late page for a declined call stayed up. {context}"
    );
    assert_eq!(value("after-sixth"), "|", "{context}");

    assert_eq!(value("ring-seventh"), "ringing", "{context}");
    assert!(
        value("seventh-play").contains("voip_ringtone"),
        "the seventh call did not ring: {}. {context}",
        value("seventh-play")
    );
    assert!(
        !value("seventh-mce-early").contains("ringing"),
        "mce was told the call rings before ngfd had picked its ringtone, \
         which then plays as a call-waiting beep (#98): {}. {context}",
        value("seventh-mce-early")
    );
    assert!(
        value("seventh-mce-late").contains("\"value\":\"ringing\"")
            && value("seventh-mce-late").contains("get_display_status"),
        "with ngfd silent, mce was never told the call rings, or never \
         asked whether the screen is on: {}. {context}",
        value("seventh-mce-late")
    );
    assert_eq!(value("display-on"), "ok", "{context}");
    assert_eq!(
        value("seventh-unlocked")
            .matches("req_tklock_mode_change [{\"type\":\"s\",\"value\":\"unlocked\"}]")
            .count(),
        1,
        "the lock screen was not taken off, once, when the screen came on \
         for a ringing call (#99): {}. {context}",
        value("seventh-unlocked")
    );
    assert_eq!(
        value("seventh-raises"),
        "1",
        "the app was not brought forward once the lock screen was off. {context}"
    );
    assert!(
        !value("declined-seventh-mce").contains("req_tklock_mode_change"),
        "the lock screen was taken off for a call no longer ringing: {}. {context}",
        value("declined-seventh-mce")
    );

    assert_eq!(value("ring-eighth"), "ringing", "{context}");
    assert_eq!(value("eighth-failed"), "ok", "{context}");
    let eighth = value("eighth-play");
    assert_eq!(
        eighth.matches("Play ").count(),
        2,
        "a failed VoIP ringtone was not followed by exactly one other: {eighth}. {context}"
    );
    assert!(
        eighth.contains("{\"type\":\"s\",\"value\":\"ringtone\"},{\"type\":\"a{sv}\",\"value\":{\"type\":\"voip\"}}"),
        "the fallback is not the phone's own ringtone for a VoIP call: {eighth}. {context}"
    );
    assert!(
        value("eighth-stopped").contains("Stop [{\"type\":\"u\",\"value\":77}]"),
        "the fallback ringtone was not stopped with the call: {}. {context}",
        value("eighth-stopped")
    );
}
