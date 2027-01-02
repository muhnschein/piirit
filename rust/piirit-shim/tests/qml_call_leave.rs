//! Call page left with the call going on: call and its web view stay (`CallCenter.qml`,
//! `CallStage.qml`), page comes back when asked for, its chat button leads to the chat once.
//! Page stack is a stand-in that moves pages as Silica does, without the animation.

#![allow(clippy::expect_used)]

mod common;
use common::http::{api_of, authority_of, post};
use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        width: 540
        height: 960
        property QtObject pageStack: QtObject {
            id: stack
            property bool busy: false
            property var pages: []
            property var currentPage: null
            property string log: ''
            function show(page) {
                currentPage = page
                if (page) { page.status = PageStatus.Active }
            }
            function add(page) {
                var old = currentPage
                pages.push(page)
                if (old) {
                    old.status = PageStatus.Deactivating
                    old.status = PageStatus.Inactive
                }
                show(page)
                return page
            }
            function push(url, properties) {
                log += 'push;'
                return add(Qt.createComponent(url).createObject(probe, properties))
            }
            // Taken off first, as Silica: page on its way out is not on the stack.
            function pop(target) {
                log += target ? 'pop to;' : 'pop;'
                do {
                    var page = pages.pop()
                    page.status = PageStatus.Deactivating
                    page.status = PageStatus.Inactive
                    if (page.ours !== true) { page.destroy() }
                } while (target && pages[pages.length - 1] !== target)
                show(pages[pages.length - 1])
                return currentPage
            }
            function find(test) {
                for (var i = pages.length - 1; i >= 0; i--) {
                    if (test(pages[i])) { return pages[i] }
                }
                return null
            }
            function previousPage(page) { return pages[pages.indexOf(page) - 1] || null }
        }
        Page { id: list; property bool ours: true }
        Page {
            id: chat
            property bool ours: true
            property bool holdsChat: true
            property bool readerIsLooking: false
            property int accountId: 1
            property int chatId: 1
        }
        Page { id: photo; property bool ours: true }
        // What window's chat list is asked for.
        QtObject {
            id: chats
            property bool free: true
            property string asked: ''
            function tapMayLeave() { return free }
            function showChat(accountId, chatId) { asked += accountId + '|' + chatId + ';' }
            function viewing() { return false }
            function announces() { return false }
        }
        Loader { id: center }
        Loader { id: stage; anchors.fill: parent }
        property var view: null
        property string requested: ''
        function named(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = named(kids[i], name)
                if (hit) { return hit }
            }
            return node.item && node.item !== node ? named(node.item, name) : null
        }
        function item(name) {
            return named(center.item.page, name) || named(stage.item, name) || named(center.item, name)
        }
        function load(url) {
            center.setSource(url, { stack: stack, chatList: chats, away: false })
            if (center.status !== Loader.Ready) { return 'load-failed' }
            item('feedback').reply = 42
            item('resourceManager').replies = [9, 1, 1, 0, 'OK']
            item('callAudio').micKnown = true
            item('callAudio').micOpen = false
            stage.setSource(('' + url).replace('CallCenter', 'CallStage'),
                            { center: center.item, stack: stack, appActive: true, lineTime: 0 })
            if (stage.status !== Loader.Ready) { return 'stage-failed' }
            center.item.chatRequested.connect(function (accountId, chatId) {
                requested += accountId + '|' + chatId + ';'
            })
            stack.add(list)
            stack.add(chat)
            return 'ok'
        }
        function event(kind, payload) {
            payload.kind = kind
            core.core_event(1, kind, JSON.stringify(payload))
        }
        function ring(messageId) {
            event('IncomingCall', { msg_id: messageId, chat_id: 1,
                                    place_call_info: 'v=0 other', has_video: false })
            return center.item.call.state
        }
        function message(chatId, messageId) {
            event('IncomingMsg', { chatId: chatId, msgId: messageId })
            var badge = named(center.item.page, 'chatBadge')
            return badge && badge.visible ? named(center.item.page, 'chatBadgeCount').text : 'none'
        }
        function endThere() {
            event('CallEnded', { msg_id: center.item.call.message_id, chat_id: 1 })
            return center.item.call.state
        }
        function tap(name) { item(name).clicked(null); return 'ok' }
        // Swipe back, if the page lets go.
        function swipe() {
            if (!stack.currentPage.backNavigation) { return 'held' }
            stack.pop()
            return 'left'
        }
        function cover() { stack.add(photo); return 'ok' }
        // Chat in front: reader at its newest messages, or up in old ones.
        function looking(chatId, yes) {
            chat.readerIsLooking = false
            chat.chatId = chatId
            chat.readerIsLooking = yes
            return unread()
        }
        function unread() { return '' + center.item.unread }
        function free(on) { chats.free = on; return 'ok' }
        function setChat(chatId) { chat.chatId = chatId; return 'ok' }
        function asked() { var said = chats.asked; chats.asked = ''; return said }
        function missedTap() { item('callAdaptor').showChat(1, 7); return requested }
        function log() { var said = stack.log; stack.log = ''; return said }
        function keepView() { view = item('callView'); return view ? 'ok' : 'no view' }
        // Call, what is in front, whether web view is one kept.
        function where() {
            var top = stack.currentPage
            return (center.item.call.state || 'none') + ' '
                    + (top === list ? 'list' : top === chat ? 'chat' : top === photo ? 'photo'
                       : top === center.item.page ? 'call page' : 'other')
                    + (item('callLineBar').visible ? ' line' : '')
                    + (view && center.item.busy && item('callView') !== view ? ' other view' : '')
        }
        // Call placed: page is on its way, line stays away.
        function place() {
            var placed = center.item.place(1, 1, false)
            return placed + ' ' + center.item.inCall + ' ' + stage.item.lineUp
        }
        function hangUp() { center.item.call.hang_up(); return cameraOff() }
        // Loudspeaker alone holds camera back too.
        function loud() {
            item('callAudio').heldLoud = true
            var said = cameraOff()
            item('callAudio').heldLoud = false
            return said
        }
        function lineUp() { return center.item.placing + ' ' + stage.item.lineUp }
        function lineSays() { return item('callLineStatus').text + item('callLineName').text }
        // Call's camera off; free for a page.
        function cameraOff() { return center.item.cameraOff + ' ' + center.item.cameraFree }
        function cameraOn() { center.item.call.set_camera(true); return cameraOff() }
        function cameraMoves() {
            item('cameraMoves').stop()
            item('cameraMoves').triggered()
            return cameraOff()
        }
        // Refusal comes late; then call over.
        function refusedLate() { refuse(true); item('callAudio').stay(); return cameraOff() }
        function moment() { return center.item.cameraFree + ' ' + item('cameraMoves').running }
        // What mce was asked since: sensor held off (+), let go (-).
        function guarded() {
            var said = item('handGuardMce').called
            var renews = item('handGuardRenews')
            var letsGo = item('handGuardLetsGo')
            item('handGuardMce').called = ''
            var named = { type: 's', value: 'piirit-call' }
            var now = { type: 'i', value: 0 }
            var begin = 'notification_begin_req '
                    + JSON.stringify([named, { type: 'i', value: 30000 }, now])
            var end = 'notification_end_req ' + JSON.stringify([named, now])
            return said.split('\n').slice(0, -1).map(function (line) {
                return line === begin ? '+' : line === end ? '-' : line
            }).join('') + (renews.running && renews.repeat && renews.interval < 30000 ? ' held' : '')
                    + (letsGo.running ? ' going ' + letsGo.interval : '')
        }
        function loudly(on) {
            item('callAudio').chosen = true
            item('callAudio').speaker = on
            return guarded()
        }
        function theirPicture(on) { center.item.call.remote_video = on; return guarded() }
        function ownCamera(on) { center.item.call.set_camera(on); return guarded() }
        function inFront(on) { center.item.away = !on; return guarded() }
        function renew() { item('handGuardRenews').triggered(); return guarded() }
        function letGo() {
            var due = item('handGuardLetsGo')
            if (due.running) { due.stop(); due.triggered() }
            return guarded()
        }
        property string goesIn
        function watchLetGo() {
            var due = item('handGuardLetsGo')
            due.runningChanged.connect(function () { if (due.running) goesIn = '' + due.interval })
            return goesIn
        }
        function letGoIn() { return goesIn }
        function homeWhileGoing() {
            var due = item('handGuardLetsGo'), seen = []
            function note() { seen.push(due.running) }
            due.runningChanged.connect(note)
            inFront(false)
            due.runningChanged.disconnect(note)
            inFront(true)
            return seen.join(' ')
        }
        function headset(on) { item('callAudio').elsewhere = on; return guarded() }
        function display(status) {
            item('handGuardSignals').display_status_ind(status)
            return guarded()
        }
        function taken(on) { center.item.cameraTaken = on; return cameraOff() }
        // Loudspeaker on, route manager won't keep sound there; or as it was.
        function refuse(on) {
            item('routes').failure = on ? ['org.freedesktop.DBus.Error.Failed', 'no feature'] : undefined
            item('callAudio').held = on ? 7 : 0
            item('callAudio').heldLoud = on
            return cameraOff()
        }
        function setGone() { item('callAudio').letGo(); return cameraOff() }
        function second(messageId) {
            event('IncomingCall', { msg_id: messageId, chat_id: 2,
                                    place_call_info: 'v=0 third', has_video: false })
            return 'ok'
        }
        function band() {
            var it = named(center.item.page, 'callBand')
            return it && it.visible ? it.what : 'none'
        }
        // Line over an ended call: how long, whether it counts.
        function endSaid() { return item('endSaid').interval + ' ' + item('endSaid').running }
        function saidLong() {
            item('endSaid').stop()
            item('endSaid').triggered()
            return where()
        }
        function moving(on) { stack.busy = on; return 'ok' }
        function url() { return center.item.call.url }
        function home(on) { center.item.away = on; return endSaid() }
        function ear(on) { center.item.atEar = on; return endSaid() }
        function why() {
            var over = named(center.item.page, 'callOver')
            return over && over.visible ? named(over, 'overWhy').text : 'none'
        }
        // Time given; whether loudspeaker makes way; camera free.
        function makesWay() {
            return [item('cameraMoves').interval, item('callAudio').cameraAside, center.item.cameraFree].join(' ')
        }
    }
