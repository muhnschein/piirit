//! Chat list QML type.
//!
//! Any message moves its chat to top. Rebuild loses scroll and redraws all, so this
//! reconciles: moves moved row, refetches changed chats only.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use deltachat_jsonrpc::{RpcClient, RpcError};
use qmetaobject::*;
use serde_json::json;

use crate::chat::{is_group_info, is_leavable, message_entries};
use crate::core::connection;
use crate::json;
use crate::models::{ChatListItem, ChatListModel};
use crate::transcripts::{self, Change, Previews};

/// Notification chat picture side, pixels: lipstick draws it at `Theme.iconSizeMedium` (64 at
/// ratio 1, 128 at 2).
const NOTIFICATION_PICTURE: i32 = 128;

/// One account's chats, most recent first.
///
/// ```qml
/// ChatList { id: chats; account_id: page.accountId }
/// SilicaListView { model: chats.rows }
/// ```
#[derive(QObject, Default)]
// Bools are QML properties; folding them hides them from QML.
#[allow(clippy::struct_excessive_bools)]
pub struct ChatList {
    base: qt_base_class!(trait QObject),

    /// Account. Setting reloads.
    pub account_id: qt_property!(u32; WRITE set_account_id NOTIFY account_changed),
    /// Account changed.
    pub account_changed: qt_signal!(),

    /// Search filter; empty: all.
    pub query: qt_property!(QString; WRITE set_query NOTIFY query_changed),
    /// Query changed.
    pub query_changed: qt_signal!(),

    /// Show archived chats, not ordinary. Ordinary still listed, unshown: arrivals announce
    /// from them. Turning on turns `unread_only`,
    /// `chats_only`, `channels_only` off.
    pub archived: qt_property!(bool; WRITE set_archived NOTIFY archived_changed),
    /// Archived flag changed.
    pub archived_changed: qt_signal!(),

    /// Chats this contact is in, archived too; 0: all.
    /// Core ignores `query`, `archived` and `for_forwarding` then.
    pub contact_id: qt_property!(u32; WRITE set_contact_id NOTIFY contact_changed),
    /// Contact changed.
    pub contact_changed: qt_signal!(),

    /// Forwardable chats only. Core drops ones forward would refuse (device chat).
    pub for_forwarding: qt_property!(bool; WRITE set_for_forwarding NOTIFY for_forwarding_changed),
    /// Forwarding flag changed.
    pub for_forwarding_changed: qt_signal!(),

    /// Unread only, filtered here (`get_chatlist_entries` has no flag). Read while on stays
    /// (`kept`): no vanishing under thumb.
    pub unread_only: qt_property!(bool; WRITE set_unread_only NOTIFY unread_only_changed),
    /// Unread filter changed.
    pub unread_only_changed: qt_signal!(),
    /// Release chats read since filter on (app resume).
    pub forget_read: qt_method!(fn(&mut self)),

    /// Chats only, no channels. Turning on turns `channels_only` off.
    pub chats_only: qt_property!(bool; WRITE set_chats_only NOTIFY kind_filter_changed),
    /// Channels only. Turning on turns `chats_only` off.
    pub channels_only: qt_property!(bool; WRITE set_channels_only NOTIFY kind_filter_changed),
    /// Either kind filter changed.
    pub kind_filter_changed: qt_signal!(),
    /// List holds a channel: kind filters offered. Last one gone turns them off.
    pub has_channels: qt_property!(bool; NOTIFY rows_changed),

    /// Reader setting: announce muted-group reply to own message (reference clients' mentions).
    /// Groups only: muted 1:1 was muted for that person.
    pub notify_mentions: qt_property!(bool; NOTIFY notify_mentions_changed),
    /// Setting changed.
    pub notify_mentions_changed: qt_signal!(),
    /// Nobody hears announcements, restatements: none noted, nothing read for them.
    pub silent: qt_property!(bool),
    /// See `note_shown`.
    pub note_shown: qt_method!(fn(&mut self, chat_id: u32, count: u32)),
    /// Reader took chat's notification down: later ones never say its messages again.
    pub note_dismissed: qt_method!(fn(&mut self, chat_id: u32)),

    /// Events only noted, no core reads; one refresh once false. Cover off screen.
    pub paused: qt_property!(bool; WRITE set_paused NOTIFY paused_changed),
    /// Paused changed.
    pub paused_changed: qt_signal!(),

    /// Rows for `SilicaListView`.
    pub rows: qt_property!(RefCell<ChatListModel>; CONST),

    /// Row count.
    pub count: qt_property!(u32; READ count NOTIFY rows_changed),
    // Stored, not counted: headings read these inside model reset, where row list is
    // mutably borrowed (panic).
    /// Pinned count: whether to head the two groups.
    pub pinned_count: qt_property!(u32; NOTIFY rows_changed),
    /// Unpinned count, same decision.
    pub unpinned_count: qt_property!(u32; NOTIFY rows_changed),
    /// Unread across all chats, muted too, for cover.
    pub unread_total: qt_property!(u32; READ unread_total NOTIFY rows_changed),
    /// Cover people: JSON array of `{"chat_id", "name", "color", "avatar_path", "unread_count"}`
    /// in list order, no self or device chat. String: cover lays grid in one pass, repeating few.
    pub cover_people: qt_property!(QString; READ cover_people NOTIFY rows_changed),
    /// Emitted after `rows` change.
    pub rows_changed: qt_signal!(),

    /// Message arrived. `IncomingMsg` only, once chat's row landed. Muted, or nothing unread left
    /// (read meanwhile): not announced. `sender`, `preview`: message's own, not row's (own later
    /// message or draft may top it). `sender`: name in group, empty in 1:1. `picture`: round copy
    /// of chat's picture (PNG in cache), empty for none.
    pub message_arrived: qt_signal!(
        chat_id: u32,
        chat_name: QString,
        sender: QString,
        preview: QString,
        picture: QString
    ),

    /// Messages changed without arrival (edit, delete, read), row read back; chat gone from list
    /// (deleted, archived, blocked): nothing unread. Words are announced message's while it is
    /// there, else row's (muted chat: silent then). Listener knows if a notification is up.
    pub message_restated: qt_signal!(
        chat_id: u32,
        chat_name: QString,
        sender: QString,
        preview: QString,
        unread: u32
    ),

    /// Load failed; core's message.
    pub error: qt_signal!(message: QString),

    /// Reload whole list.
    pub reload: qt_method!(fn(&mut self)),

    /// Feed `core_event`; other accounts ignored.
    pub handle_event:
        qt_method!(fn(&mut self, context_id: u32, kind: QString, payload_json: QString)),

    /// Mark chat read, unopened.
    pub mark_read: qt_method!(fn(&mut self, chat_id: u32)),
    /// Put one unread back until opened.
    pub mark_unread: qt_method!(fn(&mut self, chat_id: u32)),
    /// Pin, or back to time order.
    pub set_pinned: qt_method!(fn(&mut self, chat_id: u32, pinned: bool)),
    /// Mute `seconds`; -1 forever, 0 unmute.
    pub set_mute_duration: qt_method!(fn(&mut self, chat_id: u32, seconds: i32)),
    /// Move chat out of list.
    pub archive: qt_method!(fn(&mut self, chat_id: u32)),
    /// Accept contact request. QML calls.
    pub accept_chat: qt_method!(fn(&mut self, chat_id: u32)),
    /// Block contact request sender. QML calls.
    pub block_chat: qt_method!(fn(&mut self, chat_id: u32)),
    /// Move chat back to ordinary list.
    pub unarchive: qt_method!(fn(&mut self, chat_id: u32)),
    /// Delete chat and messages on device.
    pub delete_chat: qt_method!(fn(&mut self, chat_id: u32)),

    /// Arrived messages by chat, no refresh has asked for yet, or put back (`read_since_ask`).
    /// Apart from own refresh, rarely landing: core follows `IncomingMsg` with
    /// `ChatlistItemChanged`, `ChatlistChanged` same ms, staling it (`generation`).
    pending_announcements: Arrivals,

