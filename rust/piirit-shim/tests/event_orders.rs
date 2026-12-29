//! Seeded random orders of core's reports (arrive, edit, delete, read elsewhere) and reader's
//! moves, against real `ChatListPage.qml` and chat model. Each step ends quiet, then: list and
//! chat equal fresh load, notifications match rows (`broken_rule`). Replay: BUILDING.md.
//! Not played: change landing while chat opens (`plan_step`), same chat id in two profiles.

// Qt harness: see qml_chat_list.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use serde_json::Value;

mod common;

const PROBE_QML: &str = r#"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        id: probe
        property bool appActive: true
        // Last script marker core's events carried here.
        property int marked: 0
        // Chat whose page list pushed.
        property int pushed: 0
        // Open chat's model, as ConversationPage holds it.
        property var messages: null
        property var liveList: null
        property var freshList: null
        property var freshChat: null
        property int freshLoads: 0

        // Stack as chat list sees it. Chat page pushed: its model made here, built while page
        // comes in (nothing read yet), then on screen.
        property QtObject pageStack: QtObject {
            property var currentPage: loader.item
            property bool busy: false
            function push(url, properties) {
                if (('' + url).indexOf('ConversationPage.qml') < 0) { return null }
                var chat = chatModel.createObject(probe, {})
                chat.account_id = properties.accountId
                chat.chat_id = properties.chatId
                probe.messages = chat
                loader.item.chatOnScreen(properties.chatId)
                chat.reading_history = !probe.appActive
                probe.pushed = properties.chatId
                return null
            }
        }
        Component { id: chatModel; ChatMessages { reading_history: true } }
        Component { id: listModel; ChatList {} }
        Loader { id: loader }
        Connections {
            target: core
            onCore_event: {
                // No profile is account 0: script's marker.
                if (context_id === 0 && kind === 'WebxdcInstanceDeleted') {
                    probe.marked = JSON.parse(payload_json).msgId
                }
                if (probe.messages) {
                    probe.messages.handle_event(context_id, kind, payload_json)
                }
            }
        }
        Connections {
            target: probe.freshList
            onRows_changed: probe.freshLoads += 1
        }

        Component {
            id: listRow
            Item {
                property string dump: JSON.stringify({
                    chat_id: model.chat_id, name: model.name, preview: model.preview,
                    preview_sender: model.preview_sender, unread_count: model.unread_count,
                    last_updated: model.last_updated, summary_state: model.summary_state,
                    is_pinned: model.is_pinned, is_muted: model.is_muted,
                    is_group: model.is_group, is_contact_request: model.is_contact_request,
                    is_self_talk: model.is_self_talk, is_device_talk: model.is_device_talk,
                    is_channel: model.is_channel, is_archived: model.is_archived,
                    color: model.color, avatar_path: model.avatar_path,
                    voice_message_id: model.voice_message_id
                })
            }
        }
        // Not `state`, `is_new`: read when row was built, by design.
        Component {
            id: chatRow
            Item {
                property string dump: JSON.stringify({
                    message_id: model.message_id, loaded: model.loaded, text: model.text,
                    is_outgoing: model.is_outgoing, timestamp: model.timestamp,
                    day_number: model.day_number, sender_name: model.sender_name,
                    is_info: model.is_info, view_type: model.view_type,
                    is_edited: model.is_edited, file_name: model.file_name,
                    quote_text: model.quote_text, download_state: model.download_state
                })
            }
        }
        Repeater {
            id: liveListRows
            model: probe.liveList ? probe.liveList.rows : null
            delegate: listRow
        }
        Repeater {
            id: freshListRows
            model: probe.freshList ? probe.freshList.rows : null
            delegate: listRow
        }
        Repeater {
            id: liveChatRows
            model: probe.messages ? probe.messages.rows : null
            delegate: chatRow
        }
        Repeater {
            id: freshChatRows
            model: probe.freshChat ? probe.freshChat.rows : null
            delegate: chatRow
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
        function notifier() { return findIn(loader.item, 'notifier') }
        function read(name) { return '' + probe[name] }

        // Profile's chat list, as `replaceAbove(null, ...)` leaves it: pages before gone.
        function load(url, accountId) {
            probe.shut()
            probe.liveList = null
            loader.setSource('', {})
            loader.setSource(url, { accountId: accountId })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            probe.liveList = findIn(loader.item, 'chats')
            if (!probe.liveList || !notifier()) { return 'missing' }
            notifier().appActive = probe.appActive
            return 'ok'
        }
        function listLoaded() { return loader.item && loader.item.chatsLoaded ? 'yes' : 'no' }
        // Row tapped.
        function open(chatId) {
            probe.pushed = 0
            loader.item.openChat(chatId, 'chat ' + chatId, 0)
            return 'ok'
        }
        // Chat page pushed by another page: list hears only what page itself tells it.
        function reach(chatId) {
            probe.pushed = 0
            probe.pageStack.push('ConversationPage.qml',
                                 { accountId: loader.item.accountId, chatId: chatId })
            return 'ok'
        }
        function opened() { return probe.messages && probe.messages.loaded ? 'yes' : 'no' }
        function markRead(chatId) { probe.liveList.mark_read(chatId); return 'ok' }
        // Chat page's model gone, list not told.
        function shut() {
            var chat = probe.messages
            probe.messages = null
            probe.pushed = 0
            if (chat) { chat.destroy() }
            return chat ? chat.chat_id : 0
        }
        // Back from chat: page gone, list told (ConversationPage, on destruction).
        function close() {
            var chatId = probe.shut()
            if (chatId) { loader.item.chatGone(chatId) }
            return 'ok'
        }
        // App put away or brought back: every `appActive` follows.
        function setActive(on) {
            probe.appActive = on
            notifier().appActive = on
            if (probe.messages) { probe.messages.reading_history = !on }
            return 'ok'
        }

        // Models nothing has happened to: what a load now holds. Chat's reads only.
        function freshen(accountId, chatId) {
            probe.freshLoads = 0
            probe.freshList = listModel.createObject(probe, { account_id: accountId })
            if (chatId) {
                var chat = chatModel.createObject(probe, {})
                chat.account_id = accountId
                chat.chat_id = chatId
                probe.freshChat = chat
            }
            return 'ok'
        }
        function fresh() {
            return probe.freshLoads > 0 && (!probe.freshChat || probe.freshChat.loaded)
                ? 'yes' : 'no'
        }
        function stale() {
            var list = probe.freshList
            var chat = probe.freshChat
            probe.freshList = null
            probe.freshChat = null
            if (list) { list.destroy() }
            if (chat) { chat.destroy() }
            return 'ok'
        }

        function rowsOf(repeater) {
            var out = []
            for (var i = 0; i < repeater.count; i++) {
                var row = repeater.itemAt(i)
                out.push(row ? row.dump : 'null')
            }
            return '[' + out.join(',') + ']'
        }
        function state() {
            var notes = []
            var all = notifier().notes
            for (var id in all) {
                var note = all[id]
                notes.push({
                    chat: parseInt(id, 10), up: note.isPublished, summary: note.summary,
                    body: note.body, count: note.itemCount, banners: note.bannerCount
                })
            }
            return '{"list":' + rowsOf(liveListRows)
                + ',"freshList":' + rowsOf(freshListRows)
                + ',"chat":' + rowsOf(liveChatRows)
                + ',"freshChat":' + rowsOf(freshChatRows)
                + ',"notes":' + JSON.stringify(notes) + '}'
        }
    }