";

fn ask(qml: &Qml, label: &str, name: &str) {
    qml.record(label, call!(qml, name));
}

/// Probe with a call ringing over its chat, then answered, its web view up.
fn in_call(name: &str) -> Probe {
    let probe = Probe::new(name).core().stubs();
    common::register_dbus_enum();
    let mut probe = probe.start().load(PROBE_QML);
    probe.after(1, |qml| {
        let url = common::component_url("CallCenter.qml");
        qml.record("load", call!(qml, "load", url));
    });
    probe.after(1, |qml| {
        qml.record("ring", call!(qml, "ring", 9100));
    });
    probe.until(1, 30, |qml, last| {
        let up = call!(qml, "where") == "ringing call page";
        if !up && !last {
            return false;
        }
        ask(qml, "ringing", "where");
        ask(qml, "ringing-swipe", "swipe");
        // Not now: call waits for an answer.
        ask(qml, "ringing-missed-tap", "missedTap");
        call!(qml, "tap", "answerButton");
        true
    });
    probe.until(1, 30, |qml, last| {
        let up = call!(qml, "keepView") == "ok";
        if up || last {
            ask(qml, "view", "keepView");
            call!(qml, "log");
        }
        up || last
    });
    probe
}

/// Call placed, its offer made: `step` once it rings there.
fn once_calling(probe: &mut Probe, step: impl FnOnce(&Qml) + 'static) {
    probe.after(0, |qml| {
        call!(qml, "place");
    });
    probe.until(1, 30, |qml, last| {
        let url = call!(qml, "url");
        if url.is_empty() && !last {
            return false;
        }
        post(
            &authority_of(&url),
            &format!("{}/start", api_of(&url)),
            "v=0",
        );
        true
    });
    probe.until(1, 30, |qml, last| {
        call!(qml, "where") == "calling call page" || last
    });
    probe.after(0, step);
}

