//! Missed-call notification, with the real window and chat list: raised for a call that rang here,
//! came during another or while ringing is off (#574); "Call back" waits for core (#575); goes
//! once chat is before reader or call returned (#576); says no more than messages' do (#577).

#![allow(clippy::expect_used, clippy::arithmetic_side_effects)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Nemo.DBus 2.0
    import Nemo.Notifications 1.0
    import 'file://__COMPONENTS__'
    Item {
        id: probe
        property QtObject pageStack: QtObject {
            property var currentPage: null
            property int depth: 0
            property bool busy: false
            function find(func) { return null }
            // Call screen, all a call's end needs of it.
            function push(page) {
                if (('' + page).indexOf('CallPage') < 0) { return null }
                currentPage = screen.createObject(probe)
                return currentPage
            }
            function pop() {}
        }
        Component {
            id: screen
            Item { property bool leaving: false }
        }
        Loader { id: loader }
        Notification { id: phone }
        property var list: null
        property string marked: ''
        Connections {
            target: core
            onCore_event: {
                if (context_id === 0) { probe.marked = '' + JSON.parse(payload_json).msgId }
            }
        }
        function named(node, name) {
            for (var i = 0; i < node.data.length; i++) {
                if (node.data[i].objectName === name) { return node.data[i] }
            }
            return null
        }
        function center() { return named(loader.item, 'callCenter') }
        function load(url) {
            Settings.lastAccountId = 1
            loader.setSource(url, {})
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function openList() {
            list = loader.item.initialPage.createObject(loader.item, {})
            loader.item.chatList = list
            return list && list.chatOnScreen ? 'ok' : 'no-list'
        }
        function noList() { loader.item.chatList = null; return 'ok' }
        function got() { return marked }
        function status() { return core.status }
        function front(on) { named(list, 'notifier').appActive = on === 1; return 'ok' }
        function read(chatId) {
            pageStack.currentPage = { holdsChat: true, accountId: 1, chatId: chatId }
            list.chatOnScreen(chatId)
            return 'ok'
        }
        // Contact page pushed over open chat.
        function cover(chatId) {
            pageStack.currentPage = { accountId: 1, chatId: chatId }
            return 'ok'
        }
        // Chat of another profile, opened over it.
        function otherProfile(chatId) {
            pageStack.currentPage = { holdsChat: true, accountId: 2, chatId: chatId }
            return 'ok'
        }
        function swipe(chatId) {
            phone.notifications().forEach(function (note) {
                if (note.remoteActions[0].arguments[1] === chatId) { note.closeOutside(1) }
            })
            return 'ok'
        }
        function callBack(chatId) { loader.item.placeCall(1, chatId, false); return 'ok' }
        function answer() { center().call.answer(); return 'ok' }
        function decline() { center().call.hang_up(); return 'ok' }
        // Call screen gone, as a moment after the call.
        function leave() { center().page.destroy(); return 'ok' }
        function ringing(on) { Settings.callsRing = on === 1; return 'ok' }
        function choose(on, detail) {
            Settings.notificationsEnabled = on === 1
            Settings.notificationDetail = detail
            return 'ok'
        }
        // One an earlier run left on the phone.
        function leftOver(chatId) {
            var note = Qt.createQmlObject('import Nemo.Notifications 1.0; Notification {}', phone)
            note.summary = 'chat ' + chatId
            note.remoteActions = [{ name: 'default', iface: 'piirit.piirit.Call',
                                    method: 'showChat', arguments: [1, chatId] }]
            note.publish()
            return 'ok'
        }
        // Tap waits on the bus till app takes its name.
        function tapOnceNamed() {
            if (!StubBus.names['piirit.piirit']) { return '' }
            var before = core.status
            StubBus.objects['/call'].callBack(1, 1)
            return before
        }
        function startCore(path) { core.start(path); return core.status.split(':')[0] }
        // Phone takes a tapped one down, then hands tap on.
        function tapped(chatId, method) {
            swipe(chatId)
            StubBus.objects['/call'][method](1, chatId)
            return 'ok'
        }
        function tap(chatId) { return tapped(chatId, 'showChat') }
        function tapCallBack(chatId) { return tapped(chatId, 'callBack') }
        function call() { return center().call.state + ' ' + center().call.chat_id }
        // Missed-call notifications on the phone.
        function missed() {
            return phone.notifications().filter(function (note) {
                return note.remoteActions[0].iface === 'piirit.piirit.Call'
                    && note.remoteActions[0].method === 'showChat'
            }).map(function (note) {
                var loud = note.hints['x-nemo-feedback'] === 'call_exists'
                return note.remoteActions[0].arguments[1] + ': ' + note.summary + '/' + note.body
                    + (loud ? '' : ' quiet')
            }).join(' | ')
        }
        // Chats with a message's notification up, by chat list.
        function told() {
            return phone.notifications().filter(function (note) {
                return note.remoteActions[0].iface === 'piirit.piirit'
            }).map(function (note) { return note.remoteActions[0].arguments[1] }).join(' | ')
        }
    }
";

#[derive(Clone, Copy)]
enum Do {
    /// Script lines for fake, last `mark N` (N from 1, one per `Script`); waits for marker.
    Script(&'static str),
    Call(&'static str, &'static [i32]),
    /// `missed()` once all is quiet.
    Look,
    /// `told()` likewise.
    LookTold,
}

/// Plays steps with core up and chat list open; answers each `Look`.
fn looks(name: &str, steps: &[Do]) -> Vec<String> {
    let temp = common::temp_tree(name);
    let tree = common::qml_tree_without_enter_key();
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let script = temp.join("script");
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    std::env::set_var("PIIRIT_FAKE_SCRIPT", &script);
    std::env::set_var("PIIRIT_FAKE_REQUESTS", "3");
    std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1");
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let keep = std::rc::Rc::clone(&seen);
    let steps = steps.to_vec();
    window(&tree, SERVER, move |plan, call| {
        plan.until(1, 30, move |_| call("status", &[]) == "ready");
        plan.after(0, move || assert_eq!(call("openList", &[]), "ok"));
        plan.after(0, move || drop(call("front", &[0.into()])));
        let mut marks = 0;
        for step in steps {
            match step {
                Do::Script(lines) => {
                    marks += 1;
                    let at = script.clone();
                    plan.after(0, move || {
                        let beside = at.with_extension("next");
                        std::fs::write(&beside, lines).expect("write the script");
                        std::fs::rename(&beside, &at).expect("hand the script over");
                    });
                    let mark = marks.to_string();
                    plan.until(1, 30, move |_| call("got", &[]) == mark);
                }
                Do::Call(name, args) => plan.after(1, move || {
                    let args: Vec<QVariant> = args.iter().map(|arg| (*arg).into()).collect();
                    assert_eq!(call(name, &args), "ok", "{name}");
                }),
                Do::Look | Do::LookTold => {
                    let keep = std::rc::Rc::clone(&keep);
                    let what = if matches!(step, Do::Look) {
                        "missed"
                    } else {
                        "told"
                    };
                    plan.after(1, move || keep.borrow_mut().push(call(what, &[])));
                }
            }
        }
    });
    seen.take()
}

type Ask = &'static dyn Fn(&str, &[QVariant]) -> String;

/// Real window over fake core, `steps` planned.
fn window(tree: &std::path::Path, server: &str, steps: impl FnOnce(&mut common::Plan, Ask)) {
    piirit_shim::register_qml_types();
    common::register_cover_enum();
    common::register_dbus_enum();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.add_import_path(common::stubs_dir().to_string_lossy().into_owned().into());
    engine.set_object_property("core".into(), core_box.pinned());
    // Window starts core with it, as on the phone.
    engine.set_property("rpcServerPath".into(), QString::from(server).into());
    let components = tree.join("components").display().to_string();
    let probe = PROBE_QML.replace("__COMPONENTS__", &components);
    engine.load_data(probe.as_str().into());
    let engine_handle = engine.handle();
    // One window per process, asked for as long as test runs.
    let ask: Ask = Box::leak(Box::new(move |name: &str, args: &[QVariant]| {
        let answer = engine_handle.invoke_method(name.into(), args);
        QString::from_qvariant(answer)
            .unwrap_or_default()
            .to_string()
    }));
    let root = format!("file://{}", tree.join("piirit.qml").display());
    let mut plan = common::Plan::default();
    plan.after_busy(0, move || {
        assert_eq!(ask("load", &[QString::from(root.as_str()).into()]), "ok");
    });
    steps(&mut plan, ask);
    plan.after(0, move || engine_handle.quit());
    plan.run();
    engine.exec();
}

const SERVER: &str = env!("CARGO_BIN_EXE_fake-core-server");

const NOTED: &str = ": 📞 Missed call";

#[test]
fn a_call_that_did_not_ring_here_is_announced_as_missed() {
    let seen = looks(
        "missed-unrung",
        &[
            // Chat 1 rings. Chat 2 calls meanwhile, gives up.
            Do::Script("call 1\ncall 2\nmark 1\n"),
            Do::Script("giveup 102\nmark 2\n"),
            Do::Look,
            Do::Call("decline", &[]),
            Do::Look,
            Do::Call("ringing", &[0]),
            Do::Script("call 4\ngiveup 103\nmark 3\n"),
            Do::Look,
            // Phone offline then: nothing else says it.
            Do::Script("late 5\ngiveup 104\nmark 4\n"),
            Do::Look,
            // Ringing on: message says it, but only on its own profile's list.
            Do::Call("ringing", &[1]),
            Do::Call("noList", &[]),
            Do::Script("late 7\ngiveup 105\nmark 5\n"),
            Do::Look,
        ],
    );
    assert_eq!(
        seen,
        [
            "2: chat 2/📞 Missed call",
            "2: chat 2/📞 Missed call",
            "2: chat 2/📞 Missed call | 4: chat 4/📞 Missed call",
            "2: chat 2/📞 Missed call | 4: chat 4/📞 Missed call | 5: chat 5/📞 Missed call",
            "2: chat 2/📞 Missed call | 4: chat 4/📞 Missed call | 5: chat 5/📞 Missed call \
             | 7: chat 7/📞 Missed call",
        ]
    );
}

#[test]
fn a_call_nobody_missed_or_told_already_is_not_announced() {
    let seen = looks(
        "missed-not",
        &[
            Do::Script("call 1\ncall 2\nmark 1\n"),
            // Declined on another device.
            Do::Script("refuse 102\nmark 2\n"),
            Do::Look,
            // Rang out while phone was offline: announced as message.
            Do::Script("late 4\ngiveup 103\nmark 3\n"),
            Do::Look,
            // Request; muted.
            Do::Script("call 3\ngiveup 104\nmute 5\ncall 5\ngiveup 105\nmark 4\n"),
            Do::Look,
            Do::Call("decline", &[]),
            // Muted one that rang.
            Do::Script("call 5\nmark 5\n"),
            Do::Script("giveup 106\nmark 6\n"),
            Do::Look,
            // Chat before reader, ringing off: its row says it.
            Do::Call("leave", &[]),
            Do::Call("ringing", &[0]),
            Do::Call("front", &[1]),
            Do::Call("read", &[2]),
            Do::Script("call 2\ngiveup 107\nmark 7\n"),
            Do::Look,
        ],
    );
    assert_eq!(seen, ["", "", "", "", ""]);
}

#[test]
fn the_notification_goes_once_the_chat_is_read_or_the_call_returned() {
    let seen = looks(
        "missed-goes",
        &[
            Do::Script("call 1\nmark 1\n"),
            Do::Script("giveup 101\nmark 2\n"),
            Do::Look,
            Do::Call("leave", &[]),
            // Another chat; this one, app not in front; in front.
            Do::Call("read", &[2]),
            Do::Call("read", &[1]),
            Do::Look,
            Do::Call("front", &[1]),
            Do::Look,
            Do::Call("read", &[2]),
            Do::Script("call 1\nmark 3\n"),
            Do::Script("giveup 102\nmark 4\n"),
            Do::Look,
            Do::Call("callBack", &[1]),
            Do::Look,
        ],
    );
    let noted = "1: chat 1/📞 Missed call";
    assert_eq!(seen, [noted, noted, "", noted, ""]);
}

#[test]
fn a_call_missed_under_a_page_over_its_chat_is_announced_till_reader_is_back() {
    let seen = looks(
        "missed-covered",
        &[
            Do::Call("ringing", &[0]),
            Do::Call("front", &[1]),
            Do::Call("read", &[2]),
            Do::Call("cover", &[2]),
            Do::Script("call 2\ngiveup 101\nmark 1\n"),
            Do::Look,
            // Away and back: still covered.
            Do::Call("front", &[0]),
            Do::Call("front", &[1]),
            Do::Look,
            Do::Call("read", &[2]),
            Do::Look,
            // Another chat's, with this one open; same number in another profile.
            Do::Script("call 4\ngiveup 102\nmark 2\n"),
            Do::Call("otherProfile", &[2]),
            Do::Script("call 2\ngiveup 103\nmark 3\n"),
            Do::Look,
        ],
    );
    let noted = "2: chat 2/📞 Missed call";
    let both = "4: chat 4/📞 Missed call | 2: chat 2/📞 Missed call";
    assert_eq!(seen, [noted, noted, "", both]);
}

#[test]
fn a_call_from_while_offline_is_told_once_under_a_page_over_its_chat() {
    let seen = looks(
        "missed-late-covered",
        &[
            Do::Call("ringing", &[1]),
            Do::Call("front", &[1]),
            Do::Call("read", &[2]),
            // In sight: its row says it.
            Do::Script("late 2\ngiveup 101\nmark 1\n"),
            Do::Look,
            Do::LookTold,
            // Covered, another chat, background: core's message is notified, call's own not.
            Do::Call("cover", &[2]),
            Do::Script("late 2\ngiveup 102\nmark 2\n"),
            Do::LookTold,
            Do::Script("late 1\ngiveup 103\nmark 3\n"),
            Do::Look,
            Do::LookTold,
            Do::Call("swipe", &[1]),
            Do::Call("swipe", &[2]),
            Do::Call("front", &[0]),
            Do::Script("late 2\ngiveup 104\nmark 4\n"),
            Do::Look,
            Do::LookTold,
        ],
    );
    assert_eq!(seen, ["", "", "2", "", "2 | 1", "", "2"]);
}

#[test]
fn a_call_missed_during_another_stays_announced_as_the_call_screen_leaves() {
    let seen = looks(
        "missed-call-leaves",
        &[
            Do::Call("front", &[1]),
            Do::Script("call 1\ncall 2\nmark 1\n"),
            Do::Script("giveup 102\nmark 2\n"),
            Do::Call("decline", &[]),
            // Chat below comes up, call screen not gone yet.
            Do::Call("read", &[2]),
            Do::Look,
            Do::Call("leave", &[]),
            Do::Call("read", &[2]),
            Do::Look,
        ],
    );
    assert_eq!(seen, ["2: chat 2/📞 Missed call", ""]);
}

#[test]
fn no_details_leaves_a_swiped_away_one_down() {
    let seen = looks(
        "missed-swiped",
        &[
            Do::Script("call 1\nmark 1\n"),
            Do::Script("giveup 101\nmark 2\n"),
            Do::Script("call 2\nmark 3\n"),
            Do::Script("giveup 102\nmark 4\n"),
            Do::Call("swipe", &[1]),
            Do::Look,
            Do::Call("choose", &[1, 2]),
            Do::Look,
        ],
    );
    assert_eq!(
        seen,
        [
            "2: chat 2/📞 Missed call".to_owned(),
            format!("2{NOTED}/ quiet")
        ]
    );
}

#[test]
fn answering_the_next_call_takes_the_missed_one_down() {
    let seen = looks(
        "missed-answered",
        &[
            // From before app was closed.
            Do::Call("leftOver", &[1]),
            Do::Script("call 1\nmark 1\n"),
            Do::Look,
            Do::Call("answer", &[]),
            Do::Look,
        ],
    );
    assert_eq!(seen, ["1: chat 1/ quiet", ""]);
}

#[test]
fn a_missed_call_says_no_more_than_messages_may() {
    let seen = looks(
        "missed-detail",
        &[
            Do::Script("call 1\nmark 1\n"),
            Do::Script("giveup 101\nmark 2\n"),
            Do::Look,
            Do::Call("choose", &[1, 2]),
            Do::Look,
            Do::Script("call 2\nmark 3\n"),
            Do::Script("giveup 102\nmark 4\n"),
            Do::Look,
            Do::Call("choose", &[0, 0]),
            Do::Look,
            Do::Script("call 2\nmark 5\n"),
            Do::Script("giveup 103\nmark 6\n"),
            Do::Look,
        ],
    );
    assert_eq!(
        seen,
        [
            "1: chat 1/📞 Missed call".to_owned(),
            format!("1{NOTED}/ quiet"),
            format!("1{NOTED}/ quiet | 2{NOTED}/"),
            String::new(),
            String::new(),
        ]
    );
}

#[test]
fn call_back_places_the_call_when_the_tap_started_the_app() {
    let temp = common::temp_tree("missed-call-back");
    let tree = common::qml_tree_without_enter_key();
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    let seen = std::rc::Rc::new(std::cell::RefCell::new((String::new(), String::new())));
    let keep = std::rc::Rc::clone(&seen);
    // No core till the tap, however fast this machine starts one.
    window(&tree, "/no/such/core", move |plan, call| {
        let tapped = std::rc::Rc::clone(&keep);
        plan.poll(std::time::Duration::from_millis(1), 20_000, move |_| {
            let status = call("tapOnceNamed", &[]);
            tapped.borrow_mut().0.clone_from(&status);
            !status.is_empty()
        });
        // Asked till taken: window's own try has to fail first.
        plan.poll(std::time::Duration::from_millis(10), 1_000, move |_| {
            let server = QString::from(SERVER);
            call("startCore", &[server.into()]) == "ready"
        });
        plan.after(2, move || keep.borrow_mut().1 = call("call", &[]));
    });
    let (tapped, placed) = seen.take();
    assert_ne!(tapped, "ready");
    assert!(
        placed.ends_with(" 1") && !placed.starts_with("ended"),
        "tapped with core {tapped}; two seconds later: {placed}"
    );
}

#[test]
fn a_tap_during_a_call_keeps_the_notification_for_after() {
    let seen = looks(
        "missed-tapped-busy",
        &[
            Do::Script("call 1\ncall 2\nmark 1\n"),
            Do::Script("giveup 102\nmark 2\n"),
            Do::Call("tap", &[2]),
            Do::Look,
            Do::Call("tapCallBack", &[2]),
            Do::Look,
            Do::Call("decline", &[]),
            Do::Call("tapCallBack", &[2]),
            Do::Look,
        ],
    );
    let kept = "2: chat 2/📞 Missed call quiet";
    assert_eq!(seen, [kept, kept, ""]);
}