"#;

/// `splitmix64`: seed in, same numbers out, on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// 0 up to, not including, `limit`.
    fn below(&mut self, limit: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(limit.max(1)).unwrap_or(1)).unwrap_or(0)
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// What reader does.
#[derive(Clone, Copy, Debug)]
enum Reader {
    Open(u32),
    /// Chat page come up around list (share, new chat): no row tapped, nothing read ahead.
    Reach(u32),
    Close,
    /// "Mark as read" on list's row.
    MarkRead(u32),
    Switch(u32),
    Away,
    Back,
}

/// One turn: reader's move, then script lines dropped at once. Next turn starts when app has
/// their events, not when it has answered them.
struct Phase {
    reader: Option<Reader>,
    script: Vec<String>,
}

/// Where a step ends, and what must hold there.
#[derive(Clone)]
struct Expect {
    account: u32,
    /// Chat on screen; 0 none.
    open: u32,
    active: bool,
    /// Banners step may raise, per chat: its arrivals, less those landing with chat on screen
    /// for good (after reader's last move).
    room: BTreeMap<u32, u64>,
    /// List made in this step: banner counts start over.
    new_list: bool,
    /// Chats only arrived in, reader still: must be announced.
    announced: Vec<u32>,
}

struct Step {
    phases: Vec<Phase>,
    expect: Expect,
}