fn check(probe: &mut Probe, expected: &[(&str, &str)]) {
    probe.run();
    let begun = [
        ("load", "ok"),
        ("ring", "ringing"),
        ("ringing", "ringing call page"),
        ("ringing-swipe", "held"),
        ("ringing-missed-tap", ""),
        ("view", "ok"),
    ];
    for (label, value) in begun.iter().chain(expected) {
        assert_eq!(probe.value(label), *value, "{label}: {:?}", probe.steps());
    }
}

#[test]
fn a_call_left_goes_on_and_its_line_leads_back_to_it() {
    let mut probe = in_call("call-leave");
    probe.after(0, |qml| {
        ask(qml, "swipe", "swipe");
        ask(qml, "left", "where");
        ask(qml, "says", "lineSays");
    });
    // Left page destroyed by now; nothing may bring it back, or end the call.
    probe.after(1, |qml| {
        ask(qml, "still", "where");
        ask(qml, "pushes", "log");
        call!(qml, "tap", "callLineTap");
    });
    probe.after(1, |qml| {
        ask(qml, "back", "where");
        call!(qml, "cover");
        ask(qml, "covered", "where");
        call!(qml, "log");
        call!(qml, "tap", "callLineTap");
    });
    probe.after(1, |qml| {
        ask(qml, "uncovered", "where");
        ask(qml, "moves", "log");
        call!(qml, "tap", "hangUpButton");
        ask(qml, "hung-up", "where");
    });
    probe.after(3, |qml| ask(qml, "over", "where"));
    check(
        &mut probe,
        &[
            ("swipe", "left"),
            ("left", "starting chat line"),
            ("says", "Connecting… · chat 1"),
            ("still", "starting chat line"),
            ("pushes", "pop;"),
            ("back", "starting call page"),
            ("covered", "starting photo line"),
            ("uncovered", "starting call page"),
            ("moves", "pop to;"),
            ("hung-up", "ended call page"),
            ("over", "none chat"),
        ],
    );
}

