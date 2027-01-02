//! Message info (#248): menu opens the page; times, error, who read it and when, all live.
//!
//! Not covered: how it looks, and Silica's date wording (stubbed).

#![allow(clippy::expect_used)]

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    import Piirit 1.0
    Item {
        id: probe
        property string log: ''
        property QtObject pageStack: QtObject {
            function push(page, properties) {
                var name = ('' + page).split('/').pop()
                probe.log += name + (properties.personId ? ' of ' + properties.personId : '') + '|'
                if (name !== 'MessageInfoPage.qml') { return null }
                opened.setSource(page, properties)
                return opened.item
            }
        }
        ChatInfo { id: elsewhere; account_id: 1; chat_id: 2 }
        function rename(id, name) { elsewhere.rename_contact(id, name) }
        Loader { id: chat; width: 540; height: 960 }
        Loader { id: opened; width: 540; height: 960 }
        function load(url, chatId) {
            opened.setSource('', {})
            chat.setSource('', {})
            chat.setSource(url, { accountId: 1, chatId: chatId, status: PageStatus.Active })
            return chat.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function all(node, wanted, out) {
            if (!node) { return out }
            if (wanted(node)) { out.push(node) }
            var kids = node.children
            for (var i = 0; kids && i < kids.length; i++) { all(kids[i], wanted, out) }
            return out
        }
        function named(node, name) {
            return all(node, function(one) { return one.objectName === name }, [])
        }
        function get(name, property) {
            var found = named(opened.item, name)
            return found.length > 0 ? '' + found[0][property] : 'missing:' + name
        }
        /// Info picked in the message's menu.
        function info(messageId) {
            var row = named(chat.item, 'messageRow').filter(function(one) {
                var shown = named(one, 'messageDelegate')[0]
                return shown && shown.messageId === messageId
            })[0]
            if (!row) { return 'missing' }
            row.openMenu()
            // Row full: behind the dots (its other view is there, unseen).
            var dots = named(row.menu, 'moreItem')[0]
            if (dots) { row.menu.tap(dots) }
            row.menu.tap(named(row.menu, 'infoItem')[0])
            return 'ok'
        }
        function said() { return probe.log }
        function tapPerson(id) { named(opened.item, 'reader' + id)[0].clicked() }
        /// Shown lines, then people: name, time read.
        function facts() {
            var out = []
            ;['sentItem', 'receivedItem'].forEach(function(name) {
                var line = named(opened.item, name)[0]
                if (line && line.visible) { out.push(line.label + ' ' + line.value) }
            })
            ;['failure', 'readBy'].forEach(function(name) {
                var line = named(opened.item, name)[0]
                if (line && line.visible) { out.push(line.text) }
                if (name === 'failure' && line && line.textFormat !== Text.PlainText) {
                    out.push('read as markup')
                }
            })
            if (!opened.item) { return 'no page' }
            named(opened.item, 'readerList')[0].forceLayout()
            return out.concat(all(opened.item, function(one) {
                return /^reader\d+$/.test(one.objectName)
            }, []).sort(function(a, b) { return a.y - b.y }).map(function(one) {
                return one.displayName + ' ' + named(one, 'readAt')[0].text
            })).join('; ')
        }
    }
";

/// Peers' doings, as `State::script` in the fake core reads them.
fn script(qml: &common::probe::Qml, path: &std::path::Path, lines: &str) {
    // Whole at once: fake core reads it as soon as it is there.
    let draft = path.with_extension("draft");
    std::fs::write(&draft, lines).expect("write the script");
    std::fs::rename(&draft, path).expect("hand the script over");
    qml.record("scripted", lines);
}

/// `facts` under `label`, once they say `wanted` (or tries ran out).
fn shows(probe: &mut Probe, label: &'static str, wanted: &'static str) {
    probe.until(1, 6, move |qml, last| {
        let facts = call!(qml, "facts");
        if facts != wanted && !last {
            return false;
        }
        qml.record(label, facts);
        true
    });
}

/// Info picked for `message`, once its row is there.
fn pick(probe: &mut Probe, message: i32) {
    probe.until(1, 6, move |qml, last| {
        call!(qml, "info", message) == "ok" || last
    });
}

#[test]
#[allow(clippy::too_many_lines)]
fn the_message_menu_opens_times_and_readers() {
    // Times below as in Greenwich.
    std::env::set_var("TZ", "UTC");
    let tree = common::qml_tree_without_enter_key();
    let conversation = common::page_url_in(&tree, "ConversationPage.qml");
    let mut probe = Probe::new("message-info")
        // Group (chat 2): own message 10. Chat 1, own channel: own 1, Ada's 2.
        .env("PIIRIT_FAKE_CROWD", "2")
        .env("PIIRIT_FAKE_OWN_MESSAGES", "10,1")
        .env("PIIRIT_FAKE_OWN_CHANNELS", "1");
    let happenings = probe.temp().join("script");
    let refusal = probe.temp().join("refuse");
    let exit = probe.temp().join("exit");
    probe = probe
        .env("PIIRIT_FAKE_SCRIPT", &happenings)
        .env("PIIRIT_FAKE_FAIL_ONCE", &refusal)
        .env("PIIRIT_FAKE_EXIT_ONCE", &exit)
        .core()
        .stubs()
        .load(PROBE_QML)
        .start();

    let page = conversation.clone();
    probe.after(1, move |qml| {
        qml.record("load", call!(qml, "load", page, 2));
    });
    pick(&mut probe, 10);
    shows(&mut probe, "unread", UNREAD);

    // Another message's reader first: nothing to do with this page.
    let path = happenings.clone();
    probe.after(0, move |qml| {
        script(
            qml,
            &path,
            "receipt 1 10 1700000000\nreceipt 10 1000 1700092860\nreceipt 10 10 1700090060",
        );
    });
    shows(&mut probe, "read", READ);

    probe.after(0, |qml| {
        // Stranger to this page first: not asked again for.
        call!(qml, "rename", 4242, "Nobody");
        call!(qml, "rename", 10, "Zed");
    });
    shows(&mut probe, "renamed", RENAMED);

    // No 1:1 chat with them: their page, as on the members page.
    probe.after(0, |qml| {
        call!(qml, "tapPerson", 1000);
    });
    probe.until(1, 6, |qml, last| {
        let said = call!(qml, "said");
        if !said.contains("ContactPage.qml of 1000") && !last {
            return false;
        }
        qml.record(
            "person",
            format!("{said} {}", call!(qml, "get", "reader1000", "menuOpen")),
        );
        true
    });

    let path = happenings.clone();
    probe.after(0, move |qml| {
        script(qml, &path, "fail 10 No room <b>there</b>");
    });
    shows(&mut probe, "failed", FAILED);

    // Core dies; the next one knows no readers.
    probe.after(0, move |qml| {
        std::fs::write(&exit, "").expect("ask core to exit");
        call!(qml, "rename", 4242, "Nobody");
    });
    shows(&mut probe, "restarted", UNREAD);

    // First answer fails: core's words, no made-up times.
    probe.after(0, move |_| {
        std::fs::write(&refusal, "get_message_read_receipts").expect("ask for a failure");
    });
    pick(&mut probe, 10);
    probe.until(1, 6, |qml, last| {
        let shown = call!(qml, "get", "errorBanner", "visible");
        if shown != "true" && !last {
            return false;
        }
        qml.record("unanswered", format!("{shown} {}", call!(qml, "facts")));
        true
    });

    // Ada's message: no readers, core hears of none. Deleted while shown: facts stay, core (which
    // would refuse) not asked.
    probe.after(0, move |qml| {
        qml.record("load-other", call!(qml, "load", conversation, 1));
    });
    pick(&mut probe, 2);
    shows(&mut probe, "received", RECEIVED);

    // Own in own channel, read: not told.
    let path = happenings.clone();
    probe.after(0, move |qml| {
        script(qml, &path, "receipt 1 10 1700000060\ndelete 2");
    });
    probe.after(1, |qml| qml.record("deleted", call!(qml, "facts")));
    pick(&mut probe, 1);
    shows(&mut probe, "channel", CHANNEL);
    let path = happenings;
    probe.after(0, move |qml| {
        script(qml, &path, "receipt 1 1000 1700000070");
    });
    probe.after(1, |qml| {
        qml.record("channel-read", call!(qml, "facts"));
    });

    probe.run();

    let steps = format!("{:?}", probe.steps());
    for (label, wanted) in [
        ("load", "ok"),
        ("unread", UNREAD),
        ("read", READ),
        ("renamed", RENAMED),
        (
            "person",
            "MessageInfoPage.qml|ContactPage.qml of 1000| false",
        ),
        ("failed", FAILED),
        ("restarted", UNREAD),
        ("unanswered", "true "),
        ("load-other", "ok"),
        ("received", RECEIVED),
        ("deleted", RECEIVED),
        ("channel", CHANNEL),
        ("channel-read", CHANNEL),
    ] {
        assert_eq!(probe.value(label), wanted, "{label}: {steps}");
    }
    let asked = |method: &str, message: u32| {
        probe
            .calls()
            .iter()
            .filter(|(called, params)| {
                called == method && *params == serde_json::json!([1, message])
            })
            .count()
    };
    // Opened, two receipts, a rename, a failure, core back; then the refused one.
    assert_eq!(asked("get_message_read_receipts", 10), 7, "{steps}");
    assert_eq!(asked("get_message_read_receipts", 1), 0, "{steps}");
}

// 1_700_090_000, 60 s later, past midnight.
const UNREAD: &str = "Sent 15 Nov 2023, 23:13";
const READ: &str = "Sent 15 Nov 2023, 23:13; Read by 2; ada 23:14; member0 16 Nov, 00:01";
const RENAMED: &str = "Sent 15 Nov 2023, 23:13; Read by 2; Zed 23:14; member0 16 Nov, 00:01";
const FAILED: &str = "Sent 15 Nov 2023, 23:13; No room <b>there</b>; Read by 2; Zed 23:14; \
                      member0 16 Nov, 00:01";
const RECEIVED: &str = "Sent 15 Nov 2023, 23:13; Received 15 Nov 2023, 23:13";
const CHANNEL: &str = "Sent 14 Nov 2023, 22:13";