/// Chats arrivals land in, per account: fake's seeded two and new ones; second account's all new.
const POOLS: [&[u32]; 2] = [&[1, 2, 4, 5], &[2001, 2002, 2003]];

/// Chat's opening page (`OPENING` in `chat.rs`): fresh model fills no more, live one would.
const CHAT_CAP: usize = 20;

/// Account a chat belongs to, as fake's `script_owner`.
fn owner(chat: u32) -> u32 {
    (chat / 1000).max(1)
}

/// Fake core's scripted state, kept in step: message ids count up from 100 in script order.
struct World {
    rng: Rng,
    next_message: u32,
    chats: BTreeMap<u32, Vec<u32>>,
    account: u32,
    open: u32,
    /// Chat last opened: more happens there (just left or on screen is where rules differ).
    near: u32,
    /// Message last edited: edited again at once now and then (second read while first is out).
    edited: u32,
    active: bool,
}

impl World {
    fn new(seed: u64) -> Self {
        Self {
            rng: Rng(seed),
            next_message: 100,
            chats: BTreeMap::from([(1, vec![1, 2]), (2, vec![10])]),
            account: 1,
            open: 0,
            near: 0,
            edited: 0,
            active: true,
        }
    }

    /// One of `among`; chat last opened a third of the time it is among them.
    fn chat(&mut self, among: &[u32]) -> u32 {
        if among.contains(&self.near) && self.rng.chance(35) {
            self.near
        } else {
            self.rng.pick(among)
        }
    }

    /// Account's chats holding a message.
    fn filled(&self, account: u32) -> Vec<u32> {
        self.chats
            .iter()
            .filter(|(chat, messages)| owner(**chat) == account && !messages.is_empty())
            .map(|(chat, _)| *chat)
            .collect()
    }

    /// Reader's next move. App away: only coming back (nothing else reachable).
    fn reader(&mut self) -> Reader {
        if !self.active {
            self.active = true;
            return Reader::Back;
        }
        let listed: Vec<u32> = self
            .chats
            .keys()
            .copied()
            .filter(|chat| owner(*chat) == self.account)
            .collect();
        let roll = self.rng.below(100);
        if roll < 50 && self.open != 0 {
            self.open = 0;
            Reader::Close
        } else if roll < 40 && !listed.is_empty() {
            self.open = self.rng.pick(&listed);
            self.near = self.open;
            if self.rng.chance(40) {
                Reader::Reach(self.open)
            } else {
                Reader::Open(self.open)
            }
        } else if roll < 50 && !listed.is_empty() {
            Reader::MarkRead(self.rng.pick(&listed))
        } else if roll < 85 {
            self.active = false;
            Reader::Away
        } else {
            self.account = 3 - self.account;
            self.open = 0;
            Reader::Switch(self.account)
        }
    }

    /// One script line; `touched` notes chat and whether it was an arrival.
    fn happening(&mut self, touched: &mut Vec<(u32, bool)>) -> String {
        let account = if self.rng.chance(85) {
            self.account
        } else {
            3 - self.account
        };
        let filled = self.filled(account);
        let again = filled.iter().copied().find(|chat| {
            self.chats
                .get(chat)
                .is_some_and(|held| held.contains(&self.edited))
        });
        if let Some(chat) = again.filter(|_| self.rng.chance(15)) {
            touched.push((chat, false));
            return format!("edit {}", self.edited);
        }
        let roll = self.rng.below(100);
        if roll < 50 || filled.is_empty() {
            let chat = self.chat(POOLS[usize::from(account == 2)]);
            if self.chats.get(&chat).map_or(0, Vec::len) < CHAT_CAP {
                self.next_message += 1;
                self.chats.entry(chat).or_default().push(self.next_message);
                touched.push((chat, true));
                return format!("arrive {chat}");
            }
            touched.push((chat, false));
            return format!("read {chat}");
        }
        let chat = self.chat(&filled);
        touched.push((chat, false));
        if roll >= 80 {
            return format!("read {chat}");
        }
        let messages = self.chats.get(&chat).cloned().unwrap_or_default();
        // Newest half the time: what a peer most often corrects or takes back.
        let message = if self.rng.chance(50) {
            messages[messages.len() - 1]
        } else {
            self.rng.pick(&messages)
        };
        if roll < 65 {
            self.edited = message;
            return format!("edit {message}");
        }
        if let Some(held) = self.chats.get_mut(&chat) {
            held.retain(|id| *id != message);
        }
        format!("delete {message}")
    }