#[test]
fn the_chat_button_leads_to_the_chat_and_counts_what_came_in_it() {
    let mut probe = in_call("call-chat-button");
    probe.after(0, |qml| {
        for (label, chat, message) in [
            ("first", 1, 50),
            ("call-itself", 1, 9100),
            ("other-chat", 2, 51),
            ("second", 1, 52),
        ] {
            qml.record(label, call!(qml, "message", chat, message));
        }
        call!(qml, "tap", "chatButton");
        ask(qml, "chat-below", "where");
        ask(qml, "chat-below-moves", "log");
        ask(qml, "chat-below-asked", "asked");
        // Away from it still counted; before reader not; seen: none.
        qml.record("other-seen", call!(qml, "looking", 2, true));
        call!(qml, "message", 1, 53);
        ask(qml, "away", "unread");
        qml.record("old-messages", call!(qml, "looking", 1, false));
        qml.record("chat-seen", call!(qml, "looking", 1, true));
        call!(qml, "message", 1, 55);
        ask(qml, "before-reader", "unread");
        call!(qml, "looking", 1, false);
        call!(qml, "message", 1, 56);
    });
    probe.after(1, |qml| {
        call!(qml, "tap", "callLineTap");
    });
    probe.after(1, |qml| {
        qml.record("seen", call!(qml, "message", 2, 54));
        // Another chat under call page: window's list leads there.
        call!(qml, "setChat", 5);
        call!(qml, "log");
        call!(qml, "tap", "chatButton");
        ask(qml, "chat-elsewhere", "asked");
        ask(qml, "chat-elsewhere-moves", "log");
        // Page that must stay is under it: call page only goes.
        call!(qml, "free", false);
        call!(qml, "tap", "chatButton");
        ask(qml, "must-stay", "asked");
        ask(qml, "must-stay-moves", "log");
    });
    check(
        &mut probe,
        &[
            ("first", "1"),
            ("call-itself", "1"),
            ("other-chat", "1"),
            ("second", "2"),
            ("chat-below", "starting chat line"),
            ("chat-below-moves", "pop;"),
            ("chat-below-asked", ""),
            ("other-seen", "2"),
            ("away", "3"),
            ("old-messages", "3"),
            ("chat-seen", "0"),
            ("before-reader", "0"),
            ("seen", "1"),
            ("chat-elsewhere", "1|1;"),
            ("chat-elsewhere-moves", ""),
            ("must-stay", ""),
            ("must-stay-moves", "pop;"),
        ],
    );
}