    /// Edited, deleted, read chats awaiting read back. As `pending_announcements`.
    pending_restatements: HashSet<u32>,

    /// Arrivals refresh in flight settles: noted before it asked, so it reads their rows. Later
    /// ones wait for next (rows it lands may predate them).
    announcing: Arrivals,
    /// As `announcing`, of `pending_restatements`.
    restating: HashSet<u32>,
    /// Announced messages by chat, oldest first, till chat has nothing unread: notification says
    /// last one still there. 0 stands for those of notification `note_shown` named.
    told: Arrivals,
    /// `note_shown` chats and counts, next refresh reads them.
    shown_before: HashMap<u32, u32>,
    /// As `announcing`, of `shown_before`.
    taking_over: HashMap<u32, u32>,
    /// Chats read (`MsgsNoticed`) since last refresh asked: arrival that refresh settles waits.
    read_since_ask: HashSet<u32>,

    /// Counts refreshes: stale answer must not land on newer (page sets `account_id`,
    /// `archived`, each fetching; search per keystroke).
    generation: u64,

    /// Owed, not yet asked. Reused rows are as old as last kept answer (mark read, message
    /// elsewhere: badge back for good): owed chats refetched until one lands.
    awaiting: Awaiting,

    /// What refresh in flight asks; back to `awaiting` if it fails or a newer one replaces it.
    asking: Awaiting,

    /// Generation of refresh in flight. One at a time: arrival is three events, burst hundreds;
    /// those wait in `awaiting` for one refresh after it lands (`again`).
    in_flight: Option<u64>,

    /// Asked while one in flight or paused.
    again: bool,

    /// Account, query or filter changed: answer in flight is for old ones. Acted on from event
    /// loop, once QML has set every property (`paused` may come after `account_id`).
    restart_due: bool,

    /// Every chat core listed, unfiltered: refresh, announcements read here. Cover reads `rows`.
    all_rows: Vec<ChatListItem>,

    /// Unread since filter on. Cleared on filter on and by `forget_read`.
    kept: HashSet<u32>,

    /// Told of transcript changes (`transcripts::follow`).
    following: bool,
    /// `transcripts::epoch` when refresh in flight read transcripts.
    asked_epoch: u64,
}

impl ChatList {
    /// Row count.
    pub fn count(&self) -> u32 {
        u32::try_from(self.rows.borrow().iter().count()).unwrap_or(u32::MAX)
    }

    /// Unread across all chats.
    pub fn unread_total(&self) -> u32 {
        self.rows
            .borrow()
            .iter()
            .fold(0u32, |total, row| total.saturating_add(row.unread_count))
    }

    /// People JSON; see property.
    pub fn cover_people(&self) -> QString {
        let people: Vec<serde_json::Value> = self
            .rows
            .borrow()
            .iter()
            .filter(|row| !row.is_self_talk && !row.is_device_talk)
            .map(|row| {
                json!({
                    "chat_id": row.chat_id,
                    "name": row.name.to_string(),
                    "color": row.color.to_string(),
                    "avatar_path": row.avatar_path.to_string(),
                    "unread_count": row.unread_count,
                })
            })
            .collect();
        serde_json::Value::Array(people).to_string().into()
    }

    /// Set account; reload if changed.
    pub fn set_account_id(&mut self, account_id: u32) {
        if self.account_id != account_id {
            self.account_id = account_id;
            // Chat, message ids are per account.
            self.pending_announcements.clear();
            self.pending_restatements.clear();
            self.announcing.clear();
            self.restating.clear();
            self.read_since_ask.clear();
            self.told.clear();
            self.shown_before.clear();
            self.taking_over.clear();
            self.account_changed();
            // Chat ids are per profile: no held row or answer on its way fits new one. Model
            // keeps old rows till then (no flash); page switching hides them.
            self.all_rows.clear();
            self.in_flight = None;
            self.restart(Refresh::All);
        }
    }

    /// Reload every row.
    pub fn reload(&mut self) {
        self.refresh(Refresh::All);
    }

    /// Apply one core event.
    pub fn handle_event(&mut self, context_id: u32, kind: QString, payload_json: QString) {
        if context_id != self.account_id || self.account_id == 0 {
            return;
        }
        let kind = kind.to_string();
        if !matches!(
            kind.as_str(),
            "IncomingMsg"
                | "MsgsChanged"
                // Deleted message may be row's preview.
                | "MsgDeleted"
                | "MsgsNoticed"
                | "MsgDelivered"
                | "MsgRead"
                | "MsgFailed"
                // Pin, mute, archive, delete land here.
                | "ChatModified"
                | "ChatDeleted"
                | "ChatlistChanged"
                | "ChatlistItemChanged"
                // Core dropped events: trust nothing held.
                | "EventChannelOverflow"
        ) {
            return;
        }
        let payload: serde_json::Value =
            serde_json::from_str(&payload_json.to_string()).unwrap_or_default();
        // No chat id (absent, null, 0): re-read all visible (upstream says so). Overflow has
        // no id, could hide anything.
        if kind == "EventChannelOverflow" {
            self.refresh(Refresh::All);
            return;
        }
        let chat_id = json::u32_opt(&payload, "chatId").filter(|id| *id != 0);
        let scope = match chat_id {
            Some(chat_id) => Refresh::One(chat_id),
            // No id, no row change ("set of chats or order changed"), with every message,
            // send, draft beside `ChatlistItemChanged`. As `All`: seconds on long list.
            None if kind == "ChatlistChanged" => Refresh::Order,
            None => Refresh::All,
        };
        if let Some(chat_id) = chat_id.filter(|_| !self.silent) {
            self.note(&kind, chat_id, json::u32_opt(&payload, "msgId"));
        }
        self.refresh(scope);
    }

    /// Note what event asks of chat's notification.
    fn note(&mut self, kind: &str, chat_id: u32, message_id: Option<u32>) {
        match kind {
            // Real arrivals only: MsgsChanged fires for sends, receipts, pins.
            "IncomingMsg" => self
                .pending_announcements
                .entry(chat_id)
                .or_default()
                .extend(message_id.filter(|id| *id != 0)),
            // Edit (MsgsChanged), delete (MsgDeleted) restate it; any MsgsChanged too.
            "MsgsChanged" | "MsgDeleted" => {
                self.pending_restatements.insert(chat_id);
            }
            // Read here or on another device: nothing unread left to announce.
            "MsgsNoticed" => {
                self.pending_restatements.insert(chat_id);
                self.read_since_ask.insert(chat_id);
            }
            _ => {}
        }
    }

    /// Chat's notification of `count` messages, from before this list was made, is up: withdrawn
    /// as own ones.
    pub fn note_shown(&mut self, chat_id: u32, count: u32) {
        self.shown_before.insert(chat_id, count);
        self.refresh(Refresh::Order);
    }

    /// See `note_dismissed`.
    pub fn note_dismissed(&mut self, chat_id: u32) {
        self.told.remove(&chat_id);
    }

    /// Set query, reload if changed. Only order: held rows reused, only new ones read (else
    /// clearing search re-reads whole list).
    pub fn set_query(&mut self, query: QString) {
        if self.query.to_string() != query.to_string() {
            self.query = query;
            self.query_changed();
            self.restart(Refresh::Order);
        }
    }

    /// Show archived, or ordinary chats. Only order: held rows reused, shown once other
    /// listing lands (filtering now would flash empty list).
    pub fn set_archived(&mut self, archived: bool) {
        if self.archived != archived {
            self.archived = archived;
            self.archived_changed();
            // Archive is short: no other filter over it.
            if archived && self.unread_only {
                self.unread_only = false;
                self.kept.clear();
                self.unread_only_changed();
            }
            if archived && (self.chats_only || self.channels_only) {
                self.chats_only = false;
                self.channels_only = false;
                self.kind_filter_changed();
            }
            self.restart(Refresh::Order);
        }
    }

    /// Only this contact's chats, or all.
    pub fn set_contact_id(&mut self, contact_id: u32) {
        if self.contact_id != contact_id {
            self.contact_id = contact_id;
            self.contact_changed();
            self.refresh(Refresh::All);
        }
    }