    fn step(&mut self) -> Step {
        let mut still = true;
        let mut new_list = false;
        let mut touched = Vec::new();
        // Of `touched`, those before reader's last move.
        let mut moved_at = 0;
        let mut phases = Vec::new();
        for _ in 0..=self.rng.below(3) {
            let reader = self.rng.chance(35).then(|| self.reader());
            still &= reader.is_none();
            if reader.is_some() {
                moved_at = touched.len();
            }
            new_list |= matches!(reader, Some(Reader::Switch(_)));
            let lines = self.rng.pick(&[0, 1, 1, 1, 2, 2, 3]);
            let mut script: Vec<String> =
                (0..lines).map(|_| self.happening(&mut touched)).collect();
            if reader.is_none() && script.is_empty() {
                script.push(self.happening(&mut touched));
            }
            phases.push(Phase { reader, script });
        }
        let arrived_only: BTreeSet<u32> = touched
            .iter()
            .filter(|(chat, _)| {
                touched
                    .iter()
                    .all(|(other, arrival)| other != chat || *arrival)
            })
            .map(|(chat, _)| *chat)
            .collect();
        let on_screen = if self.active { self.open } else { 0 };
        let mut room = BTreeMap::new();
        for (index, (chat, arrival)) in touched.iter().enumerate() {
            if *arrival && (*chat != on_screen || index < moved_at) {
                *room.entry(*chat).or_default() += 1;
            }
        }
        let announced = if still {
            arrived_only
                .into_iter()
                .filter(|chat| owner(*chat) == self.account && *chat != on_screen)
                .collect()
        } else {
            Vec::new()
        };
        Step {
            phases,
            expect: Expect {
                account: self.account,
                open: self.open,
                active: self.active,
                room,
                new_list,
                announced,
            },
        }
    }
}

/// Seed's steps, one line each, up to and including `last`.
fn trace(steps: &[Step], last: usize) -> String {
    let mut out = String::new();
    for (index, step) in steps.iter().enumerate().take(last.saturating_add(1)) {
        write!(out, "\n  step {index}:").ok();
        for phase in &step.phases {
            let reader = phase
                .reader
                .map_or_else(String::new, |reader| format!("{reader:?}"));
            write!(out, " [{reader} | {}]", phase.script.join(", ")).ok();
        }
    }
    out
}

/// Probe handle for plan steps. SAFETY: steps fire only inside `exec()`; engine outlives it.
#[derive(Clone, Copy)]
struct Probe {
    engine: *mut QmlEngine,
}

impl Probe {
    fn call(self, name: &str, args: &[QVariant]) -> String {
        // SAFETY: see struct.
        unsafe {
            QString::from_qvariant((*self.engine).invoke_method(name.into(), args))
                .map(|text| text.to_string())
                .unwrap_or_default()
        }
    }

    /// Probe's number property.
    fn number(self, name: &str) -> u32 {
        self.call("read", &[QString::from(name).into()])
            .parse()
            .unwrap_or(0)
    }
}