#[test]
fn a_call_that_ends_unseen_is_said_to_and_the_next_one_shows() {
    let mut probe = in_call("call-end-unseen");
    probe.after(0, |qml| {
        call!(qml, "swipe");
        ask(qml, "missed-tap", "missedTap");
        ask(qml, "camera", "cameraOff");
        ask(qml, "camera-loud", "loud");
        ask(qml, "camera-on", "cameraOn");
        qml.record("camera-page", call!(qml, "taken", true));
        ask(qml, "camera-let-go", "cameraMoves");
        ask(qml, "camera-way", "makesWay");
        qml.record("camera-page-gone", call!(qml, "taken", false));
        ask(qml, "camera-back", "cameraMoves");
        ask(qml, "camera-way-back", "makesWay");
        call!(qml, "refuse", true);
        call!(qml, "endThere");
        ask(qml, "ended", "where");
        ask(qml, "ended-says", "lineSays");
        // Its last sound still has the loudspeaker.
        ask(qml, "ended-loud", "cameraOff");
        ask(qml, "ended-gone", "setGone");
    });
    probe.after(6, |qml| {
        ask(qml, "forgotten", "where");
        call!(qml, "ring", 9200);
    });
    probe.after(1, |qml| {
        ask(qml, "next", "where");
        call!(qml, "tap", "answerButton");
        call!(qml, "swipe");
        call!(qml, "endThere");
        call!(qml, "tap", "callLineTap");
        ask(qml, "put-away", "where");
        ask(qml, "placed", "place");
    });
    probe.after(1, |qml| {
        ask(qml, "placed-page", "where");
        call!(qml, "swipe");
        ask(qml, "placed-left", "lineUp");
        // Ends while a page waits for the camera: engine and platform still need their moment.
        ask(qml, "placed-camera", "cameraOn");
        qml.record("placed-taken", call!(qml, "taken", true));
        ask(qml, "placed-ended", "hangUp");
        ask(qml, "placed-free", "cameraMoves");
        qml.record("placed-gone", call!(qml, "taken", false));
        // No call: camera at once.
        qml.record("no-call", call!(qml, "taken", true));
    });
    check(
        &mut probe,
        &[
            ("missed-tap", "1|7;"),
            ("camera", "false true"),
            ("camera-loud", "false false"),
            ("camera-on", "false false"),
            ("camera-page", "true false"),
            ("camera-let-go", "true true"),
            ("camera-way", "2000 true true"),
            ("camera-page-gone", "true false"),
            ("camera-back", "false false"),
            ("camera-way-back", "1200 false false"),
            ("ended", "ended chat line"),
            ("ended-says", "Call ended · chat 1"),
            ("ended-loud", "false false"),
            ("ended-gone", "false true"),
            ("forgotten", "none chat"),
            ("next", "ringing call page"),
            ("put-away", "none chat"),
            ("placed", "true true false"),
            ("placed-page", "starting call page"),
            ("placed-left", "false true"),
            ("placed-camera", "false false"),
            ("placed-taken", "true false"),
            ("placed-ended", "true false"),
            ("placed-free", "true true"),
            ("placed-gone", "true true"),
            ("no-call", "true true"),
        ],
    );
}

#[test]
fn a_call_that_breaks_off_unseen_is_said_till_read_and_a_tap_tells_more() {
    let mut probe = in_call("call-news-unseen");
    probe.after(0, |qml| {
        call!(qml, "swipe");
        call!(qml, "endThere");
        ask(qml, "no-news", "endSaid");
        call!(qml, "tap", "callLineTap");
        ask(qml, "no-news-tapped", "where");
    });
    once_calling(&mut probe, |qml| {
        call!(qml, "swipe");
        call!(qml, "log");
        call!(qml, "endThere");
        ask(qml, "news", "where");
        ask(qml, "news-says", "lineSays");
        ask(qml, "news-time", "endSaid");
        qml.record("news-away", call!(qml, "home", true));
        qml.record("news-back", call!(qml, "home", false));
        qml.record("news-ear", call!(qml, "ear", true));
        qml.record("news-off-ear", call!(qml, "ear", false));
        call!(qml, "tap", "callLineTap");
    });
    probe.after(1, |qml| {
        ask(qml, "told", "where");
        ask(qml, "told-why", "why");
        ask(qml, "told-time", "endSaid");
        call!(qml, "swipe");
        ask(qml, "read", "where");
    });
    // Call page under another as call ends: line goes, page keeps the reason.
    once_calling(&mut probe, |qml| {
        call!(qml, "cover");
        call!(qml, "endThere");
        ask(qml, "under", "where");
        ask(qml, "under-later", "saidLong");
        call!(qml, "swipe");
        ask(qml, "under-back", "where");
        ask(qml, "under-why", "why");
        call!(qml, "swipe");
    });
    // Same, but read there before line went.
    once_calling(&mut probe, |qml| {
        call!(qml, "cover");
        call!(qml, "endThere");
        call!(qml, "swipe");
        ask(qml, "under-read", "where");
        call!(qml, "swipe");
        ask(qml, "under-left", "where");
    });
    check(
        &mut probe,
        &[
            ("no-news", "4000 true"),
            ("no-news-tapped", "none chat"),
            ("news", "ended chat line"),
            ("news-says", "Declined call · chat 1"),
            ("news-time", "10000 true"),
            ("news-away", "10000 false"),
            ("news-back", "10000 true"),
            ("news-ear", "10000 false"),
            ("news-off-ear", "10000 true"),
            ("told", "ended call page"),
            ("told-why", "Declined call"),
            ("told-time", "10000 false"),
            ("read", "ended chat"),
            ("under", "ended photo line"),
            ("under-later", "ended photo"),
            ("under-back", "ended call page"),
            ("under-why", "Declined call"),
            ("under-read", "ended call page"),
            ("under-left", "ended chat"),
        ],
    );
}