    /// Only forwardable chats.
    pub fn set_for_forwarding(&mut self, for_forwarding: bool) {
        if self.for_forwarding != for_forwarding {
            self.for_forwarding = for_forwarding;
            self.for_forwarding_changed();
            self.restart(Refresh::All);
        }
    }

    /// Pause, or resume with one refresh of what was owed meanwhile.
    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused {
            self.paused = paused;
            self.paused_changed();
            if !paused && (self.restart_due || (self.again && self.in_flight.is_none())) {
                self.restart_due = false;
                self.start_refresh();
            }
        }
    }

    /// Show only unread chats, or all.
    pub fn set_unread_only(&mut self, unread_only: bool) {
        if self.unread_only != unread_only {
            self.unread_only = unread_only;
            // Turned on afresh: from current unread.
            self.kept.clear();
            self.unread_only_changed();
            self.show_later();
        }
    }

    /// Show only chats without channels, or all.
    pub fn set_chats_only(&mut self, on: bool) {
        if self.chats_only != on {
            self.chats_only = on;
            self.channels_only &= !on;
            self.kind_filter_changed();
            self.show_later();
        }
    }

    /// Show only channels, or all.
    pub fn set_channels_only(&mut self, on: bool) {
        if self.channels_only != on {
            self.channels_only = on;
            self.chats_only &= !on;
            self.kind_filter_changed();
            self.show_later();
        }
    }

    /// Release chats read since filter on.
    pub fn forget_read(&mut self) {
        if self.unread_only && !self.kept.is_empty() {
            self.kept.clear();
            self.show_later();
        }
    }

    /// [`Self::show`], from event loop: callers (QML writes/calls) hold object borrowed, and
    /// new delegates' headings read `pinned_count` (second borrow).
    fn show_later(&mut self) {
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let show = queued_callback(move |(): ()| {
            if let Some(this) = ptr.as_pinned() {
                Self::show(this);
            }
        });
        show(());
    }

    /// Archived side shown. Contact's chats: one listing, none marked archived.
    fn shows_archived(&self) -> bool {
        self.archived && self.contact_id == 0
    }

    /// Rows filters pass, core order.
    fn shown(&mut self) -> Vec<ChatListItem> {
        let (chats_only, channels_only) = (self.chats_only, self.channels_only);
        let archived = self.shows_archived();
        let kind = move |row: &ChatListItem| {
            if row.is_archived != archived {
                false
            } else if chats_only {
                !row.is_channel
            } else if channels_only {
                row.is_channel
            } else {
                true
            }
        };
        if !self.unread_only {
            return self
                .all_rows
                .iter()
                .filter(|row| kind(row))
                .cloned()
                .collect();
        }
        // Gone chats' ids dropped too.
        let listed: HashSet<u32> = self.all_rows.iter().map(|row| row.chat_id).collect();
        self.kept.retain(|id| listed.contains(id));
        for row in &self.all_rows {
            if row.unread_count > 0 {
                self.kept.insert(row.chat_id);
            }
        }
        self.all_rows
            .iter()
            .filter(|row| kind(row) && self.kept.contains(&row.chat_id))
            .cloned()
            .collect()
    }

    /// Bring model in line with `all_rows` and filter.
    fn show(this: QObjectPinned<'_, Self>) {
        let (target, kind_dropped) = {
            let mut this_mut = this.borrow_mut();
            this_mut.has_channels = this_mut.all_rows.iter().any(|row| row.is_channel);
            // Pills hide with last channel: filter they'd turn off goes too.
            let kind_dropped =
                !this_mut.has_channels && (this_mut.chats_only || this_mut.channels_only);
            if kind_dropped {
                this_mut.chats_only = false;
                this_mut.channels_only = false;
            }
            let target = this_mut.shown();
            // Count before setting rows: setting makes QML read counts.
            let pinned = target.iter().filter(|row| row.is_pinned).count();
            this_mut.pinned_count = u32::try_from(pinned).unwrap_or(u32::MAX);
            this_mut.unpinned_count =
                u32::try_from(target.len().saturating_sub(pinned)).unwrap_or(u32::MAX);
            (target, kind_dropped)
        };
        {
            let this_ref = this.borrow();
            let mut rows = this_ref.rows.borrow_mut();
            reconcile(&mut rows, target);
        }
        this.borrow().rows_changed();
        if kind_dropped {
            this.borrow().kind_filter_changed();
        }
    }

    /// Register once for transcript changes; registration ends with this object.
    fn follow_transcripts(&mut self) {
        if std::mem::replace(&mut self.following, true) {
            return;
        }
        let alive: QPointer<Self> = QPointer::from(&*self);
        let ptr = alive.clone();
        // Deferred: teller's stack may hold this object.
        let changed = queued_callback(move |change: Change| {
            if let Some(this) = ptr.as_pinned() {
                if this.borrow_mut().owe_voice_rows(change) {
                    this.borrow_mut().refresh(Refresh::Order);
                }
            }
        });
        transcripts::follow(move |change| {
            if alive.is_null() {
                return false;
            }
            changed(change);
            true
        });
    }

    /// Owe rows whose last message is voice `change` touches. False: none.
    fn owe_voice_rows(&mut self, change: Change) -> bool {
        let account = self.account_id;
        let chats: Vec<u32> = self
            .all_rows
            .iter()
            .filter(|row| {
                row.voice_message_id != 0
                    && match change {
                        Change::All => true,
                        Change::Message(key) => key == (account, row.voice_message_id),
                    }
            })
            .map(|row| row.chat_id)
            .collect();
        for chat_id in &chats {
            self.awaiting.add(Refresh::One(*chat_id));
        }
        // Notification up may say it: transcript in, or core's words back.
        let told = self.told.iter().filter(|(_, messages)| match change {
            Change::All => true,
            Change::Message((of, id)) => of == account && messages.contains(&id),
        });
        let told: Vec<u32> = told.map(|(chat_id, _)| *chat_id).collect();
        let any = !chats.is_empty() || !told.is_empty();
        if !self.silent {
            self.pending_restatements.extend(chats);
            self.pending_restatements.extend(told);
        }
        any
    }

    /// Accept contact request; chat becomes ordinary.
    pub fn accept_chat(&mut self, chat_id: u32) {
        self.act(chat_id, "accept_chat", serde_json::Value::Null);
    }

    /// Block contact request sender.
    pub fn block_chat(&mut self, chat_id: u32) {
        self.act(chat_id, "block_chat", serde_json::Value::Null);
    }

    /// Mark chat read.
    pub fn mark_read(&mut self, chat_id: u32) {
        self.act(chat_id, "marknoticed_chat", serde_json::Value::Null);
    }

    /// Mark chat unread: `markfresh_chat` sets last incoming fresh (one unread until opened).
    /// No incoming message: left alone.
    pub fn mark_unread(&mut self, chat_id: u32) {
        self.act(chat_id, "markfresh_chat", serde_json::Value::Null);
    }

    /// Pin or unpin.
    pub fn set_pinned(&mut self, chat_id: u32, pinned: bool) {
        let visibility = if pinned { "Pinned" } else { "Normal" };
        self.act(chat_id, "set_chat_visibility", json!([visibility]));
    }

    /// Mute `seconds`; -1 forever, 0 unmute.
    pub fn set_mute_duration(&mut self, chat_id: u32, seconds: i32) {
        let account_id = self.account_id;
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };
        let done = self.row_callback(chat_id);
        runtime.spawn(async move {
            done(crate::mute::apply(&rpc, account_id, chat_id, seconds).await);
        });
    }

    /// Move chat out of list.
    pub fn archive(&mut self, chat_id: u32) {
        self.act(chat_id, "set_chat_visibility", json!(["Archived"]));
    }

    /// Move chat back to ordinary list.
    pub fn unarchive(&mut self, chat_id: u32) {
        self.act(chat_id, "set_chat_visibility", json!(["Normal"]));
    }

    /// Delete chat and messages on device. Group or followed channel left first (reference
    /// clients): else others keep account in, next message brings it back.
    pub fn delete_chat(&mut self, chat_id: u32) {
        let account_id = self.account_id;
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };
        let done = self.row_callback(chat_id);
        runtime.spawn(async move {
            done(leave_and_delete(&rpc, account_id, chat_id).await);
        });
    }

    /// Call `method` on `(account, chat)` plus `extra`, then refresh row (core doesn't
    /// announce all).
    fn act(&mut self, chat_id: u32, method: &'static str, extra: serde_json::Value) {
        let account_id = self.account_id;
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let mut params = vec![json!(account_id), json!(chat_id)];
        if let serde_json::Value::Array(rest) = extra {
            params.extend(rest);
        }

        let done = self.row_callback(chat_id);
        runtime.spawn(async move {
            let result = rpc
                .call::<_, ()>(method, params)
                .await
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// Done: refresh row (core doesn't announce all), or tell failure.
    fn row_callback(&self, chat_id: u32) -> impl Fn(Result<(), String>) + Send + Sync + Clone {
        let ptr: QPointer<Self> = QPointer::from(self);
        queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => this.borrow_mut().refresh(Refresh::One(chat_id)),
                Err(err) => this.borrow().error(err.into()),
            }
        })
    }

    /// Announcements landed refresh asked for (`announcing`), of chats with something unread
    /// (core says `IncomingMsg` for fresh only: none left = read meanwhile). Read since refresh
    /// asked: row may predate read, next refresh (asked for it) settles.
    fn settled_announcements(
        &mut self,
        notices: &Notices,
    ) -> Vec<(u32, QString, QString, QString, QString)> {
        let waiting = std::mem::take(&mut self.announcing);
        let mut announcements = Vec::new();
        for (chat_id, messages) in waiting {
            if self.read_since_ask.contains(&chat_id) {
                let held = self.pending_announcements.entry(chat_id).or_default();
                held.splice(0..0, messages);
                continue;
            }
            let Some((heard, words)) = notices.arrived.get(&chat_id) else {
                continue;
            };
            let row =
                Self::row_of(&self.all_rows, notices, chat_id).filter(|row| row.unread_count > 0);
            if let Some(row) = row {
                self.told.entry(chat_id).or_default().extend(heard);
                announcements.push((
                    chat_id,
                    row.name.clone(),
                    words.sender.as_str().into(),
                    words.text.as_str().into(),
                    Self::notification_picture(&row.avatar_path),
                ));
            }
        }
        announcements
    }

    /// Chat's row, listed or read beside list.
    fn row_of<'a>(
        rows: &'a [ChatListItem],
        notices: &'a Notices,
        chat_id: u32,
    ) -> Option<&'a ChatListItem> {
        rows.iter()
            .chain(&notices.unlisted)
            .find(|row| row.chat_id == chat_id)
    }

    /// Row's text as notification says it.
    fn notice_of(row: &ChatListItem) -> QString {
        if row.notice.is_empty() {
            row.preview.clone()
        } else {
            row.notice.clone()
        }
    }

    /// Chat picture as the notification shows it: round copy, `""` for none.
    fn notification_picture(avatar_path: &QString) -> QString {
        let path = avatar_path.to_string();
        if path.is_empty() {
            return QString::default();
        }
        crate::pictures::round_copy(&path, NOTIFICATION_PICTURE)
            .map(QString::from)
            .unwrap_or_default()
    }

    /// Waiting restatements, rows current, and chats told of with nothing unread left: read,
    /// archived, blocked, deleted, or none of the messages told is there. Filtered-out ones
    /// kept: their notifications stay up.
    fn settled_restatements(
        &mut self,
        notices: &Notices,
    ) -> Vec<(u32, QString, QString, QString, u32)> {
        self.taking_over.clear();
        for (chat_id, replies) in &notices.recovered {
            put_in(&mut self.told, *chat_id, replies);
        }
        let mut waiting = std::mem::take(&mut self.restating);
        let mut over = HashSet::new();
        for (chat_id, messages) in &self.told {
            let row = Self::row_of(&self.all_rows, notices, *chat_id);
            let unread = row.map_or(0, |row| row.unread_count);
            // Taken over, words not known: stays. Muted: no later one deleted may leave its own.
            let unknown = messages.contains(&0)
                && (messages.len() == 1 || !row.is_some_and(|row| row.is_muted));
            let none_left =
                waiting.contains(chat_id) && !unknown && !notices.standing.contains_key(chat_id);
            if unread == 0 || none_left {
                over.insert(*chat_id);
            }
        }
        self.told.retain(|chat_id, _| !over.contains(chat_id));
        waiting.extend(&over);

        let mut restatements = Vec::new();
        for chat_id in waiting {
            let row = Self::row_of(&self.all_rows, notices, chat_id);
            if over.contains(&chat_id) {
                let name = row.map(|row| row.name.clone()).unwrap_or_default();
                restatements.push((chat_id, name, QString::default(), QString::default(), 0));
                continue;
            }
            let Some(row) = row else { continue };
            let (sender, text) = match notices.standing.get(&chat_id) {
                Some(words) => (words.sender.as_str().into(), words.text.as_str().into()),
                // Message told of not known: row's, unless reader's own (draft, sent), or chat is
                // muted: only a reply to reader was told, row may be anybody's.
                None if row.summary_state < OUTGOING && !row.is_muted => {
                    (row.preview_sender.clone(), Self::notice_of(row))
                }
                None => continue,
            };
            restatements.push((chat_id, row.name.clone(), sender, text, row.unread_count));
        }
        restatements
    }

    /// First screenful of first load shown early, unless newer asked since `generation`.
    /// Settles nothing (owed answers, announcements wait for whole list).
    fn show_early(&self, generation: u64) -> impl Fn(Vec<ChatListItem>) + Send + Sync + Clone {
        let ptr: QPointer<Self> = QPointer::from(self);
        queued_callback(move |rows: Vec<ChatListItem>| {
            let Some(this) = ptr.as_pinned() else { return };
            if this.borrow().in_flight != Some(generation) {
                return;
            }
            this.borrow_mut().all_rows = rows;
            Self::show(this);
        })
    }

    /// Bring model in line with core: refetch per [`Refresh`] plus `awaiting`, reuse rest.
    fn refresh(&mut self, scope: Refresh) {
        if self.account_id == 0 {
            return;
        }
        self.awaiting.add(scope);
        if self.paused || self.in_flight.is_some() || self.restart_due {
            self.again = true;
            return;
        }
        self.start_refresh();
    }

    /// Account, query, filter changed: answer in flight is for old ones, ask anew.
    fn restart(&mut self, scope: Refresh) {
        self.awaiting.add(scope);
        if self.restart_due {
            return;
        }
        self.restart_due = true;
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let kick = queued_callback(move |(): ()| {
            if let Some(this) = ptr.as_pinned() {
                let mut this_mut = this.borrow_mut();
                if !this_mut.paused {
                    this_mut.restart_due = false;
                    this_mut.start_refresh();
                }
            }
        });
        kick(());
    }

    /// Refresh `generation` answered: rows and announcements, then refresh owed meanwhile.
    fn landed(
        this: QObjectPinned<'_, Self>,
        generation: u64,
        result: Result<(Vec<ChatListItem>, Notices), String>,
    ) {
        // Superseded: newer one asks this one's chats too.
        if this.borrow().in_flight != Some(generation) {
            return;
        }
        {
            let mut this_mut = this.borrow_mut();
            this_mut.in_flight = None;
            let asked = std::mem::take(&mut this_mut.asking);
            if result.is_err() {
                this_mut.awaiting.merge(asked);
            }
        }
        match result {
            Ok((target, notices)) => {
                this.borrow_mut().all_rows = target;
                Self::show(this);
                let announcements = this.borrow_mut().settled_announcements(&notices);
                for (chat_id, name, sender, preview, picture) in announcements {
                    this.borrow()
                        .message_arrived(chat_id, name, sender, preview, picture);
                }
                let restatements = this.borrow_mut().settled_restatements(&notices);
                for (chat_id, name, sender, preview, unread) in restatements {
                    this.borrow()
                        .message_restated(chat_id, name, sender, preview, unread);
                }
                // Transcript written or switch flipped meanwhile: voice rows read again. After
                // restatements: those owed now wait for re-read rows.
                let stale = this.borrow().asked_epoch != transcripts::epoch();
                if stale && this.borrow_mut().owe_voice_rows(Change::All) {
                    this.borrow_mut().again = true;
                }
            }
            Err(err) => this.borrow().error(err.into()),
        }
        let again = {
            let this_ref = this.borrow();
            this_ref.again && !this_ref.paused && !this_ref.restart_due
        };
        if again {
            this.borrow_mut().start_refresh();
        }
    }

    /// Notifications refresh about to start settles.
    fn owed(&mut self) -> Owed {
        // Kept across a failed or replaced refresh: this one asks their chats too.
        for (chat_id, messages) in self.pending_announcements.drain() {
            self.announcing.entry(chat_id).or_default().extend(messages);
        }
        self.restating.extend(self.pending_restatements.drain());
        self.read_since_ask.clear();
        for (chat_id, count) in self.shown_before.drain() {
            self.told.entry(chat_id).or_default().insert(0, 0);
            self.taking_over.insert(chat_id, count);
        }
        if self.silent {
            self.announcing.clear();
            self.restating.clear();
            self.told.clear();
            self.taking_over.clear();
        }
        Owed {
            arrived: self.announcing.clone(),
            restating: self.restating.clone(),
            told: self.told.clone(),
            taking_over: self.taking_over.clone(),
            mentions: self.notify_mentions,
        }
    }

    /// Ask core for `awaiting` (plus what replaced refresh asked); one in flight after.
    fn start_refresh(&mut self) {
        let account_id = self.account_id;
        self.again = false;
        if account_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        self.follow_transcripts();
        let previews = transcripts::previews();
        self.asked_epoch = transcripts::epoch();
        let archived = self.archived;
        let listing = Listing {
            account_id,
            query: self.query.to_string(),
            archived,
            for_forwarding: self.for_forwarding,
            contact_id: self.contact_id,
        };
        let cached: Vec<ChatListItem> = self.all_rows.clone();
        // Nothing held: app start, profile switch.
        let first_load = cached.is_empty();
        // Set: list scan per entry is quadratic.
        let known: HashSet<u32> = cached.iter().map(|row| row.chat_id).collect();

        let mut asked = std::mem::take(&mut self.awaiting);
        if self.in_flight.is_some() {
            asked.merge(std::mem::take(&mut self.asking));
        }
        self.asking = asked.clone();
        let owed = self.owed();
        let refetch_all = matches!(asked, Awaiting::Everything);
        let awaiting = match &asked {
            Awaiting::Chats(chats) => chats.clone(),
            Awaiting::Nothing | Awaiting::Everything => HashSet::new(),
        };

        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.in_flight = Some(generation);

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(
            move |result: Result<(Vec<ChatListItem>, Notices), String>| {
                if let Some(this) = ptr.as_pinned() {
                    Self::landed(this, generation, result);
                }
            },
        );

        let early = self.show_early(generation);

        runtime.spawn(async move {
            let result = async {
                let Entries {
                    ids: entries,
                    archived: archived_ids,
                } = listing.entries(&rpc).await?;
                // Order from core; contents from fetch, else model.
                let rows = |fresh: &HashMap<u32, ChatListItem>| -> Vec<ChatListItem> {
                    entries
                        .iter()
                        .filter_map(|chat_id| {
                            fresh.get(chat_id).cloned().or_else(|| {
                                cached.iter().find(|row| row.chat_id == *chat_id).cloned()
                            })
                        })
                        .map(|mut row| {
                            row.is_archived = archived_ids.contains(&row.chat_id);
                            row
                        })
                        .collect()
                };
                let wanted: Vec<u32> = entries
                    .iter()
                    .copied()
                    .filter(|id| refetch_all || awaiting.contains(id) || !known.contains(id))
                    .collect();
                // Core builds rows serially (1.9 s for 200 chats on desktop CPU, several times
                // on phone): screenful first. Archived turned on: its rows lead `wanted`.
                let unheld = wanted.iter().filter(|id| !known.contains(id)).count();
                let (first, rest) = if first_load || (archived && unheld > FIRST_SCREENFUL) {
                    wanted.split_at(wanted.len().min(FIRST_SCREENFUL))
                } else {
                    (wanted.as_slice(), &[][..])
                };
                let mut fresh = if first.is_empty() {
                    HashMap::new()
                } else {
                    chat_items(&rpc, account_id, first).await?
                };
                with_transcripts(previews.as_ref(), account_id, &mut fresh).await;
                with_notices(&rpc, account_id, &mut fresh).await;
                if !rest.is_empty() {
                    early(rows(&fresh));
                    let mut more = chat_items(&rpc, account_id, rest).await?;
                    with_transcripts(previews.as_ref(), account_id, &mut more).await;
                    with_notices(&rpc, account_id, &mut more).await;
                    fresh.extend(more);
                }
                let rows = rows(&fresh);
                let notices = owed
                    .read(&rpc, previews.as_ref(), account_id, &rows)
                    .await?;
                Ok::<_, String>((rows, notices))
            }
            .await;
            done(result);
        });
    }
}

