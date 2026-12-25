//! Notifications phone still holds from before a restart or profile switch are taken over by
//! next chat list: next message counts up on same one, chat opened takes it down, "Show
//! notifications" off takes all profiles' down (#491). "No details" rewords shown ones at once,
//! silently (#467). Call's notification is nobody's here.
//!
//! Home screen is stub's `Phone.js`; what real one gives back (`notifications()`): phone only.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Nemo.Notifications 1.0
    import 'file://__COMPONENTS__'
    Item {
        property QtObject pageStack: QtObject { property bool busy: false }
        property Item notifier: null
        Loader { id: loader }
        Notification { id: phone }
        Notification { id: missed; summary: 'Cy' }

        function call() {
            missed.remoteActions = [{ name: 'default', iface: 'piirit.piirit.Call',
                                      method: 'showChat', arguments: [1, 5] }]
            missed.publish()
            return 'ok'
        }
        // Newer one than chat's first, as older versions left.
        function older(accountId, chatId, summary, count) {
            var note = Qt.createQmlObject('import Nemo.Notifications 1.0; Notification {}', phone)
            note.summary = summary
            note.itemCount = count
            note.remoteActions = [{ name: 'default', iface: 'piirit.piirit',
                                    method: 'openChat', arguments: [accountId, chatId] }]
            note.setHintValue('x-nemo-feedback', 'chat,chat_exists')
            note.setHintValue('x-nemo-display-on', 'true')
            note.publish()
            return 'ok'
        }
        function swipe(accountId, chatId) {
            phone.notifications().forEach(function (note) {
                if (note.remoteActions[0].arguments.join() === [accountId, chatId].join()
                        && note !== missed && note.summary !== 'Cy') {
                    note.closeOutside(1)
                }
            })
            return 'ok'
        }
        // New page as after a start or profile switch; old one's notes die with it.
        function load(url, accountId) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: accountId })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            notifier = findIn(loader.item, 'notifier')
            notifier.appActive = true
            return notifier ? 'ok' : 'no-notifier'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function arrived(chatId, name, text) {
            notifier.arrived(chatId, name, '', text, '/' + name + '.png')
            return 'ok'
        }
        function restated(chatId, name, text) {
            notifier.restated(chatId, name, '', text, 1)
            return 'ok'
        }
        function open(chatId) { loader.item.chatOnScreen(chatId); return 'ok' }
        function detail(level) { Settings.notificationDetail = level; return 'ok' }
        function off() { Settings.notificationsEnabled = false; return 'ok' }
        // What phone holds: profile:chat xcount, words, picture, whether last publish was heard.
        function held() {
            return phone.notifications().map(function (note) {
                var target = note.remoteActions[0].arguments
                return target.join(':') + ' x' + note.itemCount + ' ' + note.summary + '/'
                    + note.body + ' ' + note.icon + ({ 'chat,chat_exists,true': ' loud',
                         'communication_led,false': '', ',': '' }[[note.hints['x-nemo-feedback'],
                        note.hints['x-nemo-display-on']].join()])
            }).join(' | ')
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_new_chat_list_takes_over_what_the_phone_still_shows() {
    let temp = common::temp_tree("notifications-taken-over");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1,2");
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    let components =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components");
    engine.load_data(QByteArray::from(
        PROBE_QML
            .replace("__COMPONENTS__", &components.display().to_string())
            .as_str(),
    ));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: called inside `exec()`; engine outlives it.
    let call = move |name: &str, args: &[QVariant]| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), args))
            .map(|text| text.to_string())
            .unwrap_or_default()
    };
    let text = |value: &str| QVariant::from(QString::from(value));
    let page = text(&common::page_url("ChatListPage.qml"));

    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let keep = std::rc::Rc::clone(&seen);
    let mut plan = common::Plan::default();
    plan.after(1, move || {
        let look = |step: &'static str| keep.borrow_mut().push((step, call("held", &[])));
        call("call", &[]);
        assert_eq!(call("load", &[page.clone(), 1.into()]), "ok");
        call("arrived", &[5.into(), text("Ada"), text("one")]);
        call("arrived", &[6.into(), text("Bo"), text("hello")]);
        look("two chats");
        // Restart: same profile's list anew.
        assert_eq!(call("load", &[page.clone(), 1.into()]), "ok");
        call("arrived", &[5.into(), text("Ada"), text("two")]);
        look("one more message");
        assert_eq!(call("load", &[page.clone(), 1.into()]), "ok");
        call("open", &[6.into()]);
        look("chat opened");
        assert_eq!(call("load", &[page.clone(), 1.into()]), "ok");
        call("restated", &[5.into(), text("Ada"), text("edited")]);
        look("message edited");
        call("older", &[1.into(), 5.into(), text("Ada again"), 3.into()]);
        assert_eq!(call("load", &[page.clone(), 1.into()]), "ok");
        call("arrived", &[5.into(), text("Ada"), text("three")]);
        look("two for one chat");
        // Other profile, its chat 5 another chat.
        assert_eq!(call("load", &[page.clone(), 2.into()]), "ok");
        call("arrived", &[5.into(), text("Di"), text("hey")]);
        look("other profile");
        // Other profile's swiped away: stays so.
        call("older", &[1.into(), 9.into(), text("Eli"), 3.into()]);
        assert_eq!(call("load", &[page.clone(), 2.into()]), "ok");
        call("arrived", &[5.into(), text("Di"), text("hey you")]);
        call("swipe", &[1.into(), 9.into()]);
        call("detail", &[1.into()]);
        look("sender only");
        call("detail", &[2.into()]);
        look("no details");
        call("detail", &[0.into()]);
        look("details again");
        call("off", &[]);
        look("off");
        unsafe { (*engine_ptr).quit() }
    });
    plan.run();
    engine.exec();

    let missed = "1:5 x1 Cy/ ";
    let shown = |notes: &str| format!("{missed}{notes}");
    assert_eq!(
        *seen.borrow(),
        [
            (
                "two chats",
                shown(" | 1:5 x1 Ada/one /Ada.png loud | 1:6 x1 Bo/hello /Bo.png loud")
            ),
            (
                "one more message",
                shown(" | 1:5 x2 Ada/two /Ada.png loud | 1:6 x1 Bo/hello /Bo.png loud")
            ),
            ("chat opened", shown(" | 1:5 x2 Ada/two /Ada.png loud")),
            ("message edited", shown(" | 1:5 x1 Ada/edited /Ada.png")),
            (
                "two for one chat",
                shown(" | 1:5 x4 Ada/three /Ada.png loud")
            ),
            (
                "other profile",
                shown(" | 1:5 x4 Ada/three /Ada.png loud | 2:5 x1 Di/hey /Di.png loud")
            ),
            (
                "sender only",
                shown(
                    " | 1:5 x4 Ada/4 new message(s) /Ada.png | 2:5 x2 Di/2 new message(s) /Di.png"
                )
            ),
            (
                "no details",
                shown(" | 1:5 x4 4 new message(s)/  | 2:5 x2 2 new message(s)/ ")
            ),
            (
                "details again",
                shown(" | 1:5 x4 4 new message(s)/  | 2:5 x2 2 new message(s)/ ")
            ),
            ("off", shown("")),
        ]
    );
}