#[test]
fn a_call_put_away_by_its_line_leaves_no_empty_page() {
    let mut probe = in_call("call-put-away");
    probe.after(0, |qml| {
        call!(qml, "endThere");
        call!(qml, "swipe");
    });
    // Hung up there, line put away: nothing left to say on page either.
    probe.after(1, |qml| {
        call!(qml, "place");
    });
    probe.after(1, |qml| {
        call!(qml, "cover");
        call!(qml, "hangUp");
        ask(qml, "known", "where");
        call!(qml, "tap", "callLineTap");
        call!(qml, "log");
        call!(qml, "swipe");
        ask(qml, "known-back", "log");
        call!(qml, "place");
    });
    // Tapped as pages move, and again once over: no page for a call put away.
    probe.after(1, |qml| {
        call!(qml, "swipe");
    });
    probe.after(1, |qml| {
        call!(qml, "log");
        call!(qml, "moving", true);
        call!(qml, "tap", "callLineTap");
        call!(qml, "hangUp");
        call!(qml, "tap", "callLineTap");
        call!(qml, "moving", false);
    });
    probe.after(1, |qml| {
        ask(qml, "put-away", "where");
        ask(qml, "put-away-moves", "log");
    });
    check(
        &mut probe,
        &[
            ("known", "ended photo line"),
            ("known-back", "pop;pop;"),
            ("put-away", "none chat"),
            ("put-away-moves", ""),
        ],
    );
}

#[test]
fn someone_else_calling_brings_the_call_page_back_with_their_band() {
    let mut probe = in_call("call-second-unseen");
    probe.after(0, |qml| {
        call!(qml, "swipe");
        ask(qml, "chat", "where");
        call!(qml, "second", 9300);
    });
    probe.until(1, 15, |qml, last| {
        let up = call!(qml, "where") == "starting call page";
        if up || last {
            ask(qml, "second", "where");
            ask(qml, "band", "band");
            // Left again: stays left, same caller.
            call!(qml, "swipe");
        }
        up || last
    });
    probe.after(2, |qml| {
        ask(qml, "left", "where");
        call!(qml, "tap", "callLineTap");
    });
    probe.after(1, |qml| {
        // Page under another: that one stays, it may hold something unsent.
        call!(qml, "cover");
        call!(qml, "tap", "declineSecond");
        call!(qml, "second", 9400);
    });
    probe.after(2, |qml| {
        ask(qml, "covered", "where");
        ask(qml, "covered-band", "band");
    });
    check(
        &mut probe,
        &[
            ("chat", "starting chat line"),
            ("second", "starting call page"),
            ("band", "Incoming call"),
            ("left", "starting chat line"),
            ("covered", "starting photo line"),
            ("covered-band", "Incoming call"),
        ],
    );
}