/// Core's tagged `MuteDuration`: negative forever, 0 unmuted, else seconds from now.
pub(crate) fn mute_duration(seconds: i32) -> serde_json::Value {
    match seconds {
        0 => json!({"kind": "NotMuted"}),
        forever if forever < 0 => json!({"kind": "Forever"}),
        _ => json!({"kind": "Until", "duration": seconds}),
    }
}

/// First of core's `MessageState`s of reader's own messages, drafts too.
const OUTGOING: u32 = 18;

/// Message ids by chat, oldest first.
type Arrivals = HashMap<u32, Vec<u32>>;

/// What a refresh asks core to list.
struct Listing {
    account_id: u32,
    query: String,
    archived: bool,
    for_forwarding: bool,
    contact_id: u32,
}

impl Listing {
    async fn entries(&self, rpc: &RpcClient) -> Result<Entries, String> {
        let account_id = self.account_id;
        if self.contact_id == 0 {
            return chat_entries(
                rpc,
                account_id,
                &self.query,
                self.archived,
                self.for_forwarding,
            )
            .await;
        }
        Ok(Entries {
            ids: contact_entries(rpc, account_id, self.contact_id).await?,
            archived: HashSet::new(),
        })
    }
}

/// One message as its notification says it.
#[derive(Clone)]
struct Words {
    message_id: u32,
    /// Empty in 1:1.
    sender: String,
    text: String,
    /// Voice message: done transcript goes in its place.
    voice: bool,
}

