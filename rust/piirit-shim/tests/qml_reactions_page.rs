//! Who reacted: holding a reaction in a chat opens the page (#249), which names everybody with
//! their emoji, follows core while open, adds and removes the reader's own. Channel: counts alone.
//!
//! Not covered: how it looks, and the finger on the chip (signals are raised by hand).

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
                if (name === 'ReactionsPage.qml') {
                    probe.log += name + ':' + properties.messageId + '|'
                    opened.setSource(page, properties)
                    return opened.item
                }
                probe.log += name + ':' + properties.chatId + ':' + properties.chatName + '|'
                return null
            }
        }
        ChatInfo { id: elsewhere; account_id: 1; chat_id: 2 }
        function rename(id, name) { elsewhere.rename_contact(id, name) }
        function leave() { elsewhere.leave() }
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
        function chip(node, emoji) {
            return named(node, 'reactionChip').filter(function(one) {
                return one.emoji === emoji
            })[0]
        }
        function said() { return probe.log }
        function touch(chip) {
            return all(chip, function(one) { return one.pressAndHold !== undefined }, [])[0]
        }
        // A chip on a message in the chat.
        function hold(messageId, emoji) {
            var row = named(chat.item, 'messageDelegate').filter(function(one) {
                return one.messageId === messageId
            })[0]
            if (!row || !chip(row, emoji)) { return 'missing' }
            touch(chip(row, emoji)).pressAndHold(null)
            return 'menu:' + named(chat.item, 'messageRow').some(function(one) {
                return one.menuOpen
            })
        }
        // A chip on the page.
        function tap(emoji) {
            var found = touch(chip(opened.item, emoji))
            if (!found.enabled) { return 'off' }
            found.clicked(null)
            return 'ok'
        }
        function tapPerson(id) { named(opened.item, 'reactor' + id)[0].clicked() }
        function chips() {
            return named(opened.item, 'reactionChip').map(function(one) {
                return one.emoji + named(one, 'chipCount')[0].text + (one.mine ? '*' : '')
            }).join(' ')
        }
        function people() {
            named(opened.item, 'reactorList')[0].forceLayout()
            return all(opened.item, function(one) {
                return /^reactor\d+$/.test(one.objectName)
            }, []).sort(function(a, b) { return a.y - b.y }).map(function(one) {
                return one.displayName + (one.isSelf ? '*' : '')
                       + ' ' + named(one, 'reactorEmoji')[0].emoji
            }).join(', ')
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

/// Title, chips, people under `label`, once `people` says `wanted` (or tries ran out).
fn shows(probe: &mut Probe, label: &'static str, wanted: &'static str) {
    probe.until(1, 20, move |qml, last| {
        let people = call!(qml, "people");
        if people != wanted && !last {
            return false;
        }
        qml.record(
            label,
            format!(
                "{} | {} | {people}",
                call!(qml, "get", "reactionsHeader", "title"),
                call!(qml, "chips")
            ),
        );
        true
    });
}

#[test]
#[allow(clippy::too_many_lines)]
fn holding_a_reaction_names_everybody_who_reacted() {
    let tree = common::qml_tree_without_enter_key();
    let conversation = common::page_url_in(&tree, "ConversationPage.qml");
    let mut probe = Probe::new("reactions-page")
        // Group (chat 2, message 10): self, Ada, member0, member1. Chat 1: channel, message 1.
        .env("PIIRIT_FAKE_CROWD", "2")
        .env("PIIRIT_FAKE_CHANNELS", "1")
        .env("PIIRIT_FAKE_REACTED", "1");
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

    let (page, path) = (conversation.clone(), happenings.clone());
    probe.after(1, move |qml| {
        qml.record("load", call!(qml, "load", page, 2));
        script(
            qml,
            &path,
            "react 10 1000 👍\nreact 10 10 👍\nreact 10 1001 🎉",
        );
    });
    // Chips on the message: as core counted them.
    probe.until(1, 20, |qml, last| {
        let held = call!(qml, "hold", 10, "👍");
        if held == "missing" && !last {
            return false;
        }
        qml.record("held", held);
        true
    });
    shows(&mut probe, "opened", "ada 👍, member0 👍, member1 🎉");

    // Another message's reaction: nothing to do with this page.
    let path = happenings.clone();
    probe.after(0, move |qml| {
        script(qml, &path, "react 1 10 😮\nreact 10 1001 👍");
    });
    shows(&mut probe, "peer-changed", "ada 👍, member0 👍, member1 👍");

    probe.after(0, |qml| qml.record("join", call!(qml, "tap", "👍")));
    shows(
        &mut probe,
        "joined",
        "me* 👍, ada 👍, member0 👍, member1 👍",
    );
    probe.after(0, |qml| qml.record("leave", call!(qml, "tap", "👍")));
    shows(&mut probe, "left", "ada 👍, member0 👍, member1 👍");

    // Core refuses a reaction: its words, nothing else changes.
    let refuse = refusal.clone();
    probe.after(0, move |qml| {
        std::fs::write(&refuse, "send_reaction").expect("ask for a refusal");
        call!(qml, "tap", "👍");
    });
    probe.until(1, 20, |qml, last| {
        let shown = call!(qml, "get", "errorBanner", "visible");
        if shown != "true" && !last {
            return false;
        }
        qml.record("refused", format!("{shown} {}", call!(qml, "chips")));
        true
    });

    probe.after(0, |qml| {
        // Stranger to this page first: not asked again for.
        call!(qml, "rename", 4242, "Nobody");
        call!(qml, "rename", 10, "Zed");
    });
    shows(&mut probe, "renamed", "member0 👍, member1 👍, Zed 👍");

    // Ada: no 1:1 chat with her, her page all the same, as on the members page.
    probe.after(0, |qml| {
        call!(qml, "tapPerson", 10);
    });
    probe.until(1, 20, |qml, last| {
        let said = call!(qml, "said");
        if !said.contains("ContactPage") && !last {
            return false;
        }
        qml.record("person", call!(qml, "get", "reactor10", "menuOpen"));
        true
    });

    // Group left: nothing to send, names stay.
    probe.after(0, |qml| {
        call!(qml, "leave");
    });
    probe.until(1, 20, |qml, last| {
        let tapped = call!(qml, "tap", "👍");
        if tapped != "off" && !last {
            return false;
        }
        qml.record("outside", format!("{tapped} {}", call!(qml, "people")));
        true
    });

    // Everybody takes theirs back.
    let path = happenings.clone();
    probe.after(0, move |qml| {
        script(qml, &path, "react 10 1000\nreact 10 10\nreact 10 1001");
    });
    shows(&mut probe, "nobody", "");

    let path = happenings;
    probe.after(0, move |qml| {
        qml.record("load-channel", call!(qml, "load", conversation, 1));
    });
    // First answer fails: core's words, no "0 reactions".
    probe.after(0, move |_| {
        std::fs::write(&refusal, "get_message_reactions").expect("ask for a failure");
    });
    probe.until(1, 20, |qml, last| {
        call!(qml, "hold", 1, "😮") != "missing" || last
    });
    probe.until(1, 20, |qml, last| {
        let shown = call!(qml, "get", "errorBanner", "visible");
        if shown != "true" && !last {
            return false;
        }
        let title = call!(qml, "get", "reactionsHeader", "title");
        qml.record("unanswered", format!("{shown} {title}"));
        call!(qml, "hold", 1, "😮");
        true
    });
    probe.after(1, |qml| {
        qml.record(
            "channel",
            format!(
                "{} | {} | {} | {}",
                call!(qml, "get", "reactionsHeader", "title"),
                call!(qml, "chips"),
                call!(qml, "people"),
                call!(qml, "get", "countsOnly", "visible")
            ),
        );
        qml.record("pushed", call!(qml, "said"));
    });

    // Channel joined: own reaction all the same.
    probe.after(0, |qml| qml.record("channel-tap", call!(qml, "tap", "😮")));
    probe.until(1, 10, |qml, last| {
        let chips = call!(qml, "chips");
        if chips != "😮2*" && !last {
            return false;
        }
        qml.record("channel-joined", chips);
        true
    });
    // Core dies; the next one has other reactions (`PIIRIT_FAKE_REACTED`).
    probe.after(0, move |qml| {
        std::fs::write(&exit, "").expect("ask core to exit");
        call!(qml, "rename", 10, "Ada");
    });
    probe.until(1, 20, |qml, last| {
        let chips = call!(qml, "chips");
        if chips != "👍1" && !last {
            return false;
        }
        qml.record("restarted", chips);
        true
    });
    probe.after(0, move |qml| script(qml, &path, "delete 1"));
    probe.until(1, 10, |qml, last| {
        let title = call!(qml, "get", "reactionsHeader", "title");
        if title != "0 reaction(s)" && !last {
            return false;
        }
        qml.record("deleted", format!("{title} {}", call!(qml, "chips")));
        true
    });

    probe.run();

    let steps = format!("{:?}", probe.steps());
    let value = |label: &str| probe.value(label);
    assert_eq!(value("load"), "ok", "{steps}");
    assert_eq!(value("held"), "menu:false", "a menu opened too. {steps}");
    assert_eq!(
        value("opened"),
        "3 reaction(s) | 👍2 🎉1 | ada 👍, member0 👍, member1 🎉",
        "{steps}"
    );
    assert_eq!(
        value("peer-changed"),
        "3 reaction(s) | 👍3 | ada 👍, member0 👍, member1 👍",
        "{steps}"
    );
    assert_eq!(
        value("joined"),
        "4 reaction(s) | 👍4* | me* 👍, ada 👍, member0 👍, member1 👍",
        "{steps}"
    );
    assert_eq!(
        value("left"),
        "3 reaction(s) | 👍3 | ada 👍, member0 👍, member1 👍",
        "{steps}"
    );
    assert_eq!(value("refused"), "true 👍3", "{steps}");
    assert_eq!(
        value("renamed"),
        "3 reaction(s) | 👍3 | member0 👍, member1 👍, Zed 👍",
        "{steps}"
    );
    assert_eq!(
        value("outside"),
        "off member0 👍, member1 👍, Zed 👍",
        "{steps}"
    );
    assert_eq!(value("person"), "false", "a menu opened too. {steps}");
    assert_eq!(value("nobody"), "0 reaction(s) |  | ", "{steps}");
    assert_eq!(value("unanswered"), "true ", "{steps}");
    assert_eq!(value("channel"), "1 reaction(s) | 😮1 |  | true", "{steps}");

    assert_eq!(
        value("pushed"),
        "ReactionsPage.qml:10|ContactPage.qml:0:Zed|ReactionsPage.qml:1|ReactionsPage.qml:1|",
        "{steps}"
    );

    assert_eq!(value("channel-tap"), "ok", "{steps}");
    assert_eq!(value("channel-joined"), "😮2*", "{steps}");
    assert_eq!(value("restarted"), "👍1", "{steps}");
    assert_eq!(value("deleted"), "0 reaction(s) ", "{steps}");

    // Own reaction on, off, and the refused one: whole list each time.
    let sent: Vec<String> = probe
        .calls()
        .iter()
        .filter(|(method, _)| method == "send_reaction")
        .map(|(_, params)| params.to_string())
        .collect();
    let joined = r#"[1,10,["👍"]]"#;
    assert_eq!(
        sent,
        [joined, "[1,10,[]]", joined, r#"[1,1,["😮"]]"#],
        "{steps}"
    );

    // Opened, five changes by people, own on and off.
    let asked = probe
        .calls()
        .iter()
        .filter(|(method, params)| {
            method == "get_message_reactions" && *params == serde_json::json!([1, 10])
        })
        .count();
    assert_eq!(asked, 8, "{steps}");
}