/// What went wrong first, and banner counts at last quiet moment.
#[derive(Default)]
struct Run {
    broken: Option<(usize, String)>,
    banners: BTreeMap<u64, u64>,
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn number(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}

/// Rules at a quiet moment; first one broken, in words.
fn broken_rule(run: &mut Run, expect: &Expect, state: &Value) -> Option<String> {
    if state["list"] != state["freshList"] {
        return Some(format!(
            "chat list differs from a fresh load.\n   held: {}\n  fresh: {}",
            state["list"], state["freshList"]
        ));
    }
    if expect.open != 0 && state["chat"] != state["freshChat"] {
        return Some(format!(
            "open chat {} differs from a fresh load.\n   held: {}\n  fresh: {}",
            expect.open, state["chat"], state["freshChat"]
        ));
    }
    if expect.new_list {
        run.banners.clear();
    }
    let empty = Vec::new();
    let notes = state["notes"].as_array().unwrap_or(&empty);
    let rows = state["freshList"].as_array().unwrap_or(&empty);
    if expect.active && expect.open != 0 {
        let unread = rows
            .iter()
            .find(|row| number(row, "chat_id") == u64::from(expect.open))
            .map_or(0, |row| number(row, "unread_count"));
        if unread != 0 {
            return Some(format!(
                "chat {} is on screen with {unread} unread.",
                expect.open
            ));
        }
    }
    let mut up = BTreeSet::new();
    let mut banners = BTreeMap::new();
    for note in notes {
        let chat = number(note, "chat");
        banners.insert(chat, number(note, "banners"));
        let raised =
            number(note, "banners").saturating_sub(run.banners.get(&chat).copied().unwrap_or(0));
        let room = u32::try_from(chat)
            .ok()
            .and_then(|chat| expect.room.get(&chat).copied())
            .unwrap_or(0);
        if raised > room {
            return Some(format!(
                "chat {chat} raised {raised} banners; only {room} of step's arrivals landed with \
                 it off screen."
            ));
        }
        if note["up"] != Value::Bool(true) {
            continue;
        }
        up.insert(chat);
        if expect.active && chat == u64::from(expect.open) {
            return Some(format!(
                "a notification is up for chat {chat}, which is on screen."
            ));
        }
        let Some(row) = rows.iter().find(|row| number(row, "chat_id") == chat) else {
            return Some(format!(
                "a notification is up for chat {chat}, which is not listed."
            ));
        };
        let unread = number(row, "unread_count");
        if unread == 0 {
            return Some(format!(
                "a notification is up for chat {chat}, which has nothing unread: {note}"
            ));
        }
        let sender = text(row, "preview_sender");
        let said = if sender.is_empty() {
            text(row, "preview")
        } else {
            format!("{sender}: {}", text(row, "preview"))
        };
        if text(note, "summary") != text(row, "name") || text(note, "body") != said {
            return Some(format!(
                "chat {chat}'s notification does not say what its row says.\n  note: {note}\n   row: {row}"
            ));
        }
    }
    for chat in &expect.announced {
        if !up.contains(&u64::from(*chat)) {
            return Some(format!(
                "messages arrived in chat {chat}, nothing else happened to it, and no \
                 notification is up. Notes: {}",
                state["notes"]
            ));
        }
    }
    run.banners = banners;
    None
}

/// How late fake answers, by seed: an answer still out when next event lands is where orders
/// differ. Listing's delay and `STALE` (messages) answer with what was read before sleeping, as
/// core can.
fn pace(rng: &mut Rng) -> Vec<(&'static str, usize)> {
    vec![
        ("PIIRIT_FAKE_CHATLIST_DELAY_MS", rng.pick(&[0, 40, 120])),
        (
            "PIIRIT_FAKE_CHATLIST_ITEMS_DELAY_MS",
            rng.pick(&[0, 30, 90]),
        ),
        ("PIIRIT_FAKE_FETCH_DELAY_MS", rng.pick(&[0, 30, 90])),
        ("PIIRIT_FAKE_STALE_MS", rng.pick(&[0, 60, 150])),
        ("PIIRIT_FAKE_EVENT_DELAY_MS", rng.pick(&[0, 0, 30])),
    ]
}

/// Hand fake its next lines, whole: written beside, then moved in.
fn drop_script(script: &Path, lines: &[String], mark: u32) {
    let mut text = lines.join("\n");
    write!(text, "\nmark {mark}\n").ok();
    let beside = script.with_extension("next");
    std::fs::write(&beside, text).expect("write the script");
    std::fs::rename(&beside, script).expect("hand the script over");
}

const POLL: Duration = Duration::from_millis(10);
/// Twenty seconds: fake's answers are tens of ms; loaded runner may take seconds. Longer and
/// nextest's kill comes before seed is printed.
const POLLS: u32 = 2000;

/// Wait till app has every event up to marker `mark`.
fn await_mark(
    plan: &mut common::Plan,
    probe: Probe,
    run: &Rc<RefCell<Run>>,
    index: usize,
    mark: u32,
) {
    let going = Rc::clone(run);
    plan.poll(POLL, POLLS, move |last| {
        if going.borrow().broken.is_some() {
            return true;
        }
        let done = probe.number("marked") >= mark;
        if last && !done {
            going.borrow_mut().broken = Some((
                index,
                format!(
                    "events never all reached the app (marker {mark}, got {}).",
                    probe.number("marked")
                ),
            ));
        }
        done
    });
}

/// Plan one step: its turns, then quiet, fresh models, rules.
fn plan_step(
    plan: &mut common::Plan,
    probe: Probe,
    run: &Rc<RefCell<Run>>,
    script: &Path,
    index: usize,
    step: &Step,
    mark: &mut u32,
) {
    for phase in &step.phases {
        *mark += 1;
        let (reader, this_mark) = (phase.reader, *mark);
        let going = Rc::clone(run);
        plan.after_busy(0, move || {
            if going.borrow().broken.is_some() {
                return;
            }
            match reader {
                Some(Reader::Open(chat)) => probe.call("open", &[chat.into()]),
                Some(Reader::Reach(chat)) => probe.call("reach", &[chat.into()]),
                Some(Reader::Close) => probe.call("close", &[]),
                Some(Reader::MarkRead(chat)) => probe.call("markRead", &[chat.into()]),
                Some(Reader::Switch(account)) => probe.call(
                    "load",
                    &[
                        QString::from(common::page_url("ChatListPage.qml")).into(),
                        account.into(),
                    ],
                ),
                Some(Reader::Away) => probe.call("setActive", &[false.into()]),
                Some(Reader::Back) => probe.call("setActive", &[true.into()]),
                None => String::new(),
            };
        });
        // Chat read whole before more happens: model reads once on open, so change landing
        // mid-read is missed till next one. Orders played start after it.
        if let Some(Reader::Open(chat) | Reader::Reach(chat)) = reader {
            let going = Rc::clone(run);
            plan.poll(POLL, POLLS, move |last| {
                if going.borrow().broken.is_some() {
                    return true;
                }
                let open = probe.number("pushed") == chat && probe.call("opened", &[]) == "yes";
                if last && !open {
                    going.borrow_mut().broken = Some((index, format!("chat {chat} never opened.")));
                }
                open
            });
        }
        let (going, at, lines) = (Rc::clone(run), script.to_path_buf(), phase.script.clone());
        plan.after_busy(0, move || {
            if going.borrow().broken.is_none() {
                drop_script(&at, &lines, this_mark);
            }
        });
        await_mark(plan, probe, run, index, this_mark);
    }
    // App's own calls (mark seen) make core speak after script's marker: once quiet, one more
    // marker, then quiet again.
    *mark += 1;
    let (going, at, this_mark) = (Rc::clone(run), script.to_path_buf(), *mark);
    plan.after(0, move || {
        if going.borrow().broken.is_none() {
            drop_script(&at, &[], this_mark);
        }
    });
    await_mark(plan, probe, run, index, this_mark);
    let (going, expect) = (Rc::clone(run), step.expect.clone());
    plan.after(0, move || {
        if going.borrow().broken.is_none() {
            probe.call("freshen", &[expect.account.into(), expect.open.into()]);
        }
    });
    let going = Rc::clone(run);
    plan.poll(POLL, POLLS, move |last| {
        if going.borrow().broken.is_some() {
            return true;
        }
        let fresh = probe.call("fresh", &[]) == "yes";
        if last && !fresh {
            going.borrow_mut().broken = Some((index, "fresh models never loaded.".into()));
        }
        fresh
    });
    let (going, expect) = (Rc::clone(run), step.expect.clone());
    plan.after(0, move || {
        if going.borrow().broken.is_some() {
            return;
        }
        let dump = probe.call("state", &[]);
        let broken = match serde_json::from_str::<Value>(&dump) {
            Ok(state) => broken_rule(&mut going.borrow_mut(), &expect, &state),
            Err(err) => Some(format!("probe's state is not JSON ({err}): {dump}")),
        };
        if let Some(rule) = broken {
            going.borrow_mut().broken = Some((index, rule));
        }
        probe.call("stale", &[]);
    });
}

/// Seed's pace and steps: one stream, so what is checked of a seed is what is played.
fn order(seed: u64, count: usize) -> (Vec<(&'static str, usize)>, Vec<Step>) {
    let mut world = World::new(seed);
    let pace = pace(&mut world.rng);
    let steps = (0..count).map(|_| world.step()).collect();
    (pace, steps)
}

fn play(seed: u64, count: usize) {
    let temp = common::temp_tree(&format!("event-orders-{seed}"));
    let script: PathBuf = temp.join("script");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    let (pace, steps) = order(seed, count);

    // SAFETY: single-threaded; set pre-Qt and before server inherits.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_ACCOUNTS", "1,2");
        std::env::set_var("PIIRIT_FAKE_SCRIPT", &script);
        for (knob, millis) in &pace {
            if *millis > 0 {
                std::env::set_var(knob, millis.to_string());
            }
        }
    }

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

    let probe = Probe {
        engine: std::ptr::addr_of_mut!(engine),
    };
    let run = Rc::new(RefCell::new(Run::default()));
    let core_ptr = std::ptr::addr_of!(core_box);
    let mut plan = common::Plan::default();
    // SAFETY: fires inside `exec()`; `core_box` outlives it.
    plan.until(1, 30, move |_| unsafe { common::ready(&*core_ptr) });
    let going = Rc::clone(&run);
    plan.after(0, move || {
        let loaded = probe.call(
            "load",
            &[
                QString::from(common::page_url("ChatListPage.qml")).into(),
                1.into(),
            ],
        );
        if loaded != "ok" {
            going.borrow_mut().broken = Some((0, format!("chat list page: {loaded}")));
        }
    });
    let going = Rc::clone(&run);
    plan.poll(POLL, POLLS, move |_| {
        going.borrow().broken.is_some() || probe.call("listLoaded", &[]) == "yes"
    });
    let mut mark = 0;
    for (index, step) in steps.iter().enumerate() {
        plan_step(&mut plan, probe, &run, &script, index, step, &mut mark);
    }
    plan.after(0, move || {
        // SAFETY: see `Probe`.
        unsafe { (*probe.engine).quit() };
    });
    plan.run();
    engine.exec();

    let broken = run.borrow_mut().broken.take();
    if let Some((index, rule)) = broken {
        panic!(
            "seed {seed}, step {index}: {rule}\nFake's answers were late by {pace:?}.\nPlayed \
             ([reader | core]; turns of a step run without waiting for answers):{}\nAgain: \
             PIIRIT_EVENT_ORDER_SEED={seed} PIIRIT_EVENT_ORDER_STEPS={count} cargo nextest run \
             --run-ignored only -E 'test(the_order_asked_for)'",
            trace(&steps, index)
        );
    }
}

/// Steps a fixed seed plays.
const STEPS: usize = 16;

macro_rules! orders {
    ($($name:ident: $seed:expr,)*) => {
        const FIXED: &[u64] = &[$($seed),*];
        $(
            #[test]
            fn $name() {
                play($seed, STEPS);
            }
        )*
    };
}

orders! {
    order_one_leaves_lists_and_notifications_true: 1,
    order_two_leaves_lists_and_notifications_true: 2,
    order_three_leaves_lists_and_notifications_true: 3,
    order_four_leaves_lists_and_notifications_true: 4,
    order_five_leaves_lists_and_notifications_true: 5,
    order_six_leaves_lists_and_notifications_true: 6,
    order_seven_leaves_lists_and_notifications_true: 7,
    order_eight_leaves_lists_and_notifications_true: 8,
    // Edits a message again while its re-read is out.
    order_eleven_leaves_lists_and_notifications_true: 11,
}

#[test]
#[ignore = "plays the seed in PIIRIT_EVENT_ORDER_SEED; run with --run-ignored only"]
fn the_order_asked_for() {
    let number = |name: &str| {
        std::env::var(name)
            .ok()
            .and_then(|value| value.parse().ok())
    };
    let seed: u64 = number("PIIRIT_EVENT_ORDER_SEED").expect("PIIRIT_EVENT_ORDER_SEED is a number");
    let steps = number("PIIRIT_EVENT_ORDER_STEPS")
        .map_or(STEPS, |steps: u64| usize::try_from(steps).unwrap_or(STEPS));
    play(seed, steps);
}

#[test]
fn a_seed_always_plays_the_same_order() {
    let play = |seed: &u64| {
        let (_, steps) = order(*seed, STEPS);
        trace(&steps, steps.len())
    };
    assert_eq!(play(&7), play(&7), "one seed gave two orders");
    assert_ne!(play(&7), play(&8), "two seeds gave one order");
    // Every kind of happening and move turns up, or rules above prove less than they say.
    let all: String = FIXED.iter().map(play).collect();
    for kind in [
        "arrive", "edit", "delete", "read", "Open", "Reach", "Close", "MarkRead", "Switch", "Away",
        "Back",
    ] {
        assert!(all.contains(kind), "fixed seeds never play {kind}");
    }
}