/// Notification matters a refresh settles, taken as it starts.
struct Owed {
    arrived: Arrivals,
    restating: HashSet<u32>,
    told: Arrivals,
    taking_over: HashMap<u32, u32>,
    /// `ChatList::notify_mentions`.
    mentions: bool,
}

/// Read for [`Owed`].
#[derive(Clone, Default)]
struct Notices {
    /// Owed chats list leaves out: archived ones (muted chat stays there on arrival).
    unlisted: Vec<ChatListItem>,
    /// To announce, by chat: arrivals, last one's words; of muted chat, those answering reader.
    arrived: HashMap<u32, (Vec<u32>, Words)>,
    /// Notification's message now, by chat: last announced one still there.
    standing: HashMap<u32, Words>,
    /// Muted chats taken over: messages their notification can be of.
    recovered: Arrivals,
}

impl Owed {
    /// Core not answering fails refresh: owed again, nothing taken for deleted.
    async fn read(
        mut self,
        rpc: &Arc<RpcClient>,
        previews: Option<&Previews>,
        account_id: u32,
        rows: &[ChatListItem],
    ) -> Result<Notices, String> {
        let mut notices = Notices::default();
        // Unlisted chat with an arrival is archived and muted, else core brings it back.
        let arrived = self.arrived.keys().filter(|_| self.mentions);
        let outside: HashSet<u32> = arrived
            .chain(self.told.keys())
            .copied()
            .filter(|chat_id| !rows.iter().any(|row| row.chat_id == *chat_id))
            .collect();
        if !outside.is_empty() {
            let outside: Vec<u32> = outside.into_iter().collect();
            let items = chat_items(rpc, account_id, &outside).await?;
            // Neither listed nor archived: blocked.
            let kept = items.into_values().filter(|row| row.is_archived);
            notices.unlisted = kept.collect();
        }

        // Muted chat's row says anybody's words: whose reply is up has to be known by id.
        for (chat_id, count) in self.taking_over.iter().filter(|_| self.mentions) {
            let Some(row) = ChatList::row_of(rows, &notices, *chat_id)
                .filter(|row| row.is_muted && row.is_group && row.unread_count > 0)
            else {
                continue;
            };
            let newest = newest_messages(rpc, account_id, *chat_id, row.unread_count).await?;
            let replies = mentions(rpc, account_id, newest).await?;
            let mut replies = fresh(rpc, account_id, replies).await?;
            // `count` leaves out those since the takeover.
            let since = [self.told.get(chat_id), self.arrived.get(chat_id)];
            replies.retain(|id| !since.iter().flatten().any(|later| later.contains(id)));
            // Unread before those: swiped away, not to be said again.
            let up = usize::try_from(*count).unwrap_or(usize::MAX).max(1);
            replies.drain(..replies.len().saturating_sub(up));
            if !replies.is_empty() {
                put_in(&mut self.told, *chat_id, &replies);
                notices.recovered.insert(*chat_id, replies);
            }
        }

        // At once: first refresh after a day offline may owe dozens.
        let mut reads = tokio::task::JoinSet::new();
        for (chat_id, messages) in &self.arrived {
            let Some(row) = ChatList::row_of(rows, &notices, *chat_id) else {
                continue;
            };
            if row.is_muted && !(self.mentions && row.is_group) {
                continue;
            }
            let (rpc, chat_id, muted) = (rpc.clone(), *chat_id, row.is_muted);
            let mut messages = messages.clone();
            reads.spawn(async move {
                if muted {
                    messages = mentions(&rpc, account_id, messages).await?;
                }
                let words = last_words(&rpc, account_id, &messages).await?;
                Ok::<_, String>((chat_id, Some(messages), words))
            });
        }
        for chat_id in &self.restating {
            let Some(messages) = self.told.get(chat_id).cloned() else {
                continue;
            };
            let (rpc, chat_id) = (rpc.clone(), *chat_id);
            reads.spawn(async move {
                let words = last_words(&rpc, account_id, &messages).await?;
                Ok((chat_id, None, words))
            });
        }
        while let Some(read) = reads.join_next().await {
            let (chat_id, arrived, words) = read.map_err(|err| err.to_string())??;
            let Some(mut words) = words else { continue };
            if let Some(previews) = previews.filter(|_| words.voice) {
                let texts = previews.texts(account_id, vec![words.message_id]).await;
                if let Some(spoken) = texts.get(&words.message_id) {
                    words.text = voice_preview(spoken);
                }
            }
            if let Some(messages) = arrived {
                notices.arrived.insert(chat_id, (messages, words));
            } else {
                notices.standing.insert(chat_id, words);
            }
        }
        // Announced by this refresh: that message, not one before.
        for (chat_id, (_, words)) in &notices.arrived {
            notices.standing.insert(*chat_id, words.clone());
        }
        Ok(notices)
    }
}