/// What a test does once chat list is up.
#[derive(Clone, Copy)]
enum Do {
    /// Script lines for fake.
    Script(&'static str),
    /// Swiped away: that chat's.
    Swipe(i32),
    /// What `left_behind_counting` holds.
    Release,
}

/// Phone's notifications of an earlier run, one per `chats`, core up long before chat list.
/// `before`: script lines from while app was away. Answers what phone holds with list up, then
/// after each of `steps`.
fn left_behind(
    name: &str,
    off: bool,
    chats: &[(i32, &str)],
    before: &str,
    steps: &[Do],
) -> Vec<String> {
    left_behind_counting(name, off, chats, 3, before, "", steps)
}

/// As `left_behind`, `count` messages on each notification. `held`: core's answer to that waits
/// for `Do::Release`.
fn left_behind_counting(
    name: &str,
    off: bool,
    chats: &[(i32, &str)],
    count: i32,
    before: &str,
    held: &str,
    steps: &[Do],
) -> Vec<String> {
    let temp = common::temp_tree(name);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let script = temp.join("script");
    // Whole at once: fake takes file as soon as it is there.
    let write = {
        let whole = temp.join("script.part");
        let script = script.clone();
        move |lines: &str| {
            std::fs::write(&whole, lines).expect("write the script");
            std::fs::rename(&whole, &script).expect("drop the script");
        }
    };
    write(before);
    let gate = temp.join("hold");
    if !held.is_empty() {
        std::fs::write(&gate, held).expect("write hold");
    }
    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_SCRIPT", &script);
        std::env::set_var("PIIRIT_FAKE_HOLD", &gate);
        // Reader's own, in chat 2.
        std::env::set_var("PIIRIT_FAKE_OWN_MESSAGES", "10");
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    let components =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components");
    engine.load_data(QByteArray::from(
        PROBE_QML
            .replace("__COMPONENTS__", &components.display().to_string())
            .as_str(),
    ));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: called inside `exec()`; engine outlives it.
    let call = move |name: &str, args: &[QVariant]| unsafe {
        QString::from_qvariant((*engine_ptr).invoke_method(name.into(), args))
            .map(|text| text.to_string())
            .unwrap_or_default()
    };
    let text = |value: &str| QVariant::from(QString::from(value));
    let page = text(&common::page_url("ChatListPage.qml"));

    for (chat, name) in chats {
        call(
            "older",
            &[1.into(), (*chat).into(), text(name), count.into()],
        );
    }
    if off {
        call("off", &[]);
    }
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let keep = std::rc::Rc::clone(&seen);
    let mut plan = common::Plan::default();
    let core_box = std::rc::Rc::new(core_box);
    let core = std::rc::Rc::clone(&core_box);
    plan.until(1, 20, move |_| common::ready(&core));
    plan.after(2, move || {
        assert_eq!(call("load", &[page, 1.into()]), "ok");
    });
    let write = std::rc::Rc::new(write);
    let mut waiting = !held.is_empty();
    for &next in steps {
        let kept = std::rc::Rc::clone(&keep);
        let write = std::rc::Rc::clone(&write);
        let gate = gate.clone();
        let step = move || {
            kept.borrow_mut().push(call("held", &[]));
            match next {
                Do::Script(lines) => write(lines),
                Do::Release => std::fs::remove_file(&gate).expect("let answer go"),
                Do::Swipe(chat) => drop(call("swipe", &[1.into(), chat.into()])),
            }
        };
        // Never settled while an answer is held.
        if waiting {
            plan.after_busy(2, step);
        } else {
            plan.after(2, step);
        }
        waiting = waiting && !matches!(next, Do::Release);
    }
    plan.after(2, move || {
        keep.borrow_mut().push(call("held", &[]));
        unsafe { (*engine_ptr).quit() }
    });
    plan.run();
    engine.exec();
    seen.take()
}

/// Chat 2 has a message unread, 5 too (muted, archived), 1 read elsewhere, 9 deleted.
const CHATS: &[(i32, &str)] = &[(1, "Bo"), (2, "Ada"), (5, "Cy"), (9, "Eli")];
const AWAY: &str = "arrive 2 See you\nmute 5\narchive 5\narrive 5 Later\n";

#[test]
fn what_was_read_while_the_app_was_away_leaves_the_phone() {
    let seen = left_behind(
        "notifications-left-behind",
        false,
        CHATS,
        AWAY,
        &[
            Do::Script("arrive 2 Now\ndelete 103\n"),
            Do::Script("draft 2 Hm\n"),
        ],
    );
    // Count of what is unread now: chat 2's first; reader's draft there never said.
    let left = "1:2 x1 chat 2/Ada Lovelace: See you  | 1:5 x3 Cy/  loud";
    assert_eq!(seen, ["1:2 x3 Ada/  loud | 1:5 x3 Cy/  loud", left, left]);
}

#[test]
fn a_start_with_notifications_off_clears_what_is_left() {
    let seen = left_behind(
        "notifications-left-off",
        true,
        CHATS,
        AWAY,
        &[Do::Script("arrive 2 Now\n")],
    );
    assert_eq!(seen, ["", ""]);
}

/// Reply to reader left up, in a muted group; `older` says no words, so none may show.
#[test]
fn a_muted_groups_reply_taken_over_never_says_another_message() {
    let seen = left_behind(
        "notifications-left-muted",
        false,
        &[(2, "Ada")],
        "mute 2\nanswer 2 10\n",
        &[
            Do::Script("arrive 2 Not for you\nedit 102 Not for you either\n"),
            // Reply since, deleted again.
            Do::Script("answer 2 10\n"),
            Do::Script("delete 103\n"),
            Do::Script("delete 101\n"),
        ],
    );
    let left = "1:2 x3 Ada/  loud";
    // The one of two unread messages which is a reply.
    let own = "1:2 x2 chat 2/Ada Lovelace: message 101 ";
    let next = "1:2 x3 chat 2/Ada Lovelace: message 103  loud";
    assert_eq!(seen, [left, own, next, own, ""]);
}

#[test]
fn a_deleted_reply_taken_over_in_a_muted_group_leaves_though_others_are_unread() {
    let seen = left_behind(
        "notifications-left-deleted",
        false,
        &[(2, "Ada")],
        // 101: reply as well, marked read by archiving. 103: the one up.
        "answer 2 10\narchive 2\narrive 2 Before\nanswer 2 10\nmute 2\n",
        &[
            Do::Script("arrive 2 Not for you\n"),
            Do::Script("delete 103\n"),
        ],
    );
    let left = "1:2 x3 Ada/  loud";
    assert_eq!(seen, [left, left, ""]);
}

/// 101 swiped away, 102 announced after it: notification counts one.
#[test]
fn a_reply_swiped_away_before_the_restart_is_not_said_when_the_next_is_deleted() {
    let seen = left_behind_counting(
        "notifications-swiped-restart",
        false,
        &[(2, "Ada")],
        1,
        "answer 2 10\nanswer 2 10\nmute 2\n",
        "",
        &[
            Do::Script("edit 102 See you at 6\n"),
            Do::Script("delete 102\n"),
        ],
    );
    let left = "1:2 x1 Ada/  loud";
    let edited = "1:2 x1 chat 2/Ada Lovelace: See you at 6 ";
    assert_eq!(seen, [left, edited, ""]);
}

/// 101 up, 102 arrives before the takeover is read: both told of.
#[test]
fn a_reply_that_comes_as_the_list_starts_does_not_push_out_the_one_up() {
    let seen = left_behind_counting(
        "notifications-left-and-new",
        false,
        &[(2, "Ada")],
        1,
        "answer 2 10\nmute 2\n",
        "get_chatlist_entries",
        &[
            Do::Script("answer 2 10\n"),
            Do::Release,
            Do::Script("delete 102\n"),
        ],
    );
    let up = "1:2 x1 Ada/  loud";
    let new = "1:2 x2 chat 2/Ada Lovelace: message 102  loud";
    let own = "1:2 x1 chat 2/Ada Lovelace: message 101 ";
    assert_eq!(seen, [up, up, new, own]);
}

#[test]
fn a_message_swiped_away_is_not_said_again_when_the_next_is_deleted() {
    let seen = left_behind(
        "notifications-swiped",
        false,
        &[],
        "",
        &[
            Do::Script("arrive 4 Private\n"),
            Do::Swipe(4),
            Do::Script("arrive 4 Oops\n"),
            Do::Script("delete 102\n"),
        ],
    );
    let up = |words: &str| format!("1:4 x1 chat 4/{words}  loud");
    assert_eq!(
        seen,
        [
            String::new(),
            up("Private"),
            String::new(),
            up("Oops"),
            String::new()
        ]
    );
}