#[test]
fn a_camera_page_waits_while_the_loudspeaker_cannot_make_way() {
    let mut probe = in_call("call-loan");
    probe.after(0, |qml| {
        call!(qml, "swipe");
        call!(qml, "cameraOn");
        // Loudspeaker can't make way: page's camera would show black, so it waits.
        call!(qml, "refuse", true);
        call!(qml, "taken", true);
        ask(qml, "refused", "cameraMoves");
        // Call's set let go: platform has its moment.
        ask(qml, "refused-over", "setGone");
        ask(qml, "refused-over-later", "cameraMoves");
        call!(qml, "taken", false);
        ask(qml, "refused-back", "cameraMoves");
        call!(qml, "refuse", false);
        call!(qml, "taken", true);
        ask(qml, "refused-later", "cameraMoves");
        call!(qml, "taken", false);
        call!(qml, "cameraMoves");
        // Pictures come on with the page's camera on already.
        call!(qml, "ownCamera", false);
        call!(qml, "taken", true);
        ask(qml, "late-before", "cameraMoves");
        ask(qml, "late", "refusedLate");
        ask(qml, "late-waits", "cameraMoves");
        call!(qml, "endThere");
        call!(qml, "setGone");
        ask(qml, "late-over", "moment");
        ask(qml, "late-over-later", "cameraMoves");
        call!(qml, "taken", false);
    });
    check(
        &mut probe,
        &[
            ("refused", "true false"),
            ("refused-over", "true false"),
            ("refused-over-later", "true true"),
            ("refused-back", "false false"),
            ("refused-later", "true true"),
            ("late-before", "true true"),
            ("late", "true false"),
            ("late-waits", "true false"),
            ("late-over", "false true"),
            ("late-over-later", "true true"),
        ],
    );
}

/// mce switches display off by its sensor in a call on earpiece: right at the ear, not with
/// reader's hand near the small picture.
#[test]
fn a_hand_near_the_small_picture_leaves_the_display_on() {
    let mut probe = in_call("call-hand");
    probe.after(0, |qml| {
        qml.record("earpiece", call!(qml, "loudly", false));
        qml.record("call-page", call!(qml, "theirPicture", true));
        call!(qml, "swipe");
        ask(qml, "chat", "guarded");
        ask(qml, "renewed", "renew");
        qml.record("loud", call!(qml, "loudly", true));
        // Display fades out after app is away: counted anew from there.
        ask(qml, "loud-home", "homeWhileGoing");
        qml.record("quiet", call!(qml, "loudly", false));
        qml.record("headset", call!(qml, "headset", true));
        ask(qml, "headset-later", "letGo");
        qml.record("no-headset", call!(qml, "headset", false));
        // App in background, display on: phone may go to the ear.
        qml.record("home", call!(qml, "inFront", false));
        ask(qml, "home-later", "letGo");
        qml.record("home-over", call!(qml, "inFront", true));
        // Display switched off, said after app is away: let go now, mce would light it.
        call!(qml, "inFront", false);
        qml.record("dark", call!(qml, "display", "off"));
        ask(qml, "dark-renewed", "renew");
        qml.record("dark-no-picture", call!(qml, "theirPicture", false));
        qml.record("lit", call!(qml, "display", "on"));
        ask(qml, "lit-later", "letGo");
        qml.record("no-picture", call!(qml, "inFront", true));
        qml.record("own-camera", call!(qml, "ownCamera", true));
        ask(qml, "watching", "watchLetGo");
        call!(qml, "tap", "pictureTap");
    });
    probe.after(1, |qml| {
        ask(qml, "back", "where");
        // Hand that tapped is still there. Its timer may have run out by now.
        ask(qml, "back-page", "letGoIn");
        ask(qml, "back-page-later", "letGo");
        call!(qml, "swipe");
        call!(qml, "display", "off");
        qml.record("dark-own-off", call!(qml, "ownCamera", false));
        // Camera still on as call ends, display dark.
        call!(qml, "ownCamera", true);
        call!(qml, "endThere");
        ask(qml, "over", "guarded");
        ask(qml, "over-later", "letGo");
    });
    check(
        &mut probe,
        &[
            ("earpiece", ""),
            ("call-page", ""),
            ("chat", "+ held"),
            ("renewed", "+ held"),
            ("loud", " held going 2000"),
            ("loud-home", "false true"),
            ("quiet", " held"),
            ("headset", " held going 2000"),
            ("headset-later", "-"),
            ("no-headset", "+ held"),
            ("home", " held going 2000"),
            ("home-later", "-"),
            ("home-over", "+ held"),
            ("dark", " held"),
            ("dark-renewed", "+ held"),
            ("dark-no-picture", " held"),
            ("lit", " held going 2000"),
            ("lit-later", "-"),
            ("no-picture", ""),
            ("own-camera", "+ held"),
            ("watching", ""),
            ("back", "starting call page"),
            ("back-page", "2000"),
            ("back-page-later", "-"),
            ("dark-own-off", " held"),
            ("over", " held going 100"),
            ("over-later", "-"),
        ],
    );
}