/// Core's answer, `None` where it refuses (message deleted). Core gone, silent: error.
async fn answer(
    rpc: &RpcClient,
    method: &str,
    params: (u32, u32),
) -> Result<Option<serde_json::Value>, String> {
    match rpc.call(method, params).await {
        Ok(value) => Ok(Some(value)),
        Err(RpcError::Remote(_)) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

/// Newest of `messages` still there, as core words it for a notification; opening quote lines
/// skipped.
async fn last_words(
    rpc: &RpcClient,
    account_id: u32,
    messages: &[u32],
) -> Result<Option<Words>, String> {
    for message_id in messages.iter().rev().copied().filter(|id| *id != 0) {
        let params = (account_id, message_id);
        let Some(info) = answer(rpc, "get_message_notification_info", params).await? else {
            continue;
        };
        let said = json::str_at(&info, "summaryText");
        let mut text = said.to_string();
        if said.starts_with('>') {
            let message = answer(rpc, "get_message", params)
                .await?
                .unwrap_or_default();
            if let Some(own) = after_quote(json::str_at(&message, "text")) {
                text = own;
            }
        }
        return Ok(Some(Words {
            message_id,
            sender: json::str_at(&info, "summaryPrefix").to_string(),
            voice: said.starts_with(VOICE_MARK),
            text,
        }));
    }
    Ok(None)
}

/// `replies` in place of the 0 that stood for them in `told`.
fn put_in(told: &mut Arrivals, chat_id: u32, replies: &[u32]) {
    if let Some(messages) = told.get_mut(&chat_id) {
        messages.retain(|id| *id != 0 && !replies.contains(id));
        messages.splice(0..0, replies.iter().copied());
    }
}

/// Chat's newest messages, oldest first, `unread` ones and some between them; 500 at most.
async fn newest_messages(
    rpc: &RpcClient,
    account_id: u32,
    chat_id: u32,
    unread: u32,
) -> Result<Vec<u32>, String> {
    let entries = message_entries(rpc, account_id, chat_id).await?;
    let wanted = usize::try_from(unread)
        .unwrap_or(500)
        .saturating_add(50)
        .min(500);
    let older = entries.len().saturating_sub(wanted);
    let newest = entries.iter().skip(older);
    Ok(newest.map(|entry| entry.message_id).collect())
}

/// Those of `messages` nobody has seen or marked read.
async fn fresh(rpc: &RpcClient, account_id: u32, messages: Vec<u32>) -> Result<Vec<u32>, String> {
    if messages.is_empty() {
        return Ok(messages);
    }
    let read: HashMap<u32, serde_json::Value> = rpc
        .call("get_messages", (account_id, &messages))
        .await
        .map_err(|err| err.to_string())?;
    // `DC_STATE_IN_FRESH`.
    let fresh = |id: &u32| {
        read.get(id)
            .is_some_and(|message| json::u32_opt(message, "state") == Some(10))
    };
    Ok(messages.into_iter().filter(fresh).collect())
}

/// Those of `messages` quoting account's own (`deltachat-android` mention). Text-only quote could
/// be anyone's: not counted.
async fn mentions(
    rpc: &RpcClient,
    account_id: u32,
    messages: Vec<u32>,
) -> Result<Vec<u32>, String> {
    let read = |ids: Vec<u32>| async move {
        rpc.call::<_, HashMap<u32, serde_json::Value>>("get_messages", (account_id, ids))
            .await
            .map_err(|err| err.to_string())
    };
    let arrived = read(messages.clone()).await?;
    let answered = |id: &u32| {
        arrived
            .get(id)
            .and_then(|message| json::u32_opt(message, "/quote/messageId"))
            .filter(|quoted| *quoted != 0)
    };
    let quotes: Vec<u32> = messages.iter().filter_map(answered).collect();
    if quotes.is_empty() {
        return Ok(Vec::new());
    }
    let originals = read(quotes).await?;
    // Contact id 1 = DC_CONTACT_ID_SELF.
    let own = |id: u32| {
        originals
            .get(&id)
            .is_some_and(|message| json::u32_opt(message, "fromId") == Some(1))
    };
    Ok(messages
        .iter()
        .copied()
        .filter(|id| answered(id).is_some_and(own))
        .collect())
}

/// Unanswered core asks. See field.
#[derive(Clone, Default)]
enum Awaiting {
    /// Every question answered.
    #[default]
    Nothing,
    /// These chats asked about.
    Chats(HashSet<u32>),
    /// Whole list asked. One row re-read won't do: answer carrying rest may be dropped stale.
    Everything,
}

impl Awaiting {
    /// Owe both.
    fn merge(&mut self, other: Awaiting) {
        match other {
            Awaiting::Nothing => {}
            Awaiting::Everything => *self = Awaiting::Everything,
            Awaiting::Chats(chats) => {
                for chat_id in chats {
                    self.add(Refresh::One(chat_id));
                }
            }
        }
    }

    /// Add what refresh will ask for.
    fn add(&mut self, scope: Refresh) {
        match (&mut *self, scope) {
            (Awaiting::Everything, _) | (_, Refresh::All) => *self = Awaiting::Everything,
            // Only what listing turns up new.
            (_, Refresh::Order) => {}
            (Awaiting::Chats(chats), Refresh::One(chat_id)) => {
                chats.insert(chat_id);
            }
            (Awaiting::Nothing, Refresh::One(chat_id)) => {
                *self = Awaiting::Chats(HashSet::from([chat_id]));
            }
        }
    }
}

/// How much of list refresh re-reads.
#[derive(Clone, Copy)]
enum Refresh {
    /// Every visible row (unattributed change, `reload`).
    All,
    /// Order and unlisted chats; held rows still right.
    Order,
    /// This chat and unlisted chats.
    One(u32),
}

/// Move, insert, remove rows until model matches `target`.
///
/// Chat to top: one remove, one insert; other rows keep identity, view keeps place.
fn reconcile(rows: &mut ChatListModel, target: Vec<ChatListItem>) {
    // Ids kept in step: rebuild or `nth` makes no-op refresh quadratic.
    let mut current: Vec<u32> = rows.iter().map(|row| row.chat_id).collect();
    let keep: HashSet<u32> = target.iter().map(|row| row.chat_id).collect();

    // Gone chats dropped first: rest only moves.
    let mut index = 0;
    while let Some(id) = current.get(index) {
        if keep.contains(id) {
            index = index.saturating_add(1);
        } else {
            rows.remove(index);
            current.remove(index);
        }
    }

    for (index, wanted) in target.iter().enumerate() {
        // Before `index` right: scan tail.
        let found = current
            .iter()
            .skip(index)
            .position(|id| *id == wanted.chat_id)
            .map(|offset| index.saturating_add(offset));
        match found {
            Some(at) if at == index => {
                if rows[index] != *wanted {
                    rows.change_line(index, wanted.clone());
                }
            }
            Some(at) => {
                rows.remove(at);
                rows.insert(index, wanted.clone());
                let id = current.remove(at);
                current.insert(index, id);
            }
            None => {
                rows.insert(index, wanted.clone());
                current.insert(index, wanted.chat_id);
            }
        }
    }
}

/// `DC_GCL_ARCHIVED_ONLY`: archived only.
const ARCHIVED_ONLY: u32 = 0x01;

/// Listed chats, and which of them are archived.
struct Entries {
    /// Core display order; archived, if asked for, first.
    ids: Vec<u32>,
    archived: HashSet<u32>,
}

/// `DC_GCL_FOR_FORWARDING`: forwardable only.
const FOR_FORWARDING: u32 = 0x08;

async fn chat_entries(
    rpc: &RpcClient,
    account_id: u32,
    query: &str,
    archived: bool,
    for_forwarding: bool,
) -> Result<Entries, String> {
    if !archived {
        return Ok(Entries {
            ids: listed_entries(rpc, account_id, query, false, for_forwarding).await?,
            archived: HashSet::new(),
        });
    }
    let mut ids = listed_entries(rpc, account_id, query, true, for_forwarding).await?;
    let archived: HashSet<u32> = ids.iter().copied().collect();
    // Ordinary too, unsearched: arrivals there announce while archive shows. A chat moved
    // between calls is in both: once.
    let ordinary = listed_entries(rpc, account_id, "", false, for_forwarding).await?;
    ids.extend(ordinary.into_iter().filter(|id| !archived.contains(id)));
    Ok(Entries { ids, archived })
}

/// One side's chat ids, core display order.
async fn listed_entries(
    rpc: &RpcClient,
    account_id: u32,
    query: &str,
    archived: bool,
    for_forwarding: bool,
) -> Result<Vec<u32>, String> {
    // Core matches (loaded rows hold only on-screen chats). Spaces-only: core rejects, trim.
    let query = query.trim();
    let mut flags = 0;
    if for_forwarding {
        flags |= FOR_FORWARDING;
    }

    if archived && !query.is_empty() {
        // Two calls, no "archived matching": on pinned binary ARCHIVED_ONLY ignores query
        // ("Beta" returns "Alpha group"); plain query searches all. Intersection is wanted.
        let archived_only: Vec<u32> = rpc
            .call(
                "get_chatlist_entries",
                (
                    account_id,
                    Some(flags | ARCHIVED_ONLY),
                    Option::<String>::None,
                    Option::<u32>::None,
                ),
            )
            .await
            .map_err(|err| err.to_string())?;
        let matching: Vec<u32> = rpc
            .call(
                "get_chatlist_entries",
                (
                    account_id,
                    if flags == 0 { None } else { Some(flags) },
                    Some(query.to_string()),
                    Option::<u32>::None,
                ),
            )
            .await
            .map_err(|err| err.to_string())?;
        // Archived order: search mustn't reshuffle.
        let hits: HashSet<u32> = matching.into_iter().collect();
        return Ok(archived_only
            .into_iter()
            .filter(|chat_id| hits.contains(chat_id))
            .collect());
    }

    if archived {
        flags |= ARCHIVED_ONLY;
    }
    let flags = if flags == 0 { None } else { Some(flags) };
    let query = if query.is_empty() {
        None
    } else {
        Some(query.to_string())
    };
    rpc.call(
        "get_chatlist_entries",
        (account_id, flags, query, Option::<u32>::None),
    )
    .await
    .map_err(|err| err.to_string())
}

/// Leave if leavable, then delete. Not left, or not known: not deleted, or nobody could leave it
/// any more.
async fn leave_and_delete(rpc: &RpcClient, account_id: u32, chat_id: u32) -> Result<(), String> {
    let chat = (account_id, chat_id);
    // Asked now, not read off row: request may be accepted, group left since.
    let info: serde_json::Value = rpc
        .call("get_full_chat_by_id", chat)
        .await
        .map_err(|err| err.to_string())?;
    if is_leavable(&info) {
        rpc.call::<_, ()>("leave_group", chat)
            .await
            .map_err(|err| err.to_string())?;
    }
    rpc.call::<_, ()>("delete_chat", chat)
        .await
        .map_err(|err| err.to_string())
}

/// Chats the contact is in, in core's order.
async fn contact_entries(
    rpc: &RpcClient,
    account_id: u32,
    contact_id: u32,
) -> Result<Vec<u32>, String> {
    rpc.call(
        "get_chatlist_entries",
        (
            account_id,
            Option::<u32>::None,
            Option::<String>::None,
            Some(contact_id),
        ),
    )
    .await
    .map_err(|err| err.to_string())
}

/// Rows first load reads: over a phone screen.
const FIRST_SCREENFUL: usize = 20;

/// Rows for given chats, one call.
pub(crate) async fn chat_items(
    rpc: &RpcClient,
    account_id: u32,
    ids: &[u32],
) -> Result<HashMap<u32, ChatListItem>, String> {
    let items: HashMap<u32, serde_json::Value> = rpc
        .call("get_chatlist_items_by_entries", (account_id, ids))
        .await
        .map_err(|err| err.to_string())?;
    Ok(items
        .into_iter()
        .filter(|(_, item)| json::str_at(item, "kind") == "ChatListItem")
        .map(|(chat_id, item)| {
            (
                chat_id,
                ChatListItem {
                    chat_id,
                    name: json::text(&item, "name"),
                    preview: json::text(&item, "summaryText2"),
                    preview_sender: json::text(&item, "summaryText1"),
                    unread_count: json::u32_at(&item, "freshMessageCounter"),
                    // Core: ms here, s on message; UI one unit.
                    last_updated: json::i64_at(&item, "lastUpdated") / 1000,
                    summary_state: json::u32_at(&item, "summaryStatus"),
                    is_pinned: json::flag(&item, "isPinned"),
                    is_muted: json::flag(&item, "isMuted"),
                    is_group: is_group_info(&item),
                    is_contact_request: json::flag(&item, "isContactRequest"),
                    is_self_talk: json::flag(&item, "isSelfTalk"),
                    is_device_talk: json::flag(&item, "isDeviceTalk"),
                    is_channel: matches!(
                        json::str_at(&item, "chatType"),
                        "OutBroadcast" | "InBroadcast"
                    ),
                    is_member: json::flag(&item, "isSelfInGroup")
                        && !json::flag(&item, "isContactRequest")
                        && matches!(json::str_at(&item, "chatType"), "Group" | "InBroadcast"),
                    is_archived: json::flag(&item, "isArchived"),
                    color: json::text(&item, "color"),
                    avatar_path: json::text(&item, "avatarPath"),
                    voice_message_id: if json::str_at(&item, "lastMessageType") == "Voice" {
                        json::u32_at(&item, "lastMessageId")
                    } else {
                        0
                    },
                    quote_led_id: if json::str_at(&item, "lastMessageType") == "Text"
                        && json::str_at(&item, "summaryText2").starts_with('>')
                    {
                        json::u32_at(&item, "lastMessageId")
                    } else {
                        0
                    },
                    notice: QString::default(),
                },
            )
        })
        .collect())
}

/// Rows whose text opens with quote lines get [`ChatListItem::notice`]: core's preview is one
/// line, quote's end can't be told there (#496).
async fn with_notices(rpc: &RpcClient, account_id: u32, items: &mut HashMap<u32, ChatListItem>) {
    let ids: Vec<u32> = items
        .values()
        .map(|item| item.quote_led_id)
        .filter(|msg| *msg != 0)
        .collect();
    if ids.is_empty() {
        return;
    }
    // Not got: notification says core's preview, as before.
    let Ok(messages) = rpc
        .call::<_, HashMap<u32, serde_json::Value>>("get_messages", (account_id, &ids))
        .await
    else {
        return;
    };
    for item in items.values_mut() {
        if let Some(words) = messages
            .get(&item.quote_led_id)
            .and_then(|message| after_quote(json::str_at(message, "text")))
        {
            item.notice = words.into();
        }
    }
}

/// Core's preview length (`DC_DESIRED_TEXT_LEN`) before its `[...]`.
const NOTICE_CHARS: usize = 3800;
const ELLIPSIS: &str = "[...]";
/// Core keeps text whole up to its limit plus mark's length.
const WHOLE_CHARS: usize = NOTICE_CHARS + ELLIPSIS.len();

/// Words after `text`'s opening quote lines (`>` after any indent; blank lines between quoted
/// paragraphs too), one line cut as core's preview; `None` if no such lines or nothing after.
fn after_quote(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.trim_start().lines().collect();
    let is_quote = |line: &&str| line.trim_start().starts_with('>');
    let is_blank = |line: &&str| line.trim().is_empty();
    // Trimmed: first line not blank, so any run is led by quote.
    let start = lines
        .iter()
        .take_while(|line| is_quote(line) || is_blank(line))
        .count();
    if start == 0 {
        return None;
    }
    let rest = lines.get(start..).unwrap_or_default().join(" ");
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    // As core's summary: cut, then one line.
    let cut = if rest.chars().nth(WHOLE_CHARS).is_none() {
        rest.to_owned()
    } else {
        let end = rest
            .char_indices()
            .nth(NOTICE_CHARS)
            .map_or(rest.len(), |(at, _)| at);
        let head = rest.get(..end).unwrap_or(rest);
        let kept = head
            .rfind(' ')
            .and_then(|at| head.get(..=at))
            .unwrap_or(head);
        format!("{kept}{ELLIPSIS}")
    };
    Some(cut.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Core's mark on voice previews (`🎤 Voice message`); transcript follows it as text would.
const VOICE_MARK: &str = "🎤";

/// Voice rows with done transcript preview it in place of core's words.
async fn with_transcripts(
    previews: Option<&Previews>,
    account_id: u32,
    items: &mut HashMap<u32, ChatListItem>,
) {
    let Some(previews) = previews else { return };
    let voice: Vec<u32> = items
        .values()
        .map(|item| item.voice_message_id)
        .filter(|msg| *msg != 0)
        .collect();
    let texts = previews.texts(account_id, voice).await;
    for item in items.values_mut() {
        if let Some(text) = texts.get(&item.voice_message_id) {
            item.preview = voice_preview(text).into();
        }
    }
}

/// `🎤 text`, one line as core previews text (`real_server.rs`).
pub(crate) fn voice_preview(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{VOICE_MARK} {line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transcript_previews_on_one_line() {
        assert_eq!(voice_preview(" hello\n there\t "), "🎤 hello there");
        let long = "word ".repeat(400);
        assert_eq!(voice_preview(&long), format!("🎤 {}", long.trim_end()));
    }

    #[test]
    fn a_notice_skips_the_quote_lines_a_message_opens_with() {
        assert_eq!(
            after_quote("> ORIGINAL quoted text\n> second line\n\nACTUAL new\nreply").as_deref(),
            Some("ACTUAL new reply")
        );
        assert_eq!(after_quote(">tight\nreply").as_deref(), Some("reply"));
        // Quoted paragraphs, a bare `>`, CRLF, blank lines before: all quote.
        assert_eq!(
            after_quote("\n\n> a\r\n>\r\n\r\n> b\r\n\r\nreply\r\n").as_deref(),
            Some("reply")
        );
        // Quote further down is the reader's own business.
        assert_eq!(after_quote("reply\n> quoted"), None);
        assert_eq!(after_quote("> only a quote\n\n "), None);
        assert_eq!(after_quote(""), None);
        // Spaces before: core's preview trims them too; same on later quote lines.
        assert_eq!(after_quote("  > quote\nreply").as_deref(), Some("reply"));
        assert_eq!(
            after_quote("  > first\n  > second\n\nACTUAL").as_deref(),
            Some("ACTUAL")
        );
        assert_eq!(after_quote("> first\n  > second"), None);
        // Short words, then a link: whole, as core's preview.
        let intro = format!("See https://example.org/{}", "a".repeat(138));
        assert_eq!(after_quote(&format!("> q\n{intro}")), Some(intro));
        // Past core's limit: cut at word's end, as core.
        let long = after_quote(&format!("> q\n{}", "word word\n".repeat(400))).unwrap_or_default();
        assert_eq!(long, format!("{} [...]", vec!["word"; 760].join(" ")));
        // Exactly core's limit plus mark's length: whole; one more: cut.
        let whole = format!("{}word1", "word ".repeat(760));
        let indented = format!("> q\n  {whole}");
        assert_eq!(after_quote(&indented).as_deref(), Some(whole.as_str()));
        let over = format!("> q\n{}word12", "word ".repeat(760));
        assert_eq!(
            after_quote(&over),
            Some(format!("{} [...]", vec!["word"; 760].join(" ")))
        );
        // Blank lines, tabs, runs of spaces in reply: one line, as core's preview.
        assert_eq!(after_quote("> q\n\na\n\n\tb  c").as_deref(), Some("a b c"));
        // One word past the limit cut inside it.
        let link = format!("https://example.org/{}", "a".repeat(4000));
        let cut = after_quote(&format!("> q\n{link}")).unwrap_or_default();
        assert_eq!(
            cut,
            format!("{}{ELLIPSIS}", link.get(..NOTICE_CHARS).unwrap_or_default())
        );
    }

    #[test]
    fn mute_seconds_become_the_cores_tagged_duration() {
        assert_eq!(mute_duration(0), json!({"kind": "NotMuted"}));
        assert_eq!(mute_duration(-1), json!({"kind": "Forever"}));
        assert_eq!(mute_duration(i32::MIN), json!({"kind": "Forever"}));
        assert_eq!(mute_duration(1), json!({"kind": "Until", "duration": 1}));
        assert_eq!(
            mute_duration(604_800),
            json!({"kind": "Until", "duration": 604_800})
        );
    }
}
