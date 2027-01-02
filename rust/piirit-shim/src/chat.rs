//! One chat's messages, as a QML type.
//!
//! One per conversation page: no shared model. Batch load; events update rows in place.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use deltachat_jsonrpc::{log_line, RpcClient};
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use qmetaobject::*;
use tokio::sync::oneshot;

use crate::core::{closing, connection, OpenSend};
use crate::json;
use crate::models::{MessageListItem, MessageListModel};
use crate::unread::{self, Mark};
use crate::video::Prepared;
use crate::{calls, links, location, markdown, media, video, webxdc};

thread_local! {
    /// Models of open chats: refused text finds its chat opened again. Gone ones swept on add.
    static OPEN_CHATS: RefCell<Vec<QPointer<ChatMessages>>> = const { RefCell::new(Vec::new()) };
    /// Words core has not confirmed, by (account, chat): outlive page and core.
    static UNWRITTEN: RefCell<BTreeMap<(u32, u32), Unwritten>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// Draft on its way to core.
#[derive(Clone)]
struct Unwritten {
    text: String,
    /// All of the draft; else core's, not seen when these were written, goes after them.
    whole: bool,
    /// Write out, not answered.
    sending: bool,
}

fn unwritten(chat: (u32, u32)) -> Option<Unwritten> {
    UNWRITTEN.with(|kept| kept.borrow().get(&chat).cloned())
}

fn keep_unwritten(chat: (u32, u32), text: String, whole: bool) {
    let entry = Unwritten {
        text,
        whole,
        sending: false,
    };
    UNWRITTEN.with(|kept| kept.borrow_mut().insert(chat, entry));
}

/// Last draft call asked per (account, chat): its turn id, and what ends when it is answered.
type DraftTurns = BTreeMap<(u32, u32), (u64, oneshot::Receiver<()>)>;

static DRAFT_TURNS: Mutex<DraftTurns> = Mutex::new(BTreeMap::new());

/// One draft call's place in its chat's line. Core answers calls concurrently and each call is
/// its own task: page left writes, page reopened reads, read could win and find nothing.
/// Profile's name and bio line up as chat 0 (`profile.rs`).
pub(crate) struct DraftTurn {
    chat: (u32, u32),
    id: u64,
    before: Option<oneshot::Receiver<()>>,
    /// Dropped with turn: wakes the one after.
    _ended: oneshot::Sender<()>,
}

impl DraftTurn {
    /// Line up behind chat's last draft call. On Qt thread: asked order is line order.
    pub(crate) fn take(account_id: u32, chat_id: u32) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let chat = (account_id, chat_id);
        let (ended, end) = oneshot::channel();
        let before = DRAFT_TURNS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(chat, (id, end))
            .map(|(_, before)| before);
        Self {
            chat,
            id,
            before,
            _ended: ended,
        }
    }

    /// Until call before is answered (or given up).
    pub(crate) async fn reached(&mut self) {
        if let Some(before) = self.before.take() {
            before.await.ok();
        }
    }
}

impl Drop for DraftTurn {
    fn drop(&mut self) {
        let mut turns = DRAFT_TURNS.lock().unwrap_or_else(PoisonError::into_inner);
        if turns.get(&self.chat).is_some_and(|(id, _)| *id == self.id) {
            turns.remove(&self.chat);
        }
    }
}

/// `DC_STATE_IN_FRESH`, `DC_STATE_IN_NOTICED`: unread incoming.
const UNSEEN_STATES: [u32; 2] = [10, 13];

/// Messages per fetch.
///
/// Ids cheap, messages not: model holds a row per message once id list arrives, fills only
/// viewed ones. First message stays row 0: moving window would lose view's place
/// (Whisperfish, deltachat-android likewise).
const PAGE: usize = 50;

/// Messages a chat opens with: over a phone screen. Rest filled as view asks (`hydrate`),
/// while page slides in. Core builds messages one by one (50: ~140 ms on phone).
const OPENING: usize = 20;

/// Rows filled past view. Screen ~thirty one-line placeholders; less and fast scroll hits
/// blanks.
const MARGIN: usize = 40;

/// Max fetches in flight: fling outruns one round trip, and fetch for passed rows would
/// block rows ahead. Bounded: long flick asks only what it passes.
const IN_FLIGHT: usize = 4;

/// Message in id list: id and day.
///
/// Day with id, not message: unknown-day placeholder re-sectioned on fetch drew heading over
/// row beneath; waiting rows shared "1 January 1970". Core's day markers cost one flag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
    pub message_id: u32,
    pub day_number: i64,
}

/// Page a chat opens with: at `find`, or newest if not in chat (0 too).
pub(crate) fn opening_page(entries: &[Entry], find: u32) -> &[Entry] {
    let start = match entries.iter().position(|entry| entry.message_id == find) {
        // Half page above: not on top edge.
        Some(index) => index.saturating_sub(OPENING / 2),
        None => entries.len().saturating_sub(OPENING),
    };
    let end = start.saturating_add(OPENING).min(entries.len());
    entries.get(start..end).unwrap_or_default()
}

/// Message ids of entries, for `get_messages`.
pub(crate) fn ids_of(entries: &[Entry]) -> Vec<u32> {
    entries.iter().map(|entry| entry.message_id).collect()
}

/// One row per message; `items` filled where fetched.
fn rows_for(entries: &[Entry], items: Vec<MessageListItem>) -> Vec<MessageListItem> {
    let mut fetched: BTreeMap<u32, MessageListItem> = items
        .into_iter()
        .map(|item| (item.message_id, item))
        .collect();
    entries
        .iter()
        .map(|entry| {
            fetched
                .remove(&entry.message_id)
                .unwrap_or_else(|| placeholder(*entry))
        })
        .collect()
}

/// Messages of one chat.
///
/// ```qml
/// ChatMessages { id: messages; account_id: 1; chat_id: 7 }
/// SilicaListView { model: messages.rows }
/// ```
#[derive(QObject, Default)]
// Seven facts QML binds to, any mix legal: not one state enum.
#[allow(clippy::struct_excessive_bools)]
pub struct ChatMessages {
    base: qt_base_class!(trait QObject),

    /// Account of chat. Set reloads.
    pub account_id: qt_property!(u32; WRITE set_account_id NOTIFY chat_changed),
    /// Chat id. Set reloads.
    pub chat_id: qt_property!(u32; WRITE set_chat_id NOTIFY chat_changed),
    /// True once load finished, however. `count` can't tell empty from not-arrived ("no
    /// messages yet" flashed).
    pub loaded: qt_property!(bool; NOTIFY loaded_changed),
    /// Emitted on `loaded` change.
    pub loaded_changed: qt_signal!(),
    /// Emitted on chat change.
    pub chat_changed: qt_signal!(),

    /// Group, mailing list or broadcast: senders shown.
    pub is_group: qt_property!(bool; NOTIFY is_group_changed),
    /// Emitted once chat kind known.
    pub is_group_changed: qt_signal!(),
    /// Member count incl. reader, for header; 0 until known, and for 1:1.
    pub member_count: qt_property!(u32; NOTIFY member_count_changed),
    /// Emitted when member count read and changed.
    pub member_count_changed: qt_signal!(),
    /// Account can write (not if left group / unaccepted request). Gates edit offer, as
    /// reference client.
    pub can_send: qt_property!(bool; NOTIFY can_send_changed),
    /// Emitted once can-send known.
    pub can_send_changed: qt_signal!(),
    /// Core said chat takes no messages (left group, keyless, request, channel reader, device
    /// chat). False till asked and on failed ask: field doesn't blink on open or vanish on error.
    pub read_only: qt_property!(bool; NOTIFY can_send_changed),
    /// Call placeable: one other person, writable, not "Saved messages" (reference
    /// clients' rule; core refuses elsewhere).
    pub can_call: qt_property!(bool; NOTIFY can_call_changed),
    /// Emitted once call-ability known.
    pub can_call_changed: qt_signal!(),
    /// Unaccepted contact request (someone new wrote, or added reader to a group). Page shows
    /// accept and block (group: delete) in field's place, as reference clients.
    pub is_contact_request: qt_property!(bool; NOTIFY is_contact_request_changed),
    /// Emitted once request-ness known, and when accepted (here or other device).
    pub is_contact_request_changed: qt_signal!(),
    /// Channel joined (core's `InBroadcast`): owner posts, reader only reads. Page offers no
    /// field, as reference clients.
    pub is_channel_reader: qt_property!(bool; NOTIFY is_channel_reader_changed),
    /// Emitted once channel-ness known.
    pub is_channel_reader_changed: qt_signal!(),
    /// Channel, own or joined (core's `OutBroadcast`, `InBroadcast`): core takes five
    /// reactions there, list offers only those.
    pub is_channel: qt_property!(bool; NOTIFY is_channel_changed),
    /// Emitted once channel-ness known.
    pub is_channel_changed: qt_signal!(),
    /// Saved Messages: nothing saved from here; copies lead back to originals.
    pub is_self_talk: qt_property!(bool; NOTIFY is_self_talk_changed),
    /// Emitted on `is_self_talk` change.
    pub is_self_talk_changed: qt_signal!(),
    /// Accept request: core makes it ordinary chat; shape re-read (field comes back).
    pub accept_chat: qt_method!(fn(&mut self)),
    /// Block request's sender: core hides chat, contact goes on block list. Answers `closed`.
    pub block_chat: qt_method!(fn(&mut self)),
    /// Delete chat on this device (group request turned down). Answers `closed`.
    pub delete_chat: qt_method!(fn(&mut self)),
    /// Chat blocked or deleted: nothing left to show, page leaves.
    pub closed: qt_signal!(),
    /// Chat name as core shows; empty until read. Re-read on events (renames elsewhere).
    pub chat_name: qt_property!(QString; NOTIFY chat_name_changed),
    /// Emitted when `chat_name` re-read and changed.
    pub chat_name_changed: qt_signal!(),

    /// Rows, for a `SilicaListView` `model`.
    pub rows: qt_property!(RefCell<MessageListModel>; CONST),

    /// Row count: `QAbstractListModel` has no QML `count`.
    pub count: qt_property!(u32; READ count NOTIFY rows_changed),
    /// Emitted on any `rows` change.
    pub rows_changed: qt_signal!(),

    /// Load or send failure; core's message.
    pub error: qt_signal!(message: QString),

    /// Reload chat. Called on chat change.
    pub reload: qt_method!(fn(&mut self)),

    /// Fill rows `first..last` plus margin as view scrolls; only message fetch after open.
    pub hydrate: qt_method!(fn(&mut self, first: i32, last: i32)),
    /// Rows filling; quiet indicator.
    pub hydrating: qt_property!(bool; NOTIFY hydrating_changed),
    /// Emitted on `hydrating` change.
    pub hydrating_changed: qt_signal!(),

    /// Scroll target for `message_id`.
    pub reveal: qt_method!(fn(&mut self, message_id: u32)),
    /// `message_id` at `row`, or -1 if not in this chat.
    pub revealed: qt_signal!(message_id: u32, row: i32),
    /// Go to quoted message: here (`revealed`), its own chat (`quote_elsewhere`), else
    /// `quote_missing`.
    pub show_quoted: qt_method!(fn(&mut self, message_id: u32)),
    /// Quoted message in another chat (private reply to group message): open there.
    pub quote_elsewhere: qt_signal!(chat_id: u32, message_id: u32, chat_name: QString),
    /// Quoted message gone: deleted, or never on this device.
    pub quote_missing: qt_signal!(),

    /// Unsent text, kept by core: survives app close, in chat list summary.
    pub draft: qt_property!(QString; NOTIFY draft_changed),
    /// Emitted on draft load or write.
    pub draft_changed: qt_signal!(),
    /// Core said what chat's draft is, or can't: page has it by `draft_more`, none if empty.
    pub draft_read: qt_signal!(),
    /// Set draft; empty clears.
    pub save_draft: qt_method!(fn(&mut self, text: QString)),

    /// Feed `core_event`. Other accounts' and chats' events ignored.
    pub handle_event:
        qt_method!(fn(&mut self, context_id: u32, kind: QString, payload_json: QString)),

    /// Reader up in history: only visible messages marked read; arrivals below stay unread
    /// (badge too). Default false; set after chat id.
    pub reading_history: qt_property!(bool; WRITE set_reading_history NOTIFY reading_history_changed),
    /// Emitted on `reading_history` change.
    pub reading_history_changed: qt_signal!(),

    /// Message next send replies to; 0 = none. Send clears.
    pub quoted_message_id: qt_property!(u32; NOTIFY quote_changed),
    /// Emitted on `quoted_message_id` change.
    pub quote_changed: qt_signal!(),

    /// Strip tracking params from sent links. Set by page; see `links.rs`.
    pub clean_links: qt_property!(bool; NOTIFY clean_links_changed),
    /// Emitted on `clean_links` change.
    pub clean_links_changed: qt_signal!(),

    /// File on attachment bar; empty if none. Here so core says if it exceeds what some relays
    /// take.
    pub pending_file: qt_property!(QString; WRITE set_pending_file NOTIFY pending_file_changed),
    /// Emitted on `pending_file` change.
    pub pending_file_changed: qt_signal!(),
    /// `pending_file` send size, bytes; 0 if none. Shrinking video: output size (`video.rs`);
    /// else phone size. f64: QML has no 64-bit int.
    pub attachment_bytes: qt_property!(f64; NOTIFY attachment_large_changed),
    /// Phone size of `pending_file` if sent shrunk, else 0: bar shows saving. f64.
    pub original_bytes: qt_property!(f64; NOTIFY attachment_large_changed),
    /// Core's recommended max attachment, bytes; 0 until known. Not relay's real limit
    /// (`media.rs`). f64.
    pub attachment_limit: qt_property!(f64; NOTIFY attachment_limit_changed),
    /// Emitted when limit read.
    pub attachment_limit_changed: qt_signal!(),
    /// `pending_file` over limit: page warns, still sends. False while limit unknown, and for
    /// pictures (core recodes).
    pub attachment_large: qt_property!(bool; NOTIFY attachment_large_changed),
    /// Emitted on any attachment size or limit change.
    pub attachment_large_changed: qt_signal!(),

    /// Outgoing media quality, core's `media_quality`: 0 balanced, 1 worse. Video shrink target
    /// (`video.rs`); core's for pictures.
    pub media_quality: qt_property!(u32; WRITE set_media_quality NOTIFY media_quality_changed),
    /// Emitted on `media_quality` change.
    pub media_quality_changed: qt_signal!(),
    /// Bar video being shrunk. Nothing sent until done and reader sends; caption writable
    /// meanwhile.
    pub preparing: qt_property!(bool; NOTIFY preparing_changed),
    /// Progress of `preparing`, 0 to 1.
    pub preparing_progress: qt_property!(f64; NOTIFY preparing_changed),
    /// Emitted on `preparing` or progress change.
    pub preparing_changed: qt_signal!(),
    /// Stop shrinking video. Nothing sent; file stays on bar.
    pub cancel_preparing: qt_method!(fn(&mut self)),

    /// Fetch rest of header-only message. Core announces result as message change.
    pub download_full: qt_method!(fn(&mut self, message_id: u32)),

    /// Send plain-text message.
    pub send: qt_method!(fn(&mut self, text: QString)),
    /// Send message with one file (core's shape); `text` may be empty. Core types it from file,
    /// copies into blob dir: picked file may go after.
    pub send_file: qt_method!(fn(&mut self, text: QString, file_path: QString)),
    /// Send recording as `Voice` type; typed by file it would be music.
    pub send_voice: qt_method!(fn(&mut self, file_path: QString)),
    /// Send picture as `Sticker` type, with reply; typed by file it would be a recoded `Image`.
    pub send_sticker: qt_method!(fn(&mut self, file_path: QString)),
    /// Send one point, degrees: message carrying it, link to it as text (any client shows that).
    pub send_location: qt_method!(fn(&mut self, latitude: f64, longitude: f64)),
    /// Reader's location goes to chat live for `seconds`; 0 stops. Phone's position fed by
    /// `LiveLocation`.
    pub share_location: qt_method!(fn(&mut self, seconds: u32)),
    /// Chat gets reader's location live now.
    pub sharing_location: qt_property!(bool; NOTIFY sharing_location_changed),
    /// Emitted on `sharing_location` or `sharing_until` change.
    pub sharing_location_changed: qt_signal!(),
    /// Live sharing ends then, Unix seconds; 0 unknown (started before Piirit kept it).
    pub sharing_until: qt_property!(u64; NOTIFY sharing_location_changed),
    /// Mark loaded unread messages read. Called at newest message.
    pub mark_seen_all: qt_method!(fn(&mut self)),

    /// Row of `message_id`, or -1 if not loaded. Search opens at match, not newest.
    pub row_of: qt_method!(fn(&self, message_id: u32) -> i32),
    /// Delete here and on mail server, where this client keeps it.
    pub delete_message: qt_method!(fn(&mut self, message_id: u32)),
    /// Delete for everyone (`delete_messages_for_all`). Core takes own encrypted ones only (menu
    /// checks `is_outgoing`, `can_send`); refusal on `error`.
    pub delete_message_for_all: qt_method!(fn(&mut self, message_id: u32)),
    /// Retry failed message.
    pub resend_message: qt_method!(fn(&mut self, message_id: u32)),
    /// Replace own message text everywhere (`send_edit_request`). Answers `edited` or `error`.
    pub edit_message: qt_method!(fn(&mut self, message_id: u32, text: QString)),
    /// Edit reached core; row shows new text.
    pub edited: qt_signal!(message_id: u32),
    /// Text core refused, sent from this chat's page before it was left and opened again: goes
    /// before what is there.
    pub given_back: qt_signal!(text: QString),
    /// Chat's draft, or part of it page has not got: goes after what is typed meanwhile.
    pub draft_more: qt_signal!(text: QString),
    /// Copy message into another chat; QML calls this.
    pub forward_to: qt_method!(fn(&mut self, message_id: u32, chat_id: u32)),
    /// Pin or unpin for everyone in chat. Refusal: `error`.
    pub pin_message: qt_method!(fn(&mut self, message_id: u32, pinned: bool)),
    /// Copy message into Saved Messages (`save_msgs`); row then carries `saved_message_id`.
    pub save_message: qt_method!(fn(&mut self, message_id: u32)),
    /// Delete row's copy in Saved Messages; core has no other unsave.
    pub unsave_message: qt_method!(fn(&mut self, message_id: u32)),
    /// Toggle `emoji` as own reaction; one per person, other emoji replaces.
    pub react: qt_method!(fn(&mut self, message_id: u32, emoji: QString)),
    /// Send request until core answers. Compose clears on answer (failed send keeps input), so
    /// content stays for seconds (large video copy): guards double send.
    pub sending: qt_property!(bool; NOTIFY sending_changed),
    /// Emitted on `sending` change.
    pub sending_changed: qt_signal!(),
    /// Message "new messages" line sits above; 0 if none. Read once per chat: visible rows are
    /// marked read just after open, so a live line would vanish unseen.
    pub unread_from: qt_property!(u32; NOTIFY unread_from_changed),
    /// Emitted when line moves (chat opened).
    pub unread_from_changed: qt_signal!(),

    /// Oldest message that landed above ones already read and has not been on screen since; 0
    /// none. Its receipt waits for that.
    pub late_from: qt_property!(u32; NOTIFY late_from_changed),
    /// `late_from` moved.
    pub late_from_changed: qt_signal!(),

    /// Page and app in front, wherever in the chat reader is (`reading_history`: not at its end).
    pub in_front: qt_property!(bool; WRITE set_in_front NOTIFY in_front_changed),
    /// Emitted on `in_front` change.
    pub in_front_changed: qt_signal!(),

    /// Own message reached core and is in `rows`.
    pub sent: qt_signal!(message_id: u32),
    /// Others' messages just added. Row count can't tell: moves on deletes, still when removal
    /// and arrival share a reload.
    pub arrived: qt_signal!(count: u32),

    /// Chat `unread_from` read for. Same-chat reload (core up, overflow, reorder) keeps line:
    /// re-ask says nothing unread.
    unread_marked_chat: u32,
    /// Every message `late_from` stands for.
    late: HashSet<u32>,
    /// More unread on opening than it fills: first marking can't wait for `late`, unfilled ones
    /// would stay on badge.
    unread_beyond_view: bool,
    /// Rows on screen, as view last said.
    on_screen: Option<(i32, i32)>,

    /// Bar video shrunk if worth it; restarted on limit or quality change.
    recode: Option<Recode>,
    /// Numbers each `Recode`: stale finished work told apart.
    next_recode: u64,
    /// Shrunk video core is copying to blob dir: kept even if bar moves on.
    in_flight: Option<String>,

    /// Account `attachment_limit` read for; 0 none. Per profile in core: asked once each.
    limit_account: u32,

    /// Rows asked, not yet answered; next ask skips them.
    pending: HashSet<u32>,
    /// Fetches in flight; `hydrating` if any.
    fetches: usize,
    /// Reload counter: fill in flight during reload lands nowhere.
    generation: u64,

    /// Id-list read in flight; one at a time: each reads whole chat, and bursts (night
    /// catch-up, busy group) started one per message, each diffed on Qt thread.
    syncing: bool,
    /// Page answers signals no more: being destroyed. Known by refused text it did not save.
    page_gone: bool,
    /// Core's draft not read: core away, or read failed. Read on reload, before a write.
    draft_unread: bool,
    /// Read out, not answered.
    draft_reading: bool,
    /// Change during read: one more read follows.
    sync_again: bool,
    /// Messages re-read one at a time, each once (as `syncing`).
    refreshing: HashSet<u32>,
    /// See [`Self::refreshing`].
    refresh_again: HashSet<u32>,
    /// Contacts' names as last heard: tells a rename from core's other words on a contact.
    contact_names: HashMap<u32, QString>,
}

impl ChatMessages {
    /// Row count.
    pub fn count(&self) -> u32 {
        u32::try_from(self.rows.borrow().iter().count()).unwrap_or(u32::MAX)
    }

    /// Set account; reload if changed.
    pub fn set_account_id(&mut self, account_id: u32) {
        if self.account_id != account_id {
            self.account_id = account_id;
            self.loaded = false;
            self.clear_unread_mark();
            self.loaded_changed();
            self.chat_changed();
            self.reload();
        }
    }

    /// Forget last chat's unread run start.
    fn clear_unread_mark(&mut self) {
        self.unread_marked_chat = 0;
        if self.unread_from != 0 {
            self.unread_from = 0;
            self.unread_from_changed();
        }
        self.on_screen = None;
        self.unread_beyond_view = false;
        self.late.clear();
        self.place_late();
    }

    /// Page or app came to front, or went.
    pub fn set_in_front(&mut self, in_front: bool) {
        if self.in_front != in_front {
            self.in_front = in_front;
            self.in_front_changed();
            self.see_late();
        }
    }

    /// Say where `late` starts now.
    fn place_late(&mut self) {
        let from = if self.late.is_empty() {
            0
        } else {
            let rows = self.rows.borrow();
            let oldest = rows.iter().find(|row| self.late.contains(&row.message_id));
            oldest.map_or(0, |row| row.message_id)
        };
        if self.late_from != from {
            self.late_from = from;
            self.late_from_changed();
        }
    }

    /// Late messages on screen have been seen: no longer late, receipt goes.
    fn see_late(&mut self) {
        // Badge had stayed for them.
        if self.last_late_seen() && !self.reading_history {
            self.mark_chat_seen();
        }
    }

    /// Late rows on screen are seen. True: that was the last of them.
    fn last_late_seen(&mut self) -> bool {
        if self.late.is_empty() || !self.in_front {
            return false;
        }
        let Some((first, last)) = self.on_screen else {
            return false;
        };
        let first = usize::try_from(first).unwrap_or(0);
        let last = usize::try_from(last).unwrap_or(0);
        let seen: Vec<MessageListItem> = self
            .rows
            .borrow()
            .iter()
            .take(last.saturating_add(1))
            .skip(first)
            .filter(|row| row.loaded && self.late.contains(&row.message_id))
            .cloned()
            .collect();
        if seen.is_empty() {
            return false;
        }
        for row in &seen {
            self.late.remove(&row.message_id);
        }
        self.mark_items_seen(&seen);
        self.place_late();
        self.late.is_empty()
    }

    /// Arrivals above the screen, with rows from before below them, own ones too, are late; without
    /// a line yet, it goes above them. How many.
    fn note_late(&mut self, landed: &[MessageListItem]) -> usize {
        let Some(top) = self
            .on_screen
            .and_then(|(first, _)| usize::try_from(first).ok())
        else {
            return 0;
        };
        let new: HashSet<u32> = landed.iter().map(|row| row.message_id).collect();
        let late: Vec<u32> = {
            let rows = self.rows.borrow();
            let here = |row: &MessageListItem| !new.contains(&row.message_id);
            let Some((last, _)) = rows.iter().enumerate().filter(|(_, row)| here(row)).last()
            else {
                return 0;
            };
            // `top` counts rows from before these came.
            let mut above: usize = 0;
            rows.iter()
                .take(last)
                .take_while(|row| {
                    above = above.saturating_add(usize::from(here(row)));
                    above <= top
                })
                .filter(|row| !here(row) && is_unseen(row) && !row.is_info)
                .map(|row| row.message_id)
                .collect()
        };
        let Some(oldest) = late.first() else {
            return 0;
        };
        if self.unread_from == 0 {
            self.unread_from = *oldest;
            self.unread_from_changed();
        }
        self.late.extend(&late);
        self.place_late();
        late.len()
    }

    /// Ask core where reader left off, once per chat (`unread_marked_chat`), once rows are here.
    /// Nothing is marked read before answer: that is state on arrival.
    fn load_unread_mark(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 || self.unread_marked_chat == chat_id {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |mark: Mark| {
            let Some(this) = ptr.as_pinned() else { return };
            // Reader may have left: answer not this chat's.
            if this.borrow().chat_id != chat_id {
                return;
            }
            let changed = {
                let mut this_mut = this.borrow_mut();
                this_mut.unread_marked_chat = chat_id;
                let changed = this_mut.unread_from != mark.first;
                this_mut.unread_from = mark.first;
                this_mut.late.extend(&mark.late);
                this_mut.unread_beyond_view = mark.others > MARGIN;
                this_mut.place_late();
                changed
            };
            if changed {
                this.borrow().unread_from_changed();
            }
            // Asked now: reader may scroll away, or app go behind.
            let looking = !this.borrow().reading_history;
            if looking {
                this.borrow_mut().mark_chat_seen();
            }
        });

        let newest: Vec<(u32, Option<unread::Kind>)> = {
            let rows = self.rows.borrow();
            let above = rows.iter().count().saturating_sub(unread::REACH);
            let mut newest: Vec<_> = rows
                .iter()
                .skip(above)
                .map(|row| (row.message_id, row.loaded.then(|| unread::Kind::of(row))))
                .collect();
            newest.reverse();
            newest
        };
        runtime.spawn(async move {
            done(unread::mark(&rpc, account_id, chat_id, newest).await);
        });
    }

    /// Take file on attachment bar; say if relay takes it.
    pub fn set_pending_file(&mut self, file_path: QString) {
        if self.pending_file == file_path {
            return;
        }
        self.pending_file = file_path;
        self.pending_file_changed();
        self.weigh_pending_file();
    }

    /// Take outgoing media quality; replan bar file.
    pub fn set_media_quality(&mut self, quality: u32) {
        if self.media_quality == quality {
            return;
        }
        self.media_quality = quality;
        self.media_quality_changed();
        self.weigh_pending_file();
    }

    /// Bar path as core opens it (picker gives URL).
    fn pending_path(&self) -> String {
        local_path(&self.pending_file.to_string())
    }

    /// Plan bar file vs limit; shrink if worth it; say weight.
    fn weigh_pending_file(&mut self) {
        let path = self.pending_path();
        let limit = self.recommended_limit();
        let plan = video::plan(&path, self.media_quality, limit);
        // Same file and plan: keep. As-is file (stopped, unshrinkable) stays.
        let same = match (&self.recode, &plan) {
            (Some(recode), _) if recode.source == path && recode.as_is => true,
            (Some(recode), Some(target)) => recode.source == path && recode.target == *target,
            _ => false,
        };
        if !same {
            self.drop_recode();
            if let Some(target) = plan {
                self.start_recode(path, target);
            }
        }
        self.weigh();
    }

    /// Bar file's send weight; large if past limit. Shrinking video: planned, then output size.
    /// Else (incl. unshrinkable): phone size.
    fn weigh(&mut self) {
        let path = self.pending_path();
        let limit = self.recommended_limit();
        let smaller = self.recode.as_ref().and_then(|recode| {
            if recode.as_is {
                None
            } else if let Some(made) = &recode.made {
                Some(media::file_bytes(made))
            } else {
                Some(recode.target.predicted_bytes())
            }
        });
        let (bytes, large, original) = match smaller {
            Some(bytes) => (bytes, limit > 0 && bytes > limit, media::file_bytes(&path)),
            None => (
                media::file_bytes(&path),
                media::exceeds_limit(&path, limit),
                0,
            ),
        };
        // Exact to 2^53 bytes: no phone holds more.
        #[allow(clippy::cast_precision_loss)]
        let (bytes, original) = (bytes as f64, original as f64);
        #[allow(clippy::float_cmp)]
        let changed = self.attachment_large != large
            || self.attachment_bytes != bytes
            || self.original_bytes != original;
        if changed {
            self.attachment_large = large;
            self.attachment_bytes = bytes;
            self.original_bytes = original;
            self.attachment_large_changed();
        }
    }

    /// Shrink `source` to `target` on own thread.
    fn start_recode(&mut self, source: String, target: piirit_video::Target) {
        self.next_recode = self.next_recode.wrapping_add(1);
        let id = self.next_recode;
        let cancel = Arc::new(AtomicBool::new(false));
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let progress = queued_callback(move |fraction: f64| {
            let Some(this) = ptr.as_pinned() else { return };
            let current = this
                .borrow()
                .recode
                .as_ref()
                .is_some_and(|recode| recode.id == id && recode.made.is_none());
            if current {
                this.borrow_mut().preparing_progress = fraction;
                this.borrow().preparing_changed();
            }
        });
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |prepared: Prepared| {
            let Some(this) = ptr.as_pinned() else {
                // Conversation went meanwhile.
                if let Prepared::Made(made) = prepared {
                    video::discard(&made);
                }
                return;
            };
            this.borrow_mut().recoded(id, prepared);
        });
        let started = video::start(source.clone(), target, Arc::clone(&cancel), progress, done);
        let as_is = match started {
            Ok(()) => false,
            Err(err) => {
                log_line!("piirit: sending the video as it is: {err}");
                true
            }
        };
        self.recode = Some(Recode {
            id,
            source,
            target,
            cancel,
            made: None,
            as_is,
        });
        if !as_is {
            self.set_preparing(true);
        }
    }

    /// Shrink done or not: hold result for reader to send.
    fn recoded(&mut self, id: u64, prepared: Prepared) {
        let Some(recode) = self.recode.as_mut().filter(|recode| recode.id == id) else {
            // Moved on or plan changed meanwhile.
            if let Prepared::Made(made) = prepared {
                video::discard(&made);
            }
            return;
        };
        match prepared {
            // x264 may not beat input (short, mostly still): send original.
            Prepared::Made(made)
                if media::file_bytes(&made) >= media::file_bytes(&recode.source) =>
            {
                log_line!("piirit: sending the video as it is: it came out no smaller");
                video::discard(&made);
                recode.as_is = true;
            }
            Prepared::Made(made) => recode.made = Some(made),
            // Courtesy to relay: unreadable video goes as is.
            Prepared::Failed(reason) => {
                log_line!("piirit: sending the video as it is: {reason}");
                recode.as_is = true;
            }
            // Reader stopped it: file kept as is; see `cancel_preparing`.
            Prepared::Cancelled => {}
        }
        self.set_preparing(false);
        self.weigh();
    }

    /// Stop shrinking bar's video; drop output unless core is copying it.
    fn drop_recode(&mut self) {
        if let Some(recode) = self.recode.take() {
            recode.cancel.store(true, Ordering::Relaxed);
            if let Some(made) = recode.made {
                if self.in_flight.as_deref() != Some(made.as_str()) {
                    video::discard(&made);
                }
            }
        }
        self.set_preparing(false);
    }

    /// Set preparing flag from start.
    fn set_preparing(&mut self, preparing: bool) {
        #[allow(clippy::float_cmp)]
        if self.preparing != preparing || self.preparing_progress != 0.0 {
            self.preparing = preparing;
            self.preparing_progress = 0.0;
            self.preparing_changed();
        }
    }

    /// Core's recommended limit, bytes; 0 until known.
    fn recommended_limit(&self) -> u64 {
        // Exact to 2^53 bytes: no relay takes more.
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        {
            self.attachment_limit.max(0.0) as u64
        }
    }

    /// Ask core recommended max attachment, once per profile (`limit_account`).
    fn load_attachment_limit(&mut self) {
        let account_id = self.account_id;
        if account_id == 0 || self.limit_account == account_id {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |limit: u64| {
            let Some(this) = ptr.as_pinned() else { return };
            // Reader may have moved profile: answer not this one's.
            if this.borrow().account_id != account_id {
                return;
            }
            {
                let mut this_mut = this.borrow_mut();
                this_mut.limit_account = account_id;
                // Exact to 2^53 bytes: no relay takes more.
                #[allow(clippy::cast_precision_loss)]
                {
                    this_mut.attachment_limit = limit as f64;
                }
            }
            this.borrow().attachment_limit_changed();
            this.borrow_mut().weigh_pending_file();
        });

        runtime.spawn(async move {
            done(media::attachment_limit(&rpc, account_id).await);
        });
    }

    /// Set chat; reload if changed.
    pub fn set_chat_id(&mut self, chat_id: u32) {
        if self.chat_id != chat_id {
            self.chat_id = chat_id;
            OPEN_CHATS.with(|open| {
                let mut open = open.borrow_mut();
                open.retain(|chat| chat.as_pinned().is_some());
                open.push(QPointer::from(&*self));
            });
            self.loaded = false;
            // Old chat's draft is not this one's.
            self.draft = QString::default();
            self.clear_unread_mark();
            self.loaded_changed();
            self.draft_changed();
            self.chat_changed();
            self.reload();
            self.load_draft();
        }
    }

    /// Read draft: own call, so unsent words don't wait on slow page fetch.
    fn load_draft(&mut self) {
        let chat = (self.account_id, self.chat_id);
        if chat.0 == 0 || chat.1 == 0 || self.draft_reading {
            return;
        }
        let kept = unwritten(chat);
        let whole = kept.as_ref().is_some_and(|kept| kept.whole);
        let connection = if whole { None } else { connection() };
        let Some((rpc, runtime)) = connection else {
            self.draft_unread = !whole;
            self.show_draft(kept.map(|kept| kept.text).unwrap_or_default());
            self.draft_read();
            return;
        };
        self.draft_reading = true;
        // Words another page left: shown now, else next save drops them.
        if let Some(kept) = kept.filter(|kept| !kept.sending) {
            self.show_draft(kept.text);
        }

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |text: Option<String>| {
            if let Some(this) = ptr.as_pinned() {
                this.borrow_mut().draft_answered(text);
                if this.borrow().draft_unread {
                    return;
                }
            }
            // Page gone before it took them.
            if unwritten(chat).is_some_and(|kept| !kept.whole && !kept.sending) {
                write_draft(chat, |_| ());
            }
        });

        let mut turn = DraftTurn::take(chat.0, chat.1);
        runtime.spawn(async move {
            turn.reached().await;
            // Null or a message object. Pinned: deltachat-jsonrpc/tests/real_server.rs.
            let draft: Result<serde_json::Value, _> = rpc.call("get_draft", chat).await;
            done(
                draft
                    .ok()
                    .map(|draft| json::str_at(&draft, "text").to_owned()),
            );
        });
    }

    /// Page saved words of its own meanwhile: keep those.
    fn show_draft(&mut self, text: String) {
        if self.draft.to_string().is_empty() && !text.is_empty() {
            self.draft = QString::from(text.clone());
            self.draft_changed();
            self.draft_more(text.into());
        }
    }

    /// Core's draft, `None` if it could not say. Words kept meanwhile go before it.
    fn draft_answered(&mut self, text: Option<String>) {
        self.draft_reading = false;
        self.draft_unread = text.is_none();
        let kept = unwritten((self.account_id, self.chat_id));
        match (kept, text) {
            (Some(kept), Some(text)) if !kept.whole => {
                let all = before(&kept.text, &text);
                match all.strip_prefix(&self.draft.to_string()) {
                    Some("") => self.store_draft(all),
                    // Page puts them after what it shows, and saves.
                    Some(rest) => self.draft_more(rest.trim_start_matches('\n').into()),
                    None => {}
                }
            }
            (Some(kept), _) => self.show_draft(kept.text),
            (None, text) => self.show_draft(text.unwrap_or_default()),
        }
        self.draft_read();
    }

    /// Set draft; empty clears.
    pub fn save_draft(&mut self, text: QString) {
        self.page_gone = false;
        let chat = (self.account_id, self.chat_id);
        if chat.0 == 0 || chat.1 == 0 {
            return;
        }
        let text = text.to_string();
        let refused = unwritten(chat).is_some_and(|kept| kept.text == text && !kept.sending);
        if self.draft.to_string() == text && !refused {
            return;
        }
        self.draft = QString::from(text.clone());
        self.draft_changed();

        if self.draft_unread || self.draft_reading {
            // Core's own may hold words page does not show: read first.
            if text.is_empty() {
                UNWRITTEN.with(|kept| kept.borrow_mut().remove(&chat));
            } else {
                keep_unwritten(chat, text, false);
            }
            if connection().is_some() {
                self.load_draft();
            }
            return;
        }
        self.store_draft(text);
    }

    fn store_draft(&mut self, text: String) {
        let chat = (self.account_id, self.chat_id);
        keep_unwritten(chat, text, true);
        let ptr: QPointer<Self> = QPointer::from(&*self);
        write_draft(chat, move |message| {
            if let Some(this) = ptr.as_pinned() {
                this.borrow().error(message.into());
            }
        });
    }

    /// Reload whole chat.
    pub fn reload(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 {
            return;
        }
        if self.draft_unread {
            self.load_draft();
        }
        // In-flight fills: generation drops replies; view asks again.
        self.generation = self.generation.wrapping_add(1);
        self.pending.clear();
        self.fetches = 0;
        self.set_hydrating(false);
        // Sync in flight: generation drops its read; re-read lands by id. Neither blocks next
        // event's, so one never answering (runtime gone) holds nothing.
        self.syncing = false;
        self.sync_again = false;
        self.refreshing.clear();
        self.refresh_again.clear();
        self.contact_names.clear();
        // Name: own small fetch (prefetch lacks it; page shows list's).
        self.refresh_name();
        // Limit asked before file picked.
        self.load_attachment_limit();
        self.refresh_sharing();
        // Prefetched by opener: no round trip; transition starts with rows.
        if let Some((shape, entries, items)) = crate::prefetch::take(account_id, chat_id) {
            self.take_shape(shape);
            self.rows.borrow_mut().reset_data(rows_for(&entries, items));
            self.loaded = true;
            self.loaded_changed();
            self.rows_changed();
            self.opened();
            return;
        }

        let Some((rpc, runtime)) = connection() else {
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(
            move |result: Result<(ChatShape, Vec<Entry>, Vec<MessageListItem>), String>| {
                let Some(this) = ptr.as_pinned() else { return };
                match result {
                    Ok((shape, entries, items)) => {
                        {
                            let mut this_mut = this.borrow_mut();
                            this_mut.take_shape(shape);
                            this_mut
                                .rows
                                .borrow_mut()
                                .reset_data(rows_for(&entries, items));
                            this_mut.loaded = true;
                        }
                        this.borrow().loaded_changed();
                        this.borrow().rows_changed();
                        this.borrow_mut().opened();
                    }
                    Err(err) => {
                        // Left false, view stays empty forever.
                        this.borrow_mut().loaded = true;
                        this.borrow().loaded_changed();
                        this.borrow().error(err.into());
                    }
                }
            },
        );

        runtime.spawn(async move {
            // Callback marks read: visible rows known only once landed.
            done(open_chat(&rpc, account_id, chat_id, 0).await);
        });
    }

    /// Rows are here: find where reader left off, then mark read.
    fn opened(&mut self) {
        self.place_late();
        self.load_unread_mark();
        if !self.reading_history {
            self.mark_chat_seen();
        }
    }

    /// Take in chat kind; each fact announced alone (own binding), only when changed: shape is
    /// reread on every `ChatModified`.
    fn take_shape(&mut self, shape: ChatShape) {
        let read_only = shape.known && !shape.can_send;
        let send_changed = self.can_send != shape.can_send || self.read_only != read_only;
        let changed = [
            self.is_group != shape.is_group,
            send_changed,
            self.can_call != shape.can_call,
            self.member_count != shape.member_count,
            self.is_contact_request != shape.is_contact_request,
            self.is_channel_reader != shape.is_channel_reader,
            self.is_channel != shape.is_channel,
            self.is_self_talk != shape.is_self_talk,
        ];
        self.is_group = shape.is_group;
        self.can_send = shape.can_send;
        self.read_only = read_only;
        self.can_call = shape.can_call;
        self.member_count = shape.member_count;
        self.is_contact_request = shape.is_contact_request;
        self.is_channel_reader = shape.is_channel_reader;
        self.is_channel = shape.is_channel;
        self.is_self_talk = shape.is_self_talk;
        let signals: [fn(&Self); 8] = [
            Self::is_group_changed,
            Self::can_send_changed,
            Self::can_call_changed,
            Self::member_count_changed,
            Self::is_contact_request_changed,
            Self::is_channel_reader_changed,
            Self::is_channel_changed,
            Self::is_self_talk_changed,
        ];
        for (signal, changed) in signals.iter().zip(changed) {
            if changed {
                signal(self);
            }
        }
    }

    /// Accept contact request; see `accept_chat` property.
    pub fn accept_chat(&mut self) {
        self.act_on_chat("accept_chat", AfterChatAct::Reshape);
    }

    /// Block request's sender; see `block_chat` property.
    pub fn block_chat(&mut self) {
        self.act_on_chat("block_chat", AfterChatAct::Close);
    }

    /// Delete chat here; see `delete_chat` property.
    pub fn delete_chat(&mut self) {
        self.act_on_chat("delete_chat", AfterChatAct::Close);
    }

    /// Whole-chat call (`method(account, chat)`); on success re-read shape or close page.
    /// Refusal reported, page stays.
    fn act_on_chat(&mut self, method: &'static str, after: AfterChatAct) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            // Answer for a chat already left.
            if this.borrow().chat_id != chat_id {
                return;
            }
            match (result, after) {
                (Ok(()), AfterChatAct::Reshape) => this.borrow_mut().refresh_shape(),
                (Ok(()), AfterChatAct::Close) => this.borrow().closed(),
                (Err(err), _) => this.borrow().error(err.into()),
            }
        });

        runtime.spawn(async move {
            let result = rpc
                .call::<_, ()>(method, (account_id, chat_id))
                .await
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// Reread chat shape (request accepted here or elsewhere: field, edit, calls follow).
    fn refresh_shape(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |shape: ChatShape| {
            let Some(this) = ptr.as_pinned() else { return };
            // Answer for a chat already left.
            if this.borrow().chat_id != chat_id {
                return;
            }
            this.borrow_mut().take_shape(shape);
        });
        runtime.spawn(async move {
            done(chat_shape(&rpc, account_id, chat_id).await);
        });
    }

    /// Scroll target for `message_id`.
    pub fn reveal(&mut self, message_id: u32) {
        let row = self.row_of(message_id);
        self.revealed(message_id, row);
    }

    /// Go to quoted message; see `show_quoted` property. Row here: every chat message has one,
    /// fetched or not. Else core asked where it is (fresh: row's quote may be stale).
    pub fn show_quoted(&mut self, message_id: u32) {
        let row = self.row_of(message_id);
        if row >= 0 {
            self.revealed(message_id, row);
            return;
        }
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if message_id == 0 || chat_id == 0 {
            self.quote_missing();
            return;
        }
        // Core away: banner says so; "not found" would be wrong.
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |found: Option<(u32, String)>| {
            let Some(this) = ptr.as_pinned() else { return };
            // Answer for a chat already left.
            if this.borrow().chat_id != chat_id {
                return;
            }
            match found {
                Some((elsewhere, name)) => {
                    this.borrow()
                        .quote_elsewhere(elsewhere, message_id, name.into());
                }
                None => this.borrow().quote_missing(),
            }
        });
        runtime.spawn(async move {
            done(chat_elsewhere(&rpc, account_id, chat_id, message_id).await);
        });
    }

    /// Fill rows `first..=last` plus `MARGIN` each side, skipping filled/asked. Up to
    /// `IN_FLIGHT` overlap; past that ask drops, page re-asks when one lands.
    pub fn hydrate(&mut self, first: i32, last: i32) {
        self.on_screen = Some((first, last));
        self.see_late();
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 || self.fetches >= IN_FLIGHT {
            return;
        }
        let wanted = self.unloaded_between(first, last);
        if wanted.is_empty() {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };

        self.pending.extend(wanted.iter().copied());
        self.fetches = self.fetches.saturating_add(1);
        self.set_hydrating(true);
        let generation = self.generation;

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let asked = wanted.clone();
        let done = queued_callback(move |result: Result<Vec<MessageListItem>, String>| {
            if let Some(this) = ptr.as_pinned() {
                this.borrow_mut().hydrated(generation, &asked, result);
            }
        });

        runtime.spawn(async move {
            done(fetch_messages(&rpc, account_id, &wanted).await);
        });
    }

    /// Set hydrating flag on change.
    fn set_hydrating(&mut self, hydrating: bool) {
        if self.hydrating != hydrating {
            self.hydrating = hydrating;
            self.hydrating_changed();
        }
    }

    /// Unfetched row ids for view plus margin, max one page (fling would ask every row). On
    /// screen first, then margin nearest first (margin-first left screen bottom to next fetch).
    fn unloaded_between(&self, first: i32, last: i32) -> Vec<u32> {
        let rows = self.rows.borrow();
        let first = usize::try_from(first.max(0)).unwrap_or(0);
        let last = usize::try_from(last.max(0)).unwrap_or(0);
        fill_order(first, last, rows.iter().count())
            .into_iter()
            .map(|index| &rows[index])
            .filter(|item| !item.loaded && !self.pending.contains(&item.message_id))
            .map(|item| item.message_id)
            .take(PAGE)
            .collect()
    }

    /// `hydrate` rows came back: fill in place.
    fn hydrated(
        &mut self,
        generation: u64,
        asked: &[u32],
        result: Result<Vec<MessageListItem>, String>,
    ) {
        // Replaced by reload: drop; view asked again.
        if generation != self.generation {
            return;
        }
        for id in asked {
            self.pending.remove(id);
        }
        self.fetches = self.fetches.saturating_sub(1);
        let filled = result.map(|items| self.fill_rows(items));
        self.set_hydrating(self.fetches > 0);
        match filled {
            // In place: view keeps position, delegates.
            Ok(landed) if !landed.is_empty() => {
                self.rows_changed();
                // Chat opens with one screen; rest lands here, maybe after reader looked.
                if !self.reading_history {
                    self.mark_items_seen(&landed);
                }
                self.see_late();
            }
            Ok(_) => {}
            Err(err) => self.error(err.into()),
        }
    }

    /// Fill fetched rows in place by id (rows move mid-fetch); returns landed. Map, not scan:
    /// 10k rows times fifty.
    fn fill_rows(&mut self, items: Vec<MessageListItem>) -> Vec<MessageListItem> {
        let mut rows = self.rows.borrow_mut();
        let index_of: BTreeMap<u32, usize> = rows
            .iter()
            .enumerate()
            .map(|(index, row)| (row.message_id, index))
            .collect();
        let mut landed = Vec::new();
        for item in items {
            let Some(index) = index_of.get(&item.message_id).copied() else {
                continue;
            };
            landed.push(item.clone());
            // Fill keeps order and count: map valid.
            rows.change_line(index, item);
        }
        landed
    }

    /// Apply core event.
    pub fn handle_event(&mut self, context_id: u32, kind: QString, payload_json: QString) {
        if context_id != self.account_id || self.chat_id == 0 {
            return;
        }
        let kind = kind.to_string();
        let Some(payload) = json::chat_event(&payload_json.to_string(), self.chat_id) else {
            return;
        };

        match kind.as_str() {
            // New or changed content: sync what's lacking.
            "IncomingMsg" => self.sync_rows(),
            // Core names the message: its row goes even when newest, which the id-list read
            // can't tell from a send not listed yet (`RowDiff::between`). Unsaved copy, with
            // Saved Messages open under its original's chat.
            "MsgDeleted" => {
                if let Some(message_id) = json::u32_opt(&payload, "msgId") {
                    self.drop_row(message_id);
                }
                self.sync_rows();
            }
            // Plus re-read: limit-held download and other devices' edits land as this event, ids
            // unchanged (row said "Downloading…" till reopen).
            "MsgsChanged" => {
                self.sync_rows();
                if let Some(message_id) = json::u32_opt(&payload, "msgId").filter(|id| *id != 0) {
                    self.refresh_one(message_id);
                }
            }
            // Dropped events: rows may be wrong, nothing will say. Restart.
            "EventChannelOverflow" => self.reload(),
            // Delivery state, reaction, webxdc status ("3 votes", shown even if app closed): no
            // id-list change; names its row.
            "MsgDelivered" | "MsgRead" | "MsgFailed" | "ReactionsChanged"
            | "WebxdcStatusUpdate" => {
                if let Some(message_id) = json::u32_opt(&payload, "msgId") {
                    self.refresh_one(message_id);
                }
            }
            // Group or 1:1 contact rename.
            "ChatModified" | "ContactsChanged" => {
                if let Some(contact_id) = json::u32_opt(&payload, "contactId") {
                    self.refresh_sender(contact_id);
                }
                // Live location started, stopped or ran out (any device) is `ChatModified` too.
                self.refresh_sharing();
                self.refresh_name();
                // Join or leave: other half of header.
                self.refresh_member_count();
                // Request accepted, group left or rejoined, key arrived (any device): field follows.
                self.refresh_shape();
            }
            _ => {}
        }
    }

    /// Contact changed: name on their rows here, and on quotes of them. Not a reread of rows (but
    /// see `renamed`): core says this for every message a contact writes too (last seen).
    fn refresh_sender(&mut self, contact_id: u32) {
        let account_id = self.account_id;
        let concerned = {
            let rows = self.rows.borrow();
            let rows: Vec<_> = rows.iter().collect();
            rows.iter().any(|row| named_by(row, contact_id)) || !foreign_quotes(&rows).is_empty()
        };
        if !concerned {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |name: QString| {
            let Some(this) = ptr.as_pinned() else { return };
            // Contact ids unique per account only.
            if this.borrow().account_id != account_id || name.to_string().is_empty() {
                return;
            }
            let before = this
                .borrow_mut()
                .contact_names
                .insert(contact_id, name.clone());
            let unsure = {
                let this_ref = this.borrow();
                let mut rows = this_ref.rows.borrow_mut();
                let (changed, unsure) = {
                    let rows: Vec<_> = rows.iter().collect();
                    renamed(&rows, contact_id, before.as_ref(), &name)
                };
                for (index, row) in changed {
                    rows.change_line(index, row);
                }
                unsure
            };
            for message_id in unsure {
                this.borrow_mut().refresh_one(message_id);
            }
        });
        runtime.spawn(async move {
            let contacts: BTreeMap<u32, serde_json::Value> = rpc
                .call("get_contacts_by_ids", (account_id, [contact_id]))
                .await
                .unwrap_or_default();
            done(
                contacts
                    .get(&contact_id)
                    .map(|contact| json::text(contact, "/displayName"))
                    .unwrap_or_default(),
            );
        });
    }

    /// Reread chat name (`get_basic_chat_info`). Silent if unchanged.
    fn refresh_name(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |name: Option<String>| {
            let Some(this) = ptr.as_pinned() else { return };
            let Some(name) = name else { return };
            // Answer for a chat already left.
            if this.borrow().chat_id != chat_id {
                return;
            }
            if this.borrow().chat_name.to_string() != name {
                this.borrow_mut().chat_name = name.into();
                this.borrow().chat_name_changed();
            }
        });
        runtime.spawn(async move {
            let name = rpc
                .call::<_, serde_json::Value>("get_basic_chat_info", (account_id, chat_id))
                .await
                .ok()
                .map(|info| json::str_at(&info, "name").to_owned());
            done(name);
        });
    }

    /// Reread group member count (known groups only: 1:1 can't become one). On join/leave.
    fn refresh_member_count(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 || !self.is_group {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |count: u32| {
            let Some(this) = ptr.as_pinned() else { return };
            // Answer for a chat already left.
            if this.borrow().chat_id != chat_id {
                return;
            }
            if this.borrow().member_count != count {
                this.borrow_mut().member_count = count;
                this.borrow().member_count_changed();
            }
        });
        runtime.spawn(async move {
            done(member_count(&rpc, account_id, chat_id).await);
        });
    }

    /// Bring rows in line with chat's id list: arrivals and removals in place, reader stays.
    /// One read at a time ([`Self::syncing`]); event during read sets follow-up.
    fn sync_rows(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 {
            return;
        }
        if self.syncing {
            self.sync_again = true;
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        self.syncing = true;
        let generation = self.generation;

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<Vec<Entry>, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            // Pre-reload read: generation drops it.
            if this.borrow().generation != generation {
                return;
            }
            this.borrow_mut().syncing = false;
            let current = {
                let this = this.borrow();
                this.account_id == account_id && this.chat_id == chat_id
            };
            if current {
                match result {
                    Ok(entries) => this.borrow_mut().synced(&entries),
                    Err(err) => this.borrow().error(err.into()),
                }
            }
            // Flag taken after rows in: follow-up diffs vs them. Reorder reloaded.
            let again = std::mem::take(&mut this.borrow_mut().sync_again);
            if again {
                this.borrow_mut().sync_rows();
            }
        });

        runtime.spawn(async move {
            done(message_entries(&rpc, account_id, chat_id).await);
        });
    }

    /// Id list came back: remove gone rows, insert arrivals as placeholders under day. Not only
    /// at end: core sorts received by time sent, so late group message lands above others;
    /// reorder would restart model, losing reader's place.
    fn synced(&mut self, entries: &[Entry]) {
        let current: Vec<u32> = self
            .rows
            .borrow()
            .iter()
            .map(|item| item.message_id)
            .collect();
        match RowDiff::between(&current, &ids_of(entries)) {
            RowDiff::Same => {}
            RowDiff::Reordered => self.reload(),
            // Arrivals at end (common): append placeholders, no walk.
            RowDiff::Extended { arrived } => {
                {
                    let mut rows = self.rows.borrow_mut();
                    for entry in entries.get(current.len()..).unwrap_or_default() {
                        rows.push(placeholder(*entry));
                    }
                }
                self.rows_changed();
                self.absorb(arrived);
            }
            RowDiff::Changed { gone, arrived } => {
                self.remove_rows(&gone);
                place_arrivals(&mut self.rows.borrow_mut(), entries, &arrived);
                self.rows_changed();
                if !arrived.is_empty() {
                    self.absorb(arrived);
                }
            }
        }
    }

    /// Remove rows by index, backwards so indices stay valid.
    fn remove_rows(&mut self, gone: &[usize]) {
        let mut rows = self.rows.borrow_mut();
        for index in gone.iter().rev() {
            if let Some(row) = rows.iter().nth(*index) {
                self.late.remove(&row.message_id);
            }
            rows.remove(*index);
        }
        drop(rows);
        self.place_late();
    }

    /// Fetch arrived messages now, not on view ask: reader told (`arrived`); placeholder can't
    /// tell own from others'.
    fn absorb(&mut self, ids: Vec<u32>) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        let Some((rpc, runtime)) = connection() else {
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<Vec<MessageListItem>, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            if this.borrow().chat_id != chat_id {
                return;
            }
            let Ok(items) = result else { return };
            // By id: rows may move; send's reply may have filled one.
            let landed = this.borrow_mut().fill_rows(items);
            if landed.is_empty() {
                return;
            }
            this.borrow().rows_changed();
            // After fill: reader gone mid-fetch not credited.
            let looking = !this.borrow().reading_history;
            let late = this.borrow_mut().note_late(&landed);
            let incoming = landed.iter().filter(|item| !item.is_outgoing).count();
            let incoming = u32::try_from(incoming.saturating_sub(late)).unwrap_or(u32::MAX);
            if looking {
                this.borrow().mark_items_seen(&landed);
            }
            if incoming > 0 {
                this.borrow().arrived(incoming);
            }
        });

        runtime.spawn(async move {
            done(fetch_messages(&rpc, account_id, &ids).await);
        });
    }

    /// Reread one message, replace row. One read per message at a time; one more if marked
    /// meanwhile (receipt bursts).
    fn refresh_one(&mut self, message_id: u32) {
        let account_id = self.account_id;
        if !self
            .rows
            .borrow()
            .iter()
            .any(|item| item.message_id == message_id)
        {
            return;
        }
        if self.refreshing.contains(&message_id) {
            self.refresh_again.insert(message_id);
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        self.refreshing.insert(message_id);
        let generation = self.generation;

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<Vec<MessageListItem>, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            // Marks are this generation's: reload cleared them.
            let again = {
                let mut this_mut = this.borrow_mut();
                if this_mut.generation == generation {
                    this_mut.refreshing.remove(&message_id);
                    this_mut.refresh_again.remove(&message_id)
                } else {
                    false
                }
            };
            // Follow-up started before answer applied: no return skips it.
            if again {
                this.borrow_mut().refresh_one(message_id);
            }
            // Message ids unique per account only.
            if this.borrow().account_id != account_id {
                return;
            }
            let Some(item) = result.ok().and_then(|items| items.into_iter().next()) else {
                return;
            };
            // Index re-found (reload may replace rows); `change_line` doesn't check bounds.
            let existing = this
                .borrow()
                .rows
                .borrow()
                .iter()
                .position(|row| row.message_id == item.message_id);
            let Some(index) = existing else { return };
            this.borrow_mut().rows.borrow_mut().change_line(index, item);
            this.borrow().rows_changed();
        });

        runtime.spawn(async move {
            let result = fetch_messages(&rpc, account_id, &[message_id]).await;
            done(result);
        });
    }

    /// Row of `message_id`, or -1 if not loaded.
    pub fn row_of(&self, message_id: u32) -> i32 {
        self.rows
            .borrow()
            .iter()
            .position(|row| row.message_id == message_id)
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1)
    }

    /// Mark every loaded unread message read.
    pub fn mark_seen_all(&mut self) {
        let account_id = self.account_id;
        if account_id == 0 || self.unread_marked_chat != self.chat_id {
            return;
        }
        let unseen = self.unseen_ids();
        if unseen.is_empty() {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        runtime.spawn(async move {
            mark_seen(&rpc, account_id, unseen).await;
        });
    }

    /// Incoming unread rows owing receipts, read in place: cloning 10k rows ran on Qt thread per
    /// foreground and end-reach.
    fn unseen_ids(&self) -> Vec<u32> {
        self.rows
            .borrow()
            .iter()
            .filter(|item| is_unseen(item) && !self.late.contains(&item.message_id))
            .map(|item| item.message_id)
            .collect()
    }

    /// Send read receipts for these rows; items, not model: sync marks only what it added. Late
    /// ones wait (`see_late`); before unread mark is known all do, `mark_chat_seen` follows it.
    fn mark_items_seen(&self, items: &[MessageListItem]) {
        let account_id = self.account_id;
        let unseen: Vec<u32> = items
            .iter()
            .filter(|item| is_unseen(item) && !self.late.contains(&item.message_id))
            .map(|item| item.message_id)
            .collect();
        if account_id == 0 || unseen.is_empty() || self.unread_marked_chat != self.chat_id {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        runtime.spawn(async move {
            mark_seen(&rpc, account_id, unseen).await;
        });
    }

    /// Someone started or stopped looking. Entry-only marking failed: local fetch beats
    /// transition, sees `reading_history` true, skips; badge never cleared. Catches page
    /// settling and return to foreground.
    pub fn set_reading_history(&mut self, reading_history: bool) {
        if self.reading_history == reading_history {
            return;
        }
        self.reading_history = reading_history;
        self.reading_history_changed();
        if !reading_history {
            self.mark_chat_seen();
        }
    }

    /// Mark chat seen (`mark_seen_all` alone keeps badge); receipts for loaded rows. Not before
    /// unread mark is known, which calls again. Badge stays while a late message was not on screen:
    /// noticed, next opening would not find it (but see `unread_beyond_view`).
    fn mark_chat_seen(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 || self.unread_marked_chat != chat_id {
            return;
        }
        self.last_late_seen();
        let unseen = self.unseen_ids();
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        let beyond = std::mem::take(&mut self.unread_beyond_view);
        let all_seen = self.late.is_empty() || beyond;
        runtime.spawn(async move {
            if all_seen {
                if let Err(err) = rpc
                    .call::<_, ()>("marknoticed_chat", (account_id, chat_id))
                    .await
                {
                    log_line!("piirit: marknoticed_chat: {err:#}");
                }
            }
            mark_seen(&rpc, account_id, unseen).await;
        });
    }

    /// Delete here and on mail server.
    pub fn delete_message(&mut self, message_id: u32) {
        self.remove_message("delete_messages", message_id);
    }

    /// Delete here and for everyone (peers' cores act on deletion message). Refusals reported
    /// as failed sends.
    pub fn delete_message_for_all(&mut self, message_id: u32) {
        self.remove_message("delete_messages_for_all", message_id);
    }

    /// Ask core to delete; take row out once it agrees, not on core's event: id-list read can't
    /// show *newest* message gone (row past every id = list too old, `RowDiff::between`), and
    /// own last message is likeliest. Refusal leaves row.
    fn remove_message(&mut self, method: &'static str, message_id: u32) {
        let account_id = self.account_id;
        if account_id == 0 || message_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => this.borrow_mut().drop_row(message_id),
                Err(err) => this.borrow().error(err.into()),
            }
        });

        runtime.spawn(async move {
            done(act_on_message(&rpc, method, account_id, message_id).await);
        });
    }

    /// Take one row out if still here; core's event then agrees.
    fn drop_row(&mut self, message_id: u32) {
        let index = self
            .rows
            .borrow()
            .iter()
            .position(|row| row.message_id == message_id);
        let Some(index) = index else {
            return;
        };
        self.remove_rows(&[index]);
        self.rows_changed();
    }

    /// Retry failed message.
    pub fn resend_message(&mut self, message_id: u32) {
        self.act("resend_messages", message_id);
    }

    /// Replace own message text. Not `act`: takes text, page awaits landing. Links cleaned as
    /// sent. Core refuses others', notices, no-text (menu offers none): failed send. Same text:
    /// no-op success.
    pub fn edit_message(&mut self, message_id: u32, text: QString) {
        let account_id = self.account_id;
        if account_id == 0 || message_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };
        let text = self.outgoing_text(text.to_string().trim());

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => {
                    // Re-read: `MsgsChanged` may come after `edited` clears field.
                    this.borrow_mut().refresh_one(message_id);
                    this.borrow().edited(message_id);
                }
                Err(err) => this.borrow().error(err.into()),
            }
        });

        runtime.spawn(async move {
            // send_edit_request params: account, message, new text.
            let result = rpc
                .call::<_, ()>("send_edit_request", (account_id, message_id, text))
                .await
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// Fetch rest of download-limited message (one id, not `act`). Row re-read on `MsgsChanged`
    /// once landed; return says only started.
    pub fn download_full(&mut self, message_id: u32) {
        let account_id = self.account_id;
        if account_id == 0 || message_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                // InProgress now: show it.
                Ok(()) => this.borrow_mut().refresh_one(message_id),
                Err(err) => this.borrow().error(err.into()),
            }
        });

        runtime.spawn(async move {
            let result = rpc
                .call::<_, ()>("download_full_message", (account_id, message_id))
                .await
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// Copy message into another chat (needs destination, not `act`). Nothing refreshed: copy
    /// lands elsewhere.
    pub fn forward_to(&mut self, message_id: u32, chat_id: u32) {
        let account_id = self.account_id;
        if account_id == 0 || message_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            if let Err(err) = result {
                this.borrow().error(err.into());
            }
        });

        runtime.spawn(async move {
            let result = rpc
                .call::<_, ()>("forward_messages", (account_id, vec![message_id], chat_id))
                .await
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// Save message; see `save_message` property.
    pub fn save_message(&mut self, message_id: u32) {
        self.act("save_msgs", message_id);
    }

    /// Unsave message; see `unsave_message` property. Core announces only the copy's chat: row
    /// re-read on answer.
    pub fn unsave_message(&mut self, message_id: u32) {
        let account_id = self.account_id;
        let saved = self
            .rows
            .borrow()
            .iter()
            .find(|row| row.message_id == message_id)
            .map_or(0, |row| row.saved_message_id);
        if account_id == 0 || saved == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => this.borrow_mut().refresh_one(message_id),
                Err(err) => this.borrow().error(err.into()),
            }
        });

        runtime.spawn(async move {
            done(act_on_message(&rpc, "delete_messages", account_id, saved).await);
        });
    }

    /// Pin or unpin; see `pin_message` property. Not `act`: takes state. Row and bar follow
    /// core's `MsgsChanged`, `PinnedMessagesChanged`.
    pub fn pin_message(&mut self, message_id: u32, pinned: bool) {
        let account_id = self.account_id;
        if account_id == 0 || message_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            if let Err(err) = result {
                this.borrow().error(err.into());
            }
        });
        runtime.spawn(async move {
            let result = rpc
                .call::<_, ()>("set_pinned_message_state", (account_id, message_id, pinned))
                .await
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// React, or remove own reaction. Toggle from row: core sets whole list, same emoji gives
    /// empty. Not `act`. Row re-read on answer (instant tap) and `ReactionsChanged` (others').
    pub fn react(&mut self, message_id: u32, emoji: QString) {
        let account_id = self.account_id;
        let emoji = emoji.to_string().trim().to_owned();
        if account_id == 0 || message_id == 0 || emoji.is_empty() {
            return;
        }
        let mine = self
            .rows
            .borrow()
            .iter()
            .find(|row| row.message_id == message_id)
            .map(|row| row.my_reaction.to_string())
            .unwrap_or_default();
        let reaction: Vec<String> = if mine == emoji {
            Vec::new()
        } else {
            vec![emoji]
        };
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => this.borrow_mut().refresh_one(message_id),
                Err(err) => this.borrow().error(err.into()),
            }
        });

        runtime.spawn(async move {
            // send_reaction params: account, message, reactions; answers carrier id. Pinned:
            // deltachat-jsonrpc/tests/real_server.rs.
            let result = rpc
                .call::<_, serde_json::Value>("send_reaction", (account_id, message_id, reaction))
                .await
                .map(|_| ())
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// Call `method(account, [message])`, re-read row. Resend leaves id list unchanged (sync
    /// fetches missing only): row would keep "Send again".
    fn act(&mut self, method: &'static str, message_id: u32) {
        let account_id = self.account_id;
        if account_id == 0 || message_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => this.borrow_mut().refresh_one(message_id),
                Err(err) => this.borrow().error(err.into()),
            }
        });

        runtime.spawn(async move {
            done(act_on_message(&rpc, method, account_id, message_id).await);
        });
    }

    /// Send plain-text message.
    pub fn send(&mut self, text: QString) {
        self.send_message(self.outgoing_text(&text.to_string()), None);
    }

    /// Text as sent: links cleaned if asked.
    fn outgoing_text(&self, text: &str) -> String {
        if self.clean_links {
            links::clean_text(text)
        } else {
            text.to_owned()
        }
    }

    /// Send message with file.
    ///
    /// Bar video goes shrunk, once done (page holds button meanwhile). Other video started here
    /// for reader to send when ready: no send goes out on its own later.
    pub fn send_file(&mut self, text: QString, file_path: QString) {
        let path = local_path(&file_path.to_string());
        if path.is_empty() {
            self.error(QString::from("no file to send"));
            return;
        }
        if self.sending {
            return;
        }
        // Not held to recommended size (page warns; relays often take more).
        let name = file_name_of(&path);
        let text = self.outgoing_text(&text.to_string());
        let ours = self.recode.as_ref().filter(|recode| recode.source == path);
        match ours {
            Some(recode) if recode.as_is => self.send_message(text, Some((path, name))),
            Some(recode) => {
                if let Some(made) = recode.made.clone() {
                    self.in_flight = Some(made.clone());
                    self.send_message(text, Some((made, video::recoded_name(&name))));
                }
            }
            None => match video::plan(&path, self.media_quality, self.recommended_limit()) {
                Some(target) => {
                    self.drop_recode();
                    self.start_recode(path, target);
                    self.weigh();
                }
                None => self.send_message(text, Some((path, name))),
            },
        }
    }

    /// Stop shrinking: file goes as is; kept as not-to-make recode so limit or quality change
    /// doesn't restart it.
    pub fn cancel_preparing(&mut self) {
        let Some(recode) = self.recode.as_mut() else {
            return;
        };
        recode.cancel.store(true, Ordering::Relaxed);
        if let Some(made) = recode.made.take() {
            if self.in_flight.as_deref() != Some(made.as_str()) {
                video::discard(&made);
            }
        }
        recode.as_is = true;
        self.set_preparing(false);
        self.weigh();
    }

    /// Send recording as voice message.
    pub fn send_voice(&mut self, file_path: QString) {
        let path = local_path(&file_path.to_string());
        if path.is_empty() {
            self.error(QString::from("no recording to send"));
            return;
        }
        self.send_message(String::new(), Some((path, String::new())));
    }

    /// Send picture as sticker.
    pub fn send_sticker(&mut self, file_path: QString) {
        let path = local_path(&file_path.to_string());
        if path.is_empty() {
            self.error(QString::from("no file to send"));
            return;
        }
        let name = file_name_of(&path);
        self.send_outgoing(String::new(), Some((path, name)), None, true);
    }

    /// Send one point; see `send_location` property.
    pub fn send_location(&mut self, latitude: f64, longitude: f64) {
        if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
            self.error(QString::from("no location to send"));
            return;
        }
        let text = location::osm_link(latitude, longitude);
        self.send_outgoing(text, None, Some((latitude, longitude)), false);
    }

    /// Start or stop live location; see `share_location` property.
    pub fn share_location(&mut self, seconds: u32) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        // Started or stopped: core's `ChatModified` says so (`handle_event`).
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            if let Err(err) = result {
                this.borrow().error(err.into());
            }
        });
        runtime.spawn(async move {
            // End noted first: core's `ChatModified` reads it back.
            let until =
                (seconds > 0).then(|| location::unix_now().saturating_add(u64::from(seconds)));
            let noted: Result<serde_json::Value, _> = rpc
                .call(
                    "set_config",
                    (
                        account_id,
                        location::until_key(chat_id),
                        until.map(|until| until.to_string()),
                    ),
                )
                .await;
            if let Err(err) = noted {
                done(Err(err.to_string()));
                return;
            }
            done(
                rpc.call::<_, ()>(
                    "send_locations_to_chat",
                    (account_id, chat_id, i64::from(seconds)),
                )
                .await
                .map_err(|err| err.to_string()),
            );
        });
    }

    /// Ask core whether chat gets reader's location live.
    fn refresh_sharing(&mut self) {
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |sharing: Option<(bool, u64)>| {
            let Some(this) = ptr.as_pinned() else { return };
            if this.borrow().chat_id != chat_id {
                return;
            }
            // Unreadable: as was; next `ChatModified` asks again.
            let Some((sharing, until)) = sharing else {
                return;
            };
            let changed = {
                let this = this.borrow();
                this.sharing_location != sharing || this.sharing_until != until
            };
            if changed {
                let mut this = this.borrow_mut();
                this.sharing_location = sharing;
                this.sharing_until = until;
                this.sharing_location_changed();
            }
        });
        runtime.spawn(async move {
            let sharing = rpc
                .call::<_, bool>("is_sending_locations_to_chat", (account_id, chat_id))
                .await
                .ok();
            let until = match sharing {
                Some(true) => rpc
                    .call::<_, Option<String>>(
                        "get_config",
                        (account_id, location::until_key(chat_id)),
                    )
                    .await
                    .ok()
                    .flatten()
                    .and_then(|until| location::until_ahead(&until, location::unix_now())),
                _ => None,
            };
            done(sharing.map(|sharing| (sharing, until.unwrap_or(0))));
        });
    }

    /// Text and/or file. `file`: path and shown name; empty name for voice.
    fn send_message(&mut self, text: String, file: Option<(String, String)>) {
        self.send_outgoing(text, file, None, false);
    }

    /// The one send.
    fn send_outgoing(
        &mut self,
        text: String,
        file: Option<(String, String)>,
        location: Option<(f64, f64)>,
        sticker: bool,
    ) {
        // One at a time; guarded here, not only by button: other ways in, model knows answer.
        if self.sending {
            return;
        }
        let (account_id, chat_id) = (self.account_id, self.chat_id);
        // No chat yet: skip round trip for core's error.
        if account_id == 0 || chat_id == 0 {
            return;
        }
        let quoted = self.quoted_message_id;
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };

        self.sending = true;
        self.sending_changed();

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let sent_text = text.trim().to_owned();
        let typed = if location.is_none() {
            text.clone()
        } else {
            String::new()
        };
        let done = queued_callback(move |result: Result<Sent, String>| {
            let returned = result.is_err() && !typed.is_empty();
            if let Some(this) = ptr.as_pinned() {
                // Cleared by `save_draft`, which page calls on a refused text.
                this.borrow_mut().page_gone = returned;
                this.borrow_mut().sent_or_not(quoted, result);
                if !this.borrow().page_gone {
                    return;
                }
            }
            if returned {
                // Page left it out of its draft; nobody else has it.
                give_back((account_id, chat_id), &typed);
            }
        });

        let outgoing = Outgoing {
            text,
            file,
            location,
            quoted,
            sticker,
        };
        let open = OpenSend::new(account_id);
        runtime.spawn(async move {
            let result = outgoing.send(&rpc, account_id, chat_id).await;
            if result.is_ok() && closing() && !sent_text.is_empty() {
                drop_sent_draft(&rpc, account_id, chat_id, &sent_text).await;
            }
            drop(open);
            done(result);
        });
    }

    /// Core answered send: clear the way, put message on row or report failure.
    fn sent_or_not(&mut self, quoted: u32, result: Result<Sent, String>) {
        // Both paths: failed send retryable.
        self.sending = false;
        self.sending_changed();
        // Core copied it or won't. Kept while on bar (retry); else removed.
        if let Some(made) = self.in_flight.take() {
            let held = self
                .recode
                .as_ref()
                .is_some_and(|recode| recode.made.as_deref() == Some(made.as_str()));
            if !held {
                video::discard(&made);
            }
        }
        match result {
            Ok(sent) => self.place_sent(quoted, sent),
            Err(err) => self.error(err.into()),
        }
    }

    /// Sent message goes at chat end, or fills row own event made first.
    fn place_sent(&mut self, quoted: u32, sent: Sent) {
        let Sent { message_id, row } = sent;
        if let Some(item) = row {
            {
                let mut rows = self.rows.borrow_mut();
                let existing = rows.iter().position(|row| row.message_id == message_id);
                if let Some(index) = existing {
                    rows.change_line(index, item);
                } else {
                    rows.push(item);
                }
            }
            self.rows_changed();
        } else {
            self.sync_rows();
        }
        // Cleared once gone: failed send keeps reply, as does one picked meanwhile.
        if quoted != 0 && self.quoted_message_id == quoted {
            self.quoted_message_id = 0;
            self.quote_changed();
        }
        self.sent(message_id);
    }
}

impl Drop for ChatMessages {
    /// Drop this conversation's video being made or made; unsent.
    fn drop(&mut self) {
        if let Some(recode) = self.recode.take() {
            recode.cancel.store(true, Ordering::Relaxed);
            if let Some(made) = recode.made {
                if self.in_flight.as_deref() != Some(made.as_str()) {
                    video::discard(&made);
                }
            }
        }
    }
}

/// Video on bar, being made or made.
struct Recode {
    /// See `ChatMessages::next_recode`.
    id: u64,
    /// Picked file it is made from.
    source: String,
    /// Target it is made into.
    target: piirit_video::Target,
    /// Set to stop.
    cancel: Arc<AtomicBool>,
    /// Smaller file, once made.
    made: Option<String>,
    /// Goes as is: not shrunk, not smaller, or stopped.
    as_is: bool,
}

/// One message on its way to core.
struct Outgoing {
    /// Body; may be empty beside file.
    text: String,
    /// Path to attach and name shown; empty name for voice.
    file: Option<(String, String)>,
    /// Point carried, degrees: latitude, longitude.
    location: Option<(f64, f64)>,
    /// Message replied to, or 0.
    quoted: u32,
    /// File is a sticker, whatever its type.
    sticker: bool,
}

/// Model of that chat's page, if open; topmost.
fn opened_again((account_id, chat_id): (u32, u32)) -> Option<QPointer<ChatMessages>> {
    OPEN_CHATS.with(|open| {
        let open = open.borrow();
        let found = open.iter().rev().find(|chat| {
            chat.as_pinned().is_some_and(|chat| {
                let chat = chat.borrow();
                !chat.page_gone && chat.account_id == account_id && chat.chat_id == chat_id
            })
        });
        found.cloned()
    })
}

/// Kept words to core; once it is back ([`connected`]) if away.
fn write_draft(chat: (u32, u32), refused: impl Fn(String) + 'static) {
    let (Some((rpc, runtime)), Some(kept)) = (connection(), unwritten(chat)) else {
        return;
    };
    UNWRITTEN.with(|all| {
        if let Some(kept) = all.borrow_mut().get_mut(&chat) {
            kept.sending = true;
        }
    });
    let text = kept.text.clone();
    let done = queued_callback(move |failure: Option<String>| {
        UNWRITTEN.with(|all| {
            let mut all = all.borrow_mut();
            // Else newer words, with a write of their own.
            if all.get(&chat).is_some_and(|kept| kept.text == text) {
                if failure.is_none() {
                    all.remove(&chat);
                } else if let Some(kept) = all.get_mut(&chat) {
                    kept.sending = false;
                }
            }
        });
        if let Some(message) = failure {
            refused(message);
        }
    });
    let mut turn = DraftTurn::take(chat.0, chat.1);
    runtime.spawn(async move {
        turn.reached().await;
        let result = if !kept.whole {
            prepend_draft(&rpc, chat.0, chat.1, &kept.text).await
        } else if kept.text.is_empty() {
            rpc.call::<_, serde_json::Value>("remove_draft", chat)
                .await
                .map(|_| ())
                .map_err(|err| err.to_string())
        } else {
            set_draft(&rpc, chat.0, chat.1, kept.text).await
        };
        done(result.err());
    });
}

/// Core is back: words it has not got go to it. On Qt thread, before pages read their drafts.
pub(crate) fn connected() {
    let chats = UNWRITTEN.with(|kept| {
        let kept = kept.borrow();
        let chats = kept.iter().map(|(chat, kept)| (*chat, kept.whole));
        chats.collect::<Vec<_>>()
    });
    for (chat, whole) in chats {
        // Page open: it reads core's draft first, and joins them.
        if whole || opened_again(chat).is_none() {
            write_draft(chat, |message| {
                log_line!("piirit: draft kept while core was away: {message}");
            });
        }
    }
}

/// Refused text whose page is gone: into field of chat opened again (its page would write over
/// core's draft), else into draft, before words typed after it.
fn give_back(chat: (u32, u32), text: &str) {
    while let Some(again) = opened_again(chat) {
        let Some(again) = again.as_pinned() else {
            break;
        };
        // Cleared by `save_draft`; else page is going too.
        again.borrow_mut().page_gone = true;
        again.borrow().given_back(text.into());
        if !again.borrow().page_gone {
            return;
        }
    }
    let kept = unwritten(chat);
    let whole = kept.as_ref().is_some_and(|kept| kept.whole);
    let later = kept.map(|kept| kept.text).unwrap_or_default();
    keep_unwritten(chat, before(text, &later), whole);
    write_draft(chat, |_| ());
}

/// `text`, then `later` on a line of its own.
fn before(text: &str, later: &str) -> String {
    if text.is_empty() || later.is_empty() {
        format!("{text}{later}")
    } else {
        format!("{text}\n{later}")
    }
}

async fn prepend_draft(
    rpc: &RpcClient,
    account_id: u32,
    chat_id: u32,
    text: &str,
) -> Result<(), String> {
    let draft: serde_json::Value = rpc
        .call("get_draft", (account_id, chat_id))
        .await
        .map_err(|err| err.to_string())?;
    let whole = before(text, json::str_at(&draft, "text"));
    set_draft(rpc, account_id, chat_id, whole).await
}

/// Sent words are no draft. App on its way out only: else page drops them, and what was typed
/// after them stays.
async fn drop_sent_draft(rpc: &RpcClient, account_id: u32, chat_id: u32, text: &str) {
    let draft: serde_json::Value = rpc
        .call("get_draft", (account_id, chat_id))
        .await
        .unwrap_or_default();
    if json::str_at(&draft, "text").trim() == text {
        if let Err(err) = rpc
            .call::<_, serde_json::Value>("remove_draft", (account_id, chat_id))
            .await
        {
            log_line!("piirit: remove_draft: {err:#}");
        }
    }
}

/// `misc_set_draft` params: account, chat, text, file, filename, quote, view type (not
/// `misc_send_msg`'s). Pinned: deltachat-jsonrpc/tests/real_server.rs. Text only: file, reply stay
/// page's.
async fn set_draft(
    rpc: &RpcClient,
    account_id: u32,
    chat_id: u32,
    text: String,
) -> Result<(), String> {
    rpc.call::<_, serde_json::Value>(
        "misc_set_draft",
        (
            account_id,
            chat_id,
            Some(text),
            Option::<String>::None,
            Option::<String>::None,
            Option::<u32>::None,
            Option::<String>::None,
        ),
    )
    .await
    .map(|_| ())
    .map_err(|err| err.to_string())
}

/// Message core took. Row missing: core has it, reading it back failed; not a failed send, which
/// reader would repeat.
struct Sent {
    message_id: u32,
    row: Option<MessageListItem>,
}

impl Outgoing {
    /// Hand message to core, fetch the row it became.
    async fn send(
        self,
        rpc: &Arc<RpcClient>,
        account_id: u32,
        chat_id: u32,
    ) -> Result<Sent, String> {
        // Three kinds named, rest typed from file. Empty name = voice (just sound to core). Picture
        // named so core recodes it: `misc_send_msg` keeps `File` original size, and media quality
        // is read only in that recode (`media.rs`).
        let viewtype = match &self.file {
            Some(_) if self.sticker => Some("Sticker"),
            Some((_, name)) if name.is_empty() => Some("Voice"),
            Some((path, _)) => media::outgoing_viewtype(path),
            None => None,
        };
        if let Some(viewtype) = viewtype {
            self.send_as(rpc, account_id, chat_id, viewtype).await
        } else {
            self.send_text_or_file(rpc, account_id, chat_id).await
        }
    }

    /// Send with view type via `send_msg`.
    async fn send_as(
        self,
        rpc: &Arc<RpcClient>,
        account_id: u32,
        chat_id: u32,
        viewtype: &str,
    ) -> Result<Sent, String> {
        let (path, name) = self.file.unzip();
        // send_msg params: account, chat, MessageData (camelCase, view type by variant name).
        // Pinned: deltachat-jsonrpc/tests/real_server.rs.
        let data = serde_json::json!({
            // Empty would be body ""; voice is named for nobody.
            "text": (!self.text.is_empty()).then_some(self.text),
            "file": path,
            "filename": name.filter(|name| !name.is_empty()),
            "viewtype": viewtype,
            "quotedMessageId": (self.quoted != 0).then_some(self.quoted),
        });
        match rpc
            .call::<_, u32>("send_msg", (account_id, chat_id, data))
            .await
        {
            Ok(message_id) => Ok(Sent {
                message_id,
                row: fetch_messages(rpc, account_id, &[message_id])
                    .await
                    .ok()
                    .and_then(|rows| rows.into_iter().next()),
            }),
            Err(err) => Err(err.to_string()),
        }
    }

    /// Text, file, or both, via `misc_send_msg`.
    async fn send_text_or_file(
        self,
        rpc: &Arc<RpcClient>,
        account_id: u32,
        chat_id: u32,
    ) -> Result<Sent, String> {
        let (path, name) = self.file.unzip();
        // Caption-only is text; "" would be body "".
        let text = (!self.text.is_empty()).then_some(self.text);
        // misc_send_msg params: account, chat, text, file, filename, location, quote.
        // Pinned: deltachat-jsonrpc/tests/real_server.rs.
        let sent = rpc
            .call::<_, (u32, serde_json::Value)>(
                "misc_send_msg",
                (
                    account_id,
                    chat_id,
                    text,
                    path,
                    name,
                    self.location,
                    (self.quoted != 0).then_some(self.quoted),
                ),
            )
            .await
            .map_err(|err| err.to_string());
        match sent {
            Ok((message_id, message)) => {
                let mut row = row_from(message_id, &message);
                // Sent .xdc an app on its row at once, not a file until reopen.
                with_extras(rpc, account_id, std::slice::from_mut(&mut row)).await;
                Ok(Sent {
                    message_id,
                    row: Some(row),
                })
            }
            Err(err) => Err(err),
        }
    }
}

/// Rows vs chat's current id list.
enum RowDiff {
    /// Nothing: rows are the list.
    Same,
    /// Moved: only a reload can fix.
    Reordered,
    /// Rows plus `arrived` after them: nothing gone, arrivals at end only.
    Extended { arrived: Vec<u32> },
    /// Gone rows by index; arrived ids in chat order.
    Changed { gone: Vec<usize>, arrived: Vec<u32> },
}

impl RowDiff {
    /// Compare row ids with chat's in order. Kept rows must keep chat order, else reorder;
    /// arrivals anywhere. Missing row with id past every listed id is newer, not gone: ids
    /// count up; send's reply adds row during older list read (else it vanished and returned).
    fn between(current: &[u32], ids: &[u32]) -> Self {
        if current == ids {
            return Self::Same;
        }
        // Common case first: one comparison, no set.
        if let Some(tail) = ids.strip_prefix(current) {
            return Self::Extended {
                arrived: tail.to_vec(),
            };
        }
        let present: HashSet<u32> = ids.iter().copied().collect();
        let newest = ids.iter().copied().max().unwrap_or(0);
        let kept: Vec<u32> = current
            .iter()
            .copied()
            .filter(|id| present.contains(id))
            .collect();
        if !in_order(&kept, ids) {
            return Self::Reordered;
        }
        let gone: Vec<usize> = current
            .iter()
            .enumerate()
            .filter(|(_, id)| !present.contains(id) && **id <= newest)
            .map(|(index, _)| index)
            .collect();
        // Set: per-id row scan is 10k squared per event.
        let held: HashSet<u32> = kept.iter().copied().collect();
        let arrived: Vec<u32> = ids
            .iter()
            .copied()
            .filter(|id| !held.contains(id))
            .collect();
        if gone.is_empty() && arrived.is_empty() {
            Self::Same
        } else {
            Self::Changed { gone, arrived }
        }
    }
}

/// `kept` is `ids` minus some: same order, nothing moved.
fn in_order(kept: &[u32], ids: &[u32]) -> bool {
    let mut kept = kept.iter();
    let mut next = kept.next();
    for id in ids {
        if next == Some(id) {
            next = kept.next();
        }
    }
    next.is_none()
}

/// Placeholder for each of `arrived` at its list position. Rows are list minus arrivals, in
/// order (`RowDiff` ensures), so each entry is arrival (after previous) or held row: at
/// walk, or past rows newer than list.
fn place_arrivals(rows: &mut MessageListModel, entries: &[Entry], arrived: &[u32]) {
    if arrived.is_empty() {
        return;
    }
    let arrived: HashSet<u32> = arrived.iter().copied().collect();
    let mut held = rows.iter().count();
    let mut at = 0;
    for entry in entries {
        if arrived.contains(&entry.message_id) {
            rows.insert(at, placeholder(*entry));
            held = held.saturating_add(1);
            at = at.saturating_add(1);
        } else if let Some(offset) =
            (at..held).position(|index| rows[index].message_id == entry.message_id)
        {
            at = at.saturating_add(offset).saturating_add(1);
        }
    }
}

/// Rows to fill for view `first..=last` of `count`: on-screen, then margin below/above
/// alternately, nearest first.
fn fill_order(first: usize, last: usize, count: usize) -> Vec<usize> {
    let Some(bottom) = count.checked_sub(1).filter(|_| first <= last) else {
        return Vec::new();
    };
    let last = last.min(bottom);
    let first = first.min(last);
    let mut order: Vec<usize> = (first..=last).collect();
    for distance in 1..=MARGIN {
        if let Some(below) = last.checked_add(distance).filter(|&below| below < count) {
            order.push(below);
        }
        if let Some(above) = first.checked_sub(distance) {
            order.push(above);
        }
    }
    order
}

/// Chat's messages, oldest first, under their day. Last arg asks core for day markers at
/// local midnight (not UTC; checked vs `deltachat-rpc-server`, three zones), as
/// `local_day_number` on fetched rows: day can't change on fill.
pub(crate) async fn message_entries(
    rpc: &RpcClient,
    account_id: u32,
    chat_id: u32,
) -> Result<Vec<Entry>, String> {
    let items: Vec<serde_json::Value> = rpc
        .call("get_message_list_items", (account_id, chat_id, false, true))
        .await
        .map_err(|err| err.to_string())?;
    let mut entries = Vec::with_capacity(items.len());
    // Day from last marker: core emits one before each day's first message.
    let mut day_number = 0;
    for item in &items {
        match json::str_at(item, "kind") {
            "dayMarker" => {
                if let Some(timestamp) = item.get("timestamp").and_then(serde_json::Value::as_i64) {
                    day_number = local_day_number(timestamp);
                }
            }
            "message" => {
                // `rename_all` renames variants, not fields: snake_case on wire.
                // `msgId` too, in case.
                if let Some(message_id) =
                    json::u32_opt(item, "msg_id").or_else(|| json::u32_opt(item, "msgId"))
                {
                    entries.push(Entry {
                        message_id,
                        day_number,
                    });
                }
            }
            _ => {}
        }
    }
    Ok(entries)
}

/// Call `method(account, [message])`: one-message action (delete, resend), for rows and
/// media pages.
pub(crate) async fn act_on_message(
    rpc: &RpcClient,
    method: &'static str,
    account_id: u32,
    message_id: u32,
) -> Result<(), String> {
    rpc.call::<_, ()>(method, (account_id, vec![message_id]))
        .await
        .map_err(|err| err.to_string())
}

/// Fetch several messages in one round trip.
pub(crate) async fn fetch_messages(
    rpc: &Arc<RpcClient>,
    account_id: u32,
    ids: &[u32],
) -> Result<Vec<MessageListItem>, String> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let loaded: BTreeMap<u32, serde_json::Value> = rpc
        .call("get_messages", (account_id, ids))
        .await
        .map_err(|err| err.to_string())?;
    let mut rows: Vec<MessageListItem> = ids
        .iter()
        .filter_map(|id| {
            let message = loaded.get(id)?;
            // Core's `{kind: "loadingError"}`: skip, no blank row.
            if json::str_at(message, "kind") == "loadingError" {
                return None;
            }
            Some(row_from(*id, message))
        })
        .collect();
    with_extras(rpc, account_id, &mut rows).await;
    Ok(rows)
}

/// Extras round trips in flight. Calls/Apps page: fifty rows; serial = fifty trips before
/// anything shows, all at once queues ahead of other calls.
const EXTRAS_IN_FLIGHT: usize = 8;

/// Extra a row needs from core, for kinds that need one.
enum Extra {
    /// App row's drawing data.
    Webxdc(webxdc::Extras),
    /// Call state; nothing if core can't describe it.
    Call(Option<calls::Summary>),
}

/// Extras for app and call rows, one round trip each. App: name, icon, self-description.
/// Call: state, drawn instead of core's English sentence. Up to `EXTRAS_IN_FLIGHT`.
async fn with_extras(rpc: &Arc<RpcClient>, account_id: u32, rows: &mut [MessageListItem]) {
    let mut wanted: VecDeque<(usize, u32, bool)> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| match row.view_type.to_string().as_str() {
            "Webxdc" => Some((index, row.message_id, false)),
            "Call" => Some((index, row.message_id, true)),
            _ => None,
        })
        .collect();
    let mut asked = tokio::task::JoinSet::new();
    loop {
        while asked.len() < EXTRAS_IN_FLIGHT {
            let Some((index, message_id, is_call)) = wanted.pop_front() else {
                break;
            };
            let rpc = Arc::clone(rpc);
            asked.spawn(async move {
                let extra = if is_call {
                    Extra::Call(calls::summary(&rpc, account_id, message_id).await.ok())
                } else {
                    Extra::Webxdc(webxdc::extras(&rpc, account_id, message_id).await)
                };
                (index, extra)
            });
        }
        let Some(answered) = asked.join_next().await else {
            break;
        };
        // Task lost with runtime: row stays as built.
        if let Ok((index, extra)) = answered {
            if let Some(row) = rows.get_mut(index) {
                put_extra(row, extra);
            }
        }
    }
}

/// Put `with_extras` result on `row`.
fn put_extra(row: &mut MessageListItem, extra: Extra) {
    match extra {
        Extra::Webxdc(extras) => {
            row.webxdc_name = extras.name.into();
            row.webxdc_document = extras.document.into();
            row.webxdc_summary = extras.summary.into();
            row.webxdc_icon = extras.icon_path.into();
        }
        Extra::Call(Some(call)) => {
            row.call_state = call.state.into();
            row.call_has_video = call.has_video;
            row.call_duration = call.duration;
        }
        // Undescribed call draws as core's text.
        Extra::Call(None) => {}
    }
}

/// Incoming and not yet read by account.
fn is_unseen(item: &MessageListItem) -> bool {
    !item.is_outgoing && UNSEEN_STATES.contains(&item.state)
}

/// Mark read here and on other devices, sending read receipt (`marknoticed_chat` does
/// neither).
async fn mark_seen(rpc: &RpcClient, account_id: u32, unseen: Vec<u32>) {
    if unseen.is_empty() {
        return;
    }
    if let Err(err) = rpc
        .call::<_, ()>("markseen_msgs", (account_id, unseen))
        .await
    {
        log_line!("piirit: markseen_msgs: {err:#}");
    }
}

/// Chat holding `message_id` and its name, if not `here`. `None`: gone (core loads no deleted
/// message, errs) or here after all (not in list: deleted since).
async fn chat_elsewhere(
    rpc: &RpcClient,
    account_id: u32,
    here: u32,
    message_id: u32,
) -> Option<(u32, String)> {
    let message: serde_json::Value = rpc
        .call("get_message", (account_id, message_id))
        .await
        .ok()?;
    let chat_id = other_chat(&message, here)?;
    let name = basic_chat_info(rpc, account_id, chat_id)
        .await
        .map(|info| json::str_at(&info, "name").to_owned())
        .unwrap_or_default();
    Some((chat_id, name))
}

/// Message's chat if a real one other than `here`.
fn other_chat(message: &serde_json::Value, here: u32) -> Option<u32> {
    Some(json::u32_at(message, "chatId")).filter(|chat_id| *chat_id != 0 && *chat_id != here)
}

/// Core's `get_basic_chat_info`; nothing if undescribable.
async fn basic_chat_info(
    rpc: &RpcClient,
    account_id: u32,
    chat_id: u32,
) -> Option<serde_json::Value> {
    rpc.call("get_basic_chat_info", (account_id, chat_id))
        .await
        .ok()
}

/// Basic info is a group, mailing list or broadcast.
pub(crate) fn is_group_info(info: &serde_json::Value) -> bool {
    !matches!(json::str_at(info, "chatType"), "Single" | "")
}

/// Chat facts beside messages: sender shown, writable, calls, request, channel.
#[derive(Clone, Copy, Default)]
// Facts, each bound on its own; see `ChatMessages`.
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct ChatShape {
    /// Group, mailing list or broadcast.
    pub is_group: bool,
    /// Account can send (not if left group / unaccepted request).
    pub can_send: bool,
    /// Call placeable; see `ChatMessages::can_call`.
    pub can_call: bool,
    /// Member count incl. reader, for group header; 0 elsewhere (1:1 too).
    pub member_count: u32,
    /// Unaccepted contact request.
    pub is_contact_request: bool,
    /// Channel joined; see `ChatMessages::is_channel_reader`.
    pub is_channel_reader: bool,
    /// Channel, own or joined; see `ChatMessages::is_channel`.
    pub is_channel: bool,
    /// Saved Messages; see `ChatMessages::is_self_talk`.
    pub is_self_talk: bool,
    /// Core answered both asks; `can_send` false otherwise means unknown.
    pub known: bool,
}

/// What a whole-chat call leaves: same chat, new shape (accepted), or nothing (blocked, deleted).
#[derive(Clone, Copy)]
enum AfterChatAct {
    Reshape,
    Close,
}

/// Opening content: shape, messages by day, one page around `find_message_id`
/// (`opening_page`). Page waits on all, so shape asked beside messages.
pub(crate) async fn open_chat(
    rpc: &Arc<RpcClient>,
    account_id: u32,
    chat_id: u32,
    find_message_id: u32,
) -> Result<(ChatShape, Vec<Entry>, Vec<MessageListItem>), String> {
    let shape = {
        let rpc = Arc::clone(rpc);
        tokio::spawn(async move { chat_shape(&rpc, account_id, chat_id).await })
    };
    let messages = async {
        let entries = message_entries(rpc, account_id, chat_id).await?;
        // One page's content: ten thousand messages would stall Qt.
        let page = ids_of(opening_page(&entries, find_message_id));
        let items = fetch_messages(rpc, account_id, &page).await?;
        Ok::<_, String>((entries, items))
    }
    .await;
    match messages {
        // Shape unreadable (task lost): undescribable chat.
        Ok((entries, items)) => Ok((shape.await.unwrap_or_default(), entries, items)),
        Err(err) => {
            shape.abort();
            Err(err)
        }
    }
}

/// Chat shape: kind (`get_basic_chat_info`), `can_send` (asked beside), group member
/// count. Unknown = 1:1 taking nothing, offers least.
async fn chat_shape(rpc: &Arc<RpcClient>, account_id: u32, chat_id: u32) -> ChatShape {
    let can_send = {
        let rpc = Arc::clone(rpc);
        tokio::spawn(async move {
            rpc.call::<_, bool>("can_send", (account_id, chat_id))
                .await
                .ok()
        })
    };
    let Some(info) = basic_chat_info(rpc, account_id, chat_id).await else {
        can_send.abort();
        return ChatShape::default();
    };
    let is_group = is_group_info(&info);
    let member_count = if is_group {
        member_count(rpc, account_id, chat_id).await
    } else {
        0
    };
    let can_send = can_send.await.ok().flatten();
    let known = can_send.is_some();
    let can_send = can_send.unwrap_or(false);
    ChatShape {
        is_group,
        can_send,
        can_call: takes_calls(&info, is_group, can_send),
        member_count,
        is_contact_request: json::flag(&info, "isContactRequest"),
        is_channel_reader: json::str_at(&info, "chatType") == "InBroadcast",
        is_channel: matches!(
            json::str_at(&info, "chatType"),
            "OutBroadcast" | "InBroadcast"
        ),
        is_self_talk: json::flag(&info, "isSelfTalk"),
        known,
    }
}

/// Call placeable, from core flags (basic and full chat info). `can_send` rules out device
/// chat and contact request; rest pre-asks core's refusal.
pub(crate) fn takes_calls(info: &serde_json::Value, is_group: bool, can_send: bool) -> bool {
    !is_group && can_send && !json::flag(info, "isSelfTalk") && !json::flag(info, "isDeviceChat")
}

/// Leavable, from full chat info: group that takes messages, followed channel. Group in a request
/// not: core takes account out here, then sends nothing, so others keep it in.
pub(crate) fn is_leavable(info: &serde_json::Value) -> bool {
    match json::str_at(info, "chatType") {
        "Group" => json::flag(info, "canSend"),
        "InBroadcast" => json::flag(info, "selfInGroup"),
        _ => false,
    }
}

/// Member count, 0 if unlisted (`get_chat_contacts` ids; members are `chat_info.rs`'s).
pub(crate) async fn member_count(rpc: &RpcClient, account_id: u32, chat_id: u32) -> u32 {
    rpc.call::<_, Vec<u32>>("get_chat_contacts", (account_id, chat_id))
        .await
        .ok()
        .and_then(|ids| u32::try_from(ids.len()).ok())
        .unwrap_or(0)
}

/// Days since epoch in viewer's timezone, offset *at that instant*: current one put
/// DST-crossing messages an hour out. Unplaceable timestamp: UTC, not missing list.
#[must_use]
pub fn local_day_number(timestamp: i64) -> i64 {
    let Ok(when) = Timestamp::from_second(timestamp) else {
        return timestamp.div_euclid(86_400);
    };
    // Whole days: zone behind UTC doesn't borrow a day as (ts + offset) / 86400 would.
    let date = when.to_zoned(TimeZone::system()).date();
    date.since(Date::constant(1970, 1, 1)).map_or_else(
        |_| timestamp.div_euclid(86_400),
        |span| i64::from(span.get_days()),
    )
}

/// Placeholder for unfetched entry, one per id-list message: row 0 stays first.
fn placeholder(entry: Entry) -> MessageListItem {
    MessageListItem {
        message_id: entry.message_id,
        // Day known before message: heading right, never resizes.
        day_number: entry.day_number,
        loaded: false,
        ..MessageListItem::default()
    }
}

/// Row stands under this contact's name; `~` one was sent along with message.
fn named_by(row: &MessageListItem, contact_id: u32) -> bool {
    row.loaded
        && row.sender_id == contact_id
        && !row.is_outgoing
        && !row.sender_name.to_string().starts_with('~')
}

/// Messages, with quote's author, quoting one not among `rows`: whose it is, only core knows.
fn foreign_quotes<'a>(rows: &[&'a MessageListItem]) -> Vec<(u32, &'a QString)> {
    let here: HashSet<u32> = rows
        .iter()
        .filter(|row| row.loaded)
        .map(|row| row.message_id)
        .collect();
    rows.iter()
        .filter(|row| row.quote_message_id != 0 && !here.contains(&row.quote_message_id))
        .filter(|row| !row.quote_author.to_string().starts_with('~'))
        .map(|row| (row.message_id, &row.quote_author))
        .collect()
}

/// Rows that change, by index, when contact is called `name` now: theirs, and quotes of them. Then
/// messages whose quote may be of them: core has to say. `before`: name last heard; without it or
/// a row of theirs, any other name may have been theirs.
fn renamed(
    rows: &[&MessageListItem],
    contact_id: u32,
    before: Option<&QString>,
    name: &QString,
) -> (Vec<(usize, MessageListItem)>, Vec<u32>) {
    let stale = |row: &MessageListItem| named_by(row, contact_id) && row.sender_name != *name;
    let mut old: Vec<&QString> = rows
        .iter()
        .filter(|row| stale(row))
        .map(|row| &row.sender_name)
        .collect();
    old.extend(before.filter(|before| *before != name));
    let unknown = before.is_none() && !rows.iter().any(|row| named_by(row, contact_id));
    let unsure = foreign_quotes(rows)
        .into_iter()
        .filter(|(_, author)| old.contains(author) || (unknown && *author != name))
        .map(|(message_id, _)| message_id)
        .collect();
    // Quote carries its author's name only, and two may share it: original says whose.
    let authors: HashMap<u32, u32> = rows
        .iter()
        .filter(|row| row.loaded)
        .map(|row| (row.message_id, row.sender_id))
        .collect();
    let named = |row: &MessageListItem| old.contains(&&row.quote_author);
    let quotes = |row: &MessageListItem| {
        named(row) && authors.get(&row.quote_message_id) == Some(&contact_id)
    };
    let changed = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| stale(row) || quotes(row))
        .map(|(index, row)| {
            let mut new = (*row).clone();
            if stale(row) {
                new.sender_name = name.clone();
            }
            if quotes(row) {
                new.quote_author = name.clone();
            }
            (index, new)
        })
        .collect();
    (changed, unsure)
}

/// Name a message or quote stands under. `overridden`: set for a sender not in the group; core
/// leaves the mark to the app.
fn signed(overridden: &str, contact: QString) -> QString {
    if overridden.is_empty() {
        contact
    } else {
        format!("~{overridden}").into()
    }
}

/// Day core lists message under, as its day markers: by sort time (saved copy keeps its original's
/// `timestamp`). Sort time 0: chat's opening notice, no marker. None in send's short object.
fn day_listed(message: &serde_json::Value, timestamp: i64) -> i64 {
    match message
        .get("sortTimestamp")
        .and_then(serde_json::Value::as_i64)
    {
        Some(0) => 0,
        Some(sorted) => local_day_number(sorted),
        None => local_day_number(timestamp),
    }
}

/// One row from core's message object.
fn row_from(message_id: u32, message: &serde_json::Value) -> MessageListItem {
    let timestamp = json::i64_at(message, "timestamp");
    let sender_name = signed(
        json::str_at(message, "overrideSenderName"),
        json::text(message, "/sender/displayName"),
    );
    let text = json::str_at(message, "text");
    let is_outgoing = json::u32_opt(message, "fromId") == Some(1);
    let state = json::u32_at(message, "state");
    let file_path = json::str_at(message, "file");
    let view_type = json::str_at(message, "viewType");
    // Core gives 0x0 for GIF (probes PNG/JPEG only): read header so row height holds on
    // decode.
    let (image_width, image_height) = match (
        json::i32_at(message, "dimensionsWidth"),
        json::i32_at(message, "dimensionsHeight"),
    ) {
        (0, 0) if view_type == "Gif" => gif_dimensions(file_path).unwrap_or((0, 0)),
        // Core doesn't probe video, few clients send size: track header gives real shape, not
        // 16:9 guess.
        (0, 0) if view_type == "Video" => video_dimensions(file_path).unwrap_or((0, 0)),
        known => known,
    };
    MessageListItem {
        message_id,
        loaded: true,
        text: text.into(),
        // Rendered per fetch: switch rendered/raw needs no round trip.
        styled_text: markdown::render(text).into(),
        is_edited: json::flag(message, "isEdited"),
        // Absent from send's short object; composed messages never held back.
        download_state: json::text(message, "/downloadState"),
        // Core marks cut messages both ways, own long sends too.
        has_html: json::flag(message, "hasHtml"),
        // Contact 1 is DC_CONTACT_ID_SELF.
        is_outgoing,
        timestamp,
        day_number: day_listed(message, timestamp),
        state,
        // Set at build, rebuilt on change; playing GIF keeps its runs, unscrolled-to one still new.
        is_new: !is_outgoing && UNSEEN_STATES.contains(&state),
        sender_name,
        sender_color: json::text(message, "/sender/color"),
        is_info: json::flag(message, "isInfo"),
        // Absent from fake core's short `misc_send_msg` object; composed isn't forward. Real
        // forwards via `get_messages`.
        is_forwarded: json::flag(message, "isForwarded"),
        quote_text: json::text(message, "/quote/text"),
        quote_author: signed(
            json::str_at(message, "/quote/overrideSenderName"),
            json::text(message, "/quote/authorDisplayName"),
        ),
        // `JustText` quote has none.
        quote_message_id: json::u32_at(message, "/quote/messageId"),
        quote_is_voice: json::str_at(message, "/quote/viewType") == "Voice",
        file_path: file_path.into(),
        file_name: json::text(message, "/fileName"),
        view_type: view_type.into(),
        // 0 if unsized: nothing may divide by these.
        image_width,
        image_height,
        file_mime: json::text(message, "/fileMime"),
        file_bytes: message
            .get("fileBytes")
            .and_then(serde_json::Value::as_u64)
            .map_or(0.0, |bytes| {
                // f64 (QML has no 64-bit int); saturates at 4 GiB, exact to 2^53.
                f64::from(u32::try_from(bytes).unwrap_or(u32::MAX))
            }),
        duration_ms: json::i32_at(message, "duration"),
        vcard_name: json::text(message, "/vcardContact/displayName"),
        vcard_addr: json::text(message, "/vcardContact/addr"),
        vcard_color: json::text(message, "/vcardContact/color"),
        reactions: reactions_json(message).into(),
        my_reaction: own_reaction(message).into(),
        has_location: json::flag(message, "hasLocation"),
        starts_location: json::str_at(message, "systemMessageType") == "LocationStreamingEnabled",
        sender_id: json::u32_at(message, "fromId"),
        is_pinned: json::flag(message, "isPinned"),
        saved_message_id: json::u32_at(message, "savedMessageId"),
        original_message_id: json::u32_at(message, "originalMsgId"),
        // Filled by `with_extras` for app rows (another call).
        ..MessageListItem::default()
    }
}

/// GIF size from screen descriptor: two LE u16 after 6-byte signature; `None` if not GIF.
fn gif_dimensions(path: &str) -> Option<(i32, i32)> {
    use std::io::Read;
    if path.is_empty() {
        return None;
    }
    let mut header = [0_u8; 10];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    if &header[..4] != b"GIF8" {
        return None;
    }
    let width = i32::from(u16::from_le_bytes([header[6], header[7]]));
    let height = i32::from(u16::from_le_bytes([header[8], header[9]]));
    (width > 0 && height > 0).then_some((width, height))
}

/// Video size from MP4 `tkhd`, swapped if matrix turns it upright (phones store upright
/// video sideways). Box headers only (`mdat` skipped by size): movie header before or after
/// media. `None` if missing, not ISO media (MP4, MOV, 3GP), or no video track.
fn video_dimensions(path: &str) -> Option<(i32, i32)> {
    if path.is_empty() {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    // `box_header` keeps boxes inside file: sums stay far from u64 top.
    let mut at = 0_u64;
    let mut first = true;
    while at.saturating_add(8) <= len {
        let (size, kind) = mp4::box_header(&mut file, at, len)?;
        if first && &kind != b"ftyp" {
            return None;
        }
        first = false;
        if &kind == b"moov" {
            return mp4::video_track_size(&mut file, at.saturating_add(8), at.saturating_add(size));
        }
        at = at.saturating_add(size);
    }
    None
}

/// ISO media layout walked by `video_dimensions`.
mod mp4 {
    use std::io::{Read, Seek, SeekFrom};

    /// Box at `at`: size with header, type; `None` if impossible.
    pub(super) fn box_header(
        file: &mut std::fs::File,
        at: u64,
        end: u64,
    ) -> Option<(u64, [u8; 4])> {
        let mut header = [0_u8; 8];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut header).ok()?;
        let kind = [header[4], header[5], header[6], header[7]];
        let size = match u32::from_be_bytes([header[0], header[1], header[2], header[3]]) {
            // To end of file.
            0 => end.checked_sub(at)?,
            // 64-bit size follows type.
            1 => {
                let mut large = [0_u8; 8];
                file.read_exact(&mut large).ok()?;
                u64::from_be_bytes(large)
            }
            size => u64::from(size),
        };
        // Checked: wrapped size would walk back to start forever.
        (size >= 8 && at.checked_add(size).is_some_and(|stop| stop <= end)).then_some((size, kind))
    }

    /// First sized track in `from..to`: audio tracks have none.
    pub(super) fn video_track_size(
        file: &mut std::fs::File,
        from: u64,
        to: u64,
    ) -> Option<(i32, i32)> {
        let mut at = from;
        while at.saturating_add(8) <= to {
            let (size, kind) = box_header(file, at, to)?;
            if &kind == b"trak" {
                if let Some(found) = track_size(file, at.saturating_add(8), at.saturating_add(size))
                {
                    return Some(found);
                }
            }
            at = at.saturating_add(size);
        }
        None
    }

    /// Size `tkhd` gives, turned per matrix.
    fn track_size(file: &mut std::fs::File, from: u64, to: u64) -> Option<(i32, i32)> {
        let mut at = from;
        while at.saturating_add(8) <= to {
            let (size, kind) = box_header(file, at, to)?;
            if &kind == b"tkhd" {
                return header_size(file, at.saturating_add(8), size.saturating_sub(8));
            }
            at = at.saturating_add(size);
        }
        None
    }

    /// Width, height from `tkhd`, swapped for quarter turn. Version 1 has 64-bit times. Matrix:
    /// nine 16.16; quarter turn has zeros where identity has ones.
    fn header_size(file: &mut std::fs::File, at: u64, size: u64) -> Option<(i32, i32)> {
        // Version 1 fields reach 96 bytes, size at end.
        let mut body = [0_u8; 96];
        let wanted = usize::try_from(size.min(96)).ok()?;
        let body = body.get_mut(..wanted)?;
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(body).ok()?;
        // Matrix, then width and height: eleven numbers.
        let (start, stop) = if body.first() == Some(&1) {
            (52, 96)
        } else {
            (40, 84)
        };
        let fields = body.get(start..stop)?;
        let mut numbers = [0_i32; 11];
        for (number, field) in numbers.iter_mut().zip(fields.chunks_exact(4)) {
            *number = i32::from_be_bytes(field.try_into().ok()?);
        }
        let [a, _, _, _, d, _, _, _, _, width, height] = numbers;
        let (width, height) = (width >> 16, height >> 16);
        if width <= 0 || height <= 0 {
            return None;
        }
        if a == 0 && d == 0 {
            Some((height, width))
        } else {
            Some((width, height))
        }
    }
}

/// Reactions for row: core's counted `reactions.reactions`, most first, order kept,
/// per-contact breakdown dropped. Null/absent/empty = none. Emoji unchecked: plain text.
pub(crate) fn reactions_json(message: &serde_json::Value) -> String {
    let Some(list) = message
        .pointer("/reactions/reactions")
        .and_then(serde_json::Value::as_array)
    else {
        return String::new();
    };
    let chips: Vec<serde_json::Value> = list
        .iter()
        .filter_map(|reaction| {
            let emoji = json::str_at(reaction, "emoji");
            if emoji.is_empty() {
                return None;
            }
            Some(serde_json::json!({
                "emoji": emoji,
                // Never 0: listed only if someone sent it.
                "count": json::u32_at(reaction, "count").max(1),
                "self": json::flag(reaction, "isFromSelf"),
            }))
        })
        .collect();
    if chips.is_empty() {
        String::new()
    } else {
        serde_json::Value::Array(chips).to_string()
    }
}

/// Own reaction on a message; empty if none.
fn own_reaction(message: &serde_json::Value) -> String {
    message
        .pointer("/reactions/reactions")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .find(|reaction| json::flag(reaction, "isFromSelf"))
        .map(|reaction| json::str_at(reaction, "emoji").to_owned())
        .unwrap_or_default()
}

/// Local path from picker: Silica `filePath` plain, '%' in it literal; `selectedContent`, `url`
/// give percent-encoded `file://` URLs. Core takes a path.
pub(crate) fn local_path(raw: &str) -> String {
    let Some(path) = raw.strip_prefix("file://") else {
        return raw.to_owned();
    };
    if !path.contains('%') {
        return path.to_owned();
    }
    let mut out = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        // Incomplete escape is literal '%' ("100%.png" is real).
        // `from_str_radix` accepts a sign: check digits.
        let escape = match tail {
            [high, low, after @ ..]
                if byte == b'%' && high.is_ascii_hexdigit() && low.is_ascii_hexdigit() =>
            {
                std::str::from_utf8(&[*high, *low])
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                    .map(|decoded| (decoded, after))
            }
            _ => None,
        };
        if let Some((decoded, after)) = escape {
            out.push(decoded);
            rest = after;
        } else {
            out.push(byte);
            rest = tail;
        }
    }
    // Not UTF-8: keep undecoded string.
    String::from_utf8(out).unwrap_or_else(|_| path.to_owned())
}

/// Name recipient sees; core would use path (gallery: camera serial). Pictures get core's
/// dated name (it recodes them).
fn file_name_of(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::{
        file_name_of, fill_order, gif_dimensions, local_path, opening_page, other_chat,
        own_reaction, place_arrivals, reactions_json, renamed, row_from, video_dimensions, Entry,
        RowDiff, MARGIN,
    };
    use crate::models::MessageListModel;
    use serde_json::json;

    /// ISO media box: size, type, body.
    fn mp4_box(kind: [u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(
            &u32::try_from(body.len() + 8)
                .expect("box size")
                .to_be_bytes(),
        );
        out.extend_from_slice(&kind);
        out.extend_from_slice(body);
        out
    }

    /// `tkhd` body, version 0: size and matrix, identity or quarter turn.
    fn tkhd(width: u32, height: u32, turned: bool) -> Vec<u8> {
        let mut body = vec![0_u8; 40];
        // Version 0, flags, times, etc. all zero.
        let one = 0x0001_0000_u32.to_be_bytes();
        let (a, b, c, d) = if turned {
            ([0; 4], one, (-0x0001_0000_i32).to_be_bytes(), [0; 4])
        } else {
            (one, [0; 4], [0; 4], one)
        };
        for part in [
            a,
            b,
            [0; 4],
            c,
            d,
            [0; 4],
            [0; 4],
            [0; 4],
            0x4000_0000_u32.to_be_bytes(),
        ] {
            body.extend_from_slice(&part);
        }
        body.extend_from_slice(&(width << 16).to_be_bytes());
        body.extend_from_slice(&(height << 16).to_be_bytes());
        body
    }

    #[test]
    fn a_videos_size_is_read_off_its_track_header_turned_as_the_matrix_says() {
        let dir = std::env::temp_dir().join(format!("piirit-mp4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let ftyp = mp4_box(*b"ftyp", b"isom\0\0\0\0isomiso2mp41");
        let mdat = mp4_box(*b"mdat", &[0_u8; 64]);
        let audio = mp4_box(*b"trak", &mp4_box(*b"tkhd", &tkhd(0, 0, false)));

        // Movie header after media, as camera writes: size found.
        let landscape = mp4_box(
            *b"moov",
            &[
                audio.clone(),
                mp4_box(*b"trak", &mp4_box(*b"tkhd", &tkhd(1920, 1080, false))),
            ]
            .concat(),
        );
        let plain = dir.join("landscape.mp4");
        std::fs::write(&plain, [ftyp.clone(), mdat.clone(), landscape].concat()).expect("write");
        assert_eq!(
            video_dimensions(&plain.to_string_lossy()),
            Some((1920, 1080))
        );

        // Upright: stored sideways, turn in matrix.
        let upright = mp4_box(
            *b"moov",
            &mp4_box(*b"trak", &mp4_box(*b"tkhd", &tkhd(1920, 1080, true))),
        );
        let turned = dir.join("upright.mp4");
        std::fs::write(&turned, [ftyp.clone(), upright, mdat].concat()).expect("write");
        assert_eq!(
            video_dimensions(&turned.to_string_lossy()),
            Some((1080, 1920))
        );

        // Media box with 64-bit size: stepped over like any other.
        let mut large = Vec::new();
        large.extend_from_slice(&1_u32.to_be_bytes());
        large.extend_from_slice(b"mdat");
        large.extend_from_slice(&(16_u64 + 64).to_be_bytes());
        large.extend_from_slice(&[0_u8; 64]);
        let big = dir.join("large.mp4");
        std::fs::write(
            &big,
            [
                ftyp.clone(),
                large,
                mp4_box(
                    *b"moov",
                    &mp4_box(*b"trak", &mp4_box(*b"tkhd", &tkhd(640, 480, false))),
                ),
            ]
            .concat(),
        )
        .expect("write");
        assert_eq!(video_dimensions(&big.to_string_lossy()), Some((640, 480)));

        // Not there, not a movie, no video track: nothing, no guess.
        let gif = dir.join("clip.gif");
        std::fs::write(&gif, b"GIF89a\x2c\x01\x02\x00rest").expect("write");
        assert_eq!(video_dimensions(&gif.to_string_lossy()), None);
        let sound = dir.join("sound.mp4");
        std::fs::write(&sound, [ftyp, mp4_box(*b"moov", &audio)].concat()).expect("write");
        assert_eq!(video_dimensions(&sound.to_string_lossy()), None);
        assert_eq!(
            video_dimensions(&dir.join("missing.mp4").to_string_lossy()),
            None
        );
        assert_eq!(video_dimensions(""), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_box_whose_size_wraps_past_the_end_ends_the_walk() {
        // 64-bit size wrapping to 0 walked back forever (release), overflowed (debug).
        let dir = std::env::temp_dir().join(format!("piirit-mp4-wrap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let ftyp = mp4_box(*b"ftyp", b"isom\0\0\0\0isomiso2mp41");
        let at = u64::try_from(ftyp.len()).expect("ftyp size");
        let mut wraps = Vec::new();
        wraps.extend_from_slice(&1_u32.to_be_bytes());
        wraps.extend_from_slice(b"free");
        wraps.extend_from_slice(&0_u64.wrapping_sub(at).to_be_bytes());
        let path = dir.join("wraps.mp4");
        std::fs::write(&path, [ftyp, wraps].concat()).expect("write");
        assert_eq!(video_dimensions(&path.to_string_lossy()), None);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_gifs_size_is_read_off_its_header_and_nothing_elses_is() {
        let dir = std::env::temp_dir().join(format!("piirit-gif-dims-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        // 300 wide, 2 high (little-endian).
        let gif = dir.join("wide.gif");
        std::fs::write(&gif, b"GIF89a\x2c\x01\x02\x00\x00\x00\x00;").expect("write gif");
        let png = dir.join("dot.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR").expect("write png");
        let short = dir.join("short.gif");
        std::fs::write(&short, b"GIF8").expect("write short");

        assert_eq!(gif_dimensions(&gif.to_string_lossy()), Some((300, 2)));
        assert_eq!(gif_dimensions(&png.to_string_lossy()), None);
        assert_eq!(gif_dimensions(&short.to_string_lossy()), None);
        assert_eq!(gif_dimensions(""), None);
        assert_eq!(
            gif_dimensions(&dir.join("missing.gif").to_string_lossy()),
            None
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_rename_leaves_quotes_of_a_namesake_alone() {
        let row = |id: u32, sender: u32, quoted: u32| {
            row_from(
                id,
                &json!({"fromId": sender, "sender": {"displayName": "Anna"},
                    "quote": {"kind": "WithMessage", "messageId": quoted,
                              "authorDisplayName": "Anna"}}),
            )
        };
        // 1 by 10, 2 by 11, who quotes 1, 2, then one not loaded.
        let rows = [row(1, 10, 2), row(2, 11, 1), row(3, 11, 2), row(4, 11, 99)];
        let rows: Vec<_> = rows.iter().collect();
        let (changed, unsure) = renamed(&rows, 10, None, &"Anna Work".into());
        assert_eq!(unsure, [4]);
        let changed: Vec<_> = changed
            .into_iter()
            .map(|(index, row)| {
                (
                    index,
                    row.sender_name.to_string(),
                    row.quote_author.to_string(),
                )
            })
            .collect();
        assert_eq!(
            changed,
            [
                (0, "Anna Work".to_owned(), "Anna".to_owned()),
                (1, "Anna".to_owned(), "Anna Work".to_owned()),
            ]
        );
    }

    #[test]
    fn a_rename_asks_for_quotes_of_someone_with_no_message_here() {
        let row = |id: u32, author: &str| {
            row_from(
                id,
                &json!({"fromId": 11, "sender": {"displayName": "Bob"},
                    "quote": {"kind": "WithMessage", "messageId": 99,
                              "authorDisplayName": author}}),
            )
        };
        let rows = [row(1, "Anna"), row(2, "Bea"), row(3, "Anna Work")];
        let rows: Vec<_> = rows.iter().collect();
        let asked = |before: Option<&str>| {
            let before = before.map(Into::into);
            let (changed, unsure) = renamed(&rows, 10, before.as_ref(), &"Anna Work".into());
            assert!(changed.is_empty());
            unsure
        };
        assert_eq!(asked(Some("Anna")), [1]);
        assert_eq!(asked(None), [1, 2], "old name not known");
        // Core says the contact changed for every message they write.
        assert!(
            asked(Some("Anna Work")).is_empty(),
            "asked without a rename"
        );
        // Bob's own rows tell his name.
        let (_, unsure) = renamed(&rows, 11, None, &"Bob".into());
        assert!(unsure.is_empty(), "asked without a rename");
    }

    #[test]
    fn an_outsider_is_marked_in_quotes_too_and_kept_through_a_rename() {
        let row = row_from(
            5,
            &json!({"fromId": 10, "sender": {"displayName": "Bob"}, "overrideSenderName": "Bob",
                "quote": {"kind": "WithMessage", "messageId": 4, "authorDisplayName": "Bob",
                          "overrideSenderName": "Bob"}}),
        );
        assert_eq!(row.sender_name.to_string(), "~Bob");
        assert_eq!(row.quote_author.to_string(), "~Bob");
        let (changed, unsure) = renamed(&[&row], 10, Some(&"Bob".into()), &"Robert".into());
        assert!(changed.is_empty() && unsure.is_empty());
    }

    #[test]
    fn the_notice_a_chat_opens_with_stands_under_no_day() {
        // As core stores "Messages are end-to-end encrypted.".
        let notice = json!({"timestamp": 1_700_000_000, "sortTimestamp": 0});
        assert_eq!(row_from(5, &notice).day_number, 0);
    }

    #[test]
    fn a_quote_knows_its_message_only_while_core_has_it() {
        // Core 2.65 shapes: `WithMessage` while original loads, `JustText` once deleted.
        let with_message = json!({
            "text": "re",
            "quote": {"kind": "WithMessage", "messageId": 42, "chatId": 7,
                      "text": "first", "authorDisplayName": "Ada"},
        });
        let just_text = json!({"text": "re", "quote": {"kind": "JustText", "text": "first"}});
        let unquoted = json!({"text": "re", "quote": null});
        assert_eq!(row_from(5, &with_message).quote_message_id, 42);
        assert_eq!(row_from(5, &just_text).quote_message_id, 0);
        assert_eq!(row_from(5, &unquoted).quote_message_id, 0);
        assert!(!row_from(5, &with_message).quote_is_voice);
        let voice = json!({
            "text": "re",
            "quote": {"kind": "WithMessage", "messageId": 42, "chatId": 7, "viewType": "Voice",
                      "text": "🎤 Voice message", "authorDisplayName": "Ada"},
        });
        assert!(row_from(5, &voice).quote_is_voice);
    }

    #[test]
    fn only_another_real_chat_is_elsewhere() {
        assert_eq!(other_chat(&json!({"chatId": 2}), 1), Some(2));
        // Here after all: row deleted since.
        assert_eq!(other_chat(&json!({"chatId": 1}), 1), None);
        // No chat said: nowhere to go.
        assert_eq!(other_chat(&json!({"chatId": 0}), 1), None);
        assert_eq!(other_chat(&json!({}), 1), None);
    }

    #[test]
    fn reactions_keep_the_cores_order_and_say_which_is_ours() {
        let message = json!({
            "reactions": {
                "reactions": [
                    {"emoji": "👍", "count": 2, "isFromSelf": false},
                    {"emoji": "❤️", "count": 1, "isFromSelf": true},
                ],
                "reactionsByContact": {"1": ["❤️"], "10": ["👍"], "11": ["👍"]},
            }
        });
        assert_eq!(
            reactions_json(&message),
            r#"[{"count":2,"emoji":"👍","self":false},{"count":1,"emoji":"❤️","self":true}]"#
        );
        assert_eq!(own_reaction(&message), "❤️");
    }

    #[test]
    fn no_reactions_read_as_nothing_however_the_core_says_it() {
        for message in [
            json!({}),
            json!({"reactions": null}),
            json!({"reactions": {"reactions": [], "reactionsByContact": {}}}),
            // Reaction with no emoji: nothing to draw.
            json!({"reactions": {"reactions": [{"emoji": "", "count": 1}]}}),
        ] {
            assert_eq!(reactions_json(&message), "", "{message}");
            assert_eq!(own_reaction(&message), "", "{message}");
        }
        // A missing count is still one person's reaction.
        let counted = json!({"reactions": {"reactions": [{"emoji": "🙏"}]}});
        assert_eq!(
            reactions_json(&counted),
            r#"[{"count":1,"emoji":"🙏","self":false}]"#
        );
    }

    #[test]
    fn a_picked_path_survives_whichever_way_it_arrives() {
        assert_eq!(local_path("/home/user/a.png"), "/home/user/a.png");
        assert_eq!(local_path("file:///home/user/a.png"), "/home/user/a.png");
        assert_eq!(
            local_path("file:///home/user/holiday%20photo.png"),
            "/home/user/holiday photo.png"
        );
        // Multi-byte chars are percent-encoded per byte.
        assert_eq!(
            local_path("file:///home/user/caf%C3%A9.png"),
            "/home/user/café.png"
        );
    }

    #[test]
    fn a_literal_percent_is_not_an_escape() {
        let url = |name: &str| local_path(&format!("file:///home/user/{name}"));
        assert_eq!(url("100%.png"), "/home/user/100%.png");
        assert_eq!(url("%zz.png"), "/home/user/%zz.png");
        // Truncated at end: nothing to decode.
        assert_eq!(url("x%2"), "/home/user/x%2");
        // Sign would decode to 0x0a with from_str_radix.
        assert_eq!(url("%+a.png"), "/home/user/%+a.png");
    }

    /// #465: "a b.jpg" beside "a%20b.jpg" went out in its place.
    #[test]
    fn a_percent_escape_in_a_plain_path_is_literal() {
        assert_eq!(local_path("/home/user/a%20b.jpg"), "/home/user/a%20b.jpg");
        assert_eq!(
            local_path("file:///home/user/a%2520b.jpg"),
            "/home/user/a%20b.jpg"
        );
    }

    #[test]
    fn the_name_is_the_last_component() {
        assert_eq!(file_name_of("/home/user/a.png"), "a.png");
        assert_eq!(file_name_of("a.png"), "a.png");
        assert_eq!(file_name_of("/home/user/"), "user");
        assert_eq!(file_name_of(""), "");
    }

    #[test]
    fn a_row_diff_tells_arrivals_and_departures_from_a_reorder() {
        assert!(matches!(
            RowDiff::between(&[1, 2, 3], &[1, 2, 3]),
            RowDiff::Same
        ));
        // One gone from front, two arrived at end: both in place.
        match RowDiff::between(&[1, 2, 3], &[2, 3, 4, 5]) {
            RowDiff::Changed { gone, arrived } => {
                assert_eq!(gone, vec![0]);
                assert_eq!(arrived, vec![4, 5]);
            }
            _ => panic!("gone and arrived should be a change"),
        }
        // Same ids, other order: nothing in place.
        assert!(matches!(
            RowDiff::between(&[1, 2, 3], &[2, 1, 3]),
            RowDiff::Reordered
        ));
    }

    #[test]
    fn a_message_sorted_into_the_middle_is_an_arrival_not_a_reorder() {
        // Late message before last: still chat order, so arrival.
        match RowDiff::between(&[1, 2, 3], &[1, 2, 7, 3]) {
            RowDiff::Changed { gone, arrived } => {
                assert_eq!(gone, Vec::<usize>::new());
                assert_eq!(arrived, vec![7]);
            }
            _ => panic!("a message sorted into the middle should be an arrival"),
        }
        // Arrived in chat order, wherever they landed.
        match RowDiff::between(&[2, 4], &[1, 2, 3, 4, 5]) {
            RowDiff::Changed { gone, arrived } => {
                assert_eq!(gone, Vec::<usize>::new());
                assert_eq!(arrived, vec![1, 3, 5]);
            }
            _ => panic!("arrivals around the held rows should be a change"),
        }
    }

    #[test]
    fn a_row_newer_than_the_list_is_not_gone() {
        // Send reply landed before list was read.
        assert!(matches!(
            RowDiff::between(&[1, 2, 3, 9], &[1, 2, 3]),
            RowDiff::Same
        ));
        // Kept while what list knows is taken in.
        match RowDiff::between(&[1, 2, 3, 9], &[2, 3, 7]) {
            RowDiff::Changed { gone, arrived } => {
                assert_eq!(gone, vec![0]);
                assert_eq!(arrived, vec![7]);
            }
            _ => panic!("a departure beside a newer row should be a change"),
        }
        // Only past the whole list: a row it lacks is gone.
        match RowDiff::between(&[1, 2, 3, 9], &[1, 3, 10]) {
            RowDiff::Changed { gone, arrived } => {
                assert_eq!(gone, vec![1, 3]);
                assert_eq!(arrived, vec![10]);
            }
            _ => panic!("a deletion under a newer list should be a change"),
        }
    }

    #[test]
    fn arrivals_only_at_the_end_are_an_extension() {
        // Common case, answered without sets.
        match RowDiff::between(&[1, 2, 3], &[1, 2, 3, 4, 5]) {
            RowDiff::Extended { arrived } => assert_eq!(arrived, vec![4, 5]),
            _ => panic!("arrivals at the end should be an extension"),
        }
        // From no rows.
        match RowDiff::between(&[], &[1, 2]) {
            RowDiff::Extended { arrived } => assert_eq!(arrived, vec![1, 2]),
            _ => panic!("arrivals into no rows should be an extension"),
        }
        // Not with a departure, nor an arrival not at end.
        assert!(matches!(
            RowDiff::between(&[1, 2, 3], &[2, 3, 4]),
            RowDiff::Changed { .. }
        ));
        assert!(matches!(
            RowDiff::between(&[1, 2, 3], &[1, 2, 7, 3, 8]),
            RowDiff::Changed { .. }
        ));
        // Nor past a newer row: it keeps its place; arrival goes before.
        match RowDiff::between(&[1, 2, 3, 9], &[1, 2, 3, 4]) {
            RowDiff::Changed { gone, arrived } => {
                assert_eq!(gone, Vec::<usize>::new());
                assert_eq!(arrived, vec![4]);
            }
            _ => panic!("an arrival before a newer row should be a change"),
        }
        // Nothing is still nothing.
        assert!(matches!(RowDiff::between(&[], &[]), RowDiff::Same));
    }

    fn entries(ids: &[u32]) -> Vec<Entry> {
        ids.iter()
            .map(|id| Entry {
                message_id: *id,
                day_number: 19_000 + i64::from(*id),
            })
            .collect()
    }

    fn rows_of(ids: &[u32]) -> MessageListModel {
        entries(ids).into_iter().map(super::placeholder).collect()
    }

    fn ids_in(rows: &MessageListModel) -> Vec<u32> {
        rows.iter().map(|row| row.message_id).collect()
    }

    #[test]
    fn arrivals_are_placed_where_the_chat_has_them() {
        // At end, as most are.
        let mut rows = rows_of(&[1, 2, 3]);
        place_arrivals(&mut rows, &entries(&[1, 2, 3, 4, 5]), &[4, 5]);
        assert_eq!(ids_in(&rows), vec![1, 2, 3, 4, 5]);

        // In middle, as late ones are; under its day from start.
        let mut rows = rows_of(&[1, 2, 3]);
        place_arrivals(&mut rows, &entries(&[1, 2, 7, 3]), &[7]);
        assert_eq!(ids_in(&rows), vec![1, 2, 7, 3]);
        assert_eq!(rows[2].day_number, 19_007);
        assert!(!rows[2].loaded);

        // Front, around, and after taken-out.
        let mut rows = rows_of(&[2, 4]);
        place_arrivals(&mut rows, &entries(&[1, 2, 3, 4, 5]), &[1, 3, 5]);
        assert_eq!(ids_in(&rows), vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn a_row_newer_than_the_list_keeps_its_place() {
        // 9: a send the list lacks yet; arrival goes after entry before it.
        let mut rows = rows_of(&[1, 2, 3, 9]);
        place_arrivals(&mut rows, &entries(&[1, 2, 3, 7, 8]), &[7, 8]);
        assert_eq!(ids_in(&rows), vec![1, 2, 3, 7, 8, 9]);

        // Mid-list row stays when an older in-flight list lands after.
        let mut rows = rows_of(&[1, 2, 9, 3]);
        place_arrivals(&mut rows, &entries(&[1, 2, 3, 4]), &[4]);
        assert_eq!(ids_in(&rows), vec![1, 2, 9, 3, 4]);
    }

    #[test]
    fn the_screen_is_filled_before_the_margin_and_the_margin_nearest_first() {
        // Window with a whole margin either side.
        let (first, last, count) = (2 * MARGIN, 2 * MARGIN + 4, 5 * MARGIN);
        let order = fill_order(first, last, count);
        assert_eq!(&order[..5], &[first, first + 1, first + 2, first + 3, last]);
        assert_eq!(&order[5..9], &[last + 1, first - 1, last + 2, first - 2]);
        assert_eq!(order.len(), 5 + 2 * MARGIN);
        assert_eq!(order.iter().max(), Some(&(last + MARGIN)));
        assert_eq!(order.iter().min(), Some(&(first - MARGIN)));

        // Against either end, margin is only what's there.
        let top = fill_order(0, 4, count);
        assert_eq!(&top[..6], &[0, 1, 2, 3, 4, 5]);
        assert_eq!(top.len(), 5 + MARGIN);
        let bottom = fill_order(count - 5, count - 1, count);
        assert_eq!(
            &bottom[..6],
            &[
                count - 5,
                count - 4,
                count - 3,
                count - 2,
                count - 1,
                count - 6
            ]
        );
        assert_eq!(bottom.len(), 5 + MARGIN);

        // View past end, no rows.
        assert_eq!(fill_order(count + 20, count + 30, count)[0], count - 1);
        assert_eq!(fill_order(0, 0, 0), Vec::<usize>::new());
        assert_eq!(fill_order(5, 2, count), Vec::<usize>::new());
    }

    #[test]
    fn a_chat_opens_with_a_screenful_at_newest_or_around_the_hit() {
        let chat: Vec<Entry> = (1..=3000)
            .map(|message_id| Entry {
                message_id,
                day_number: 0,
            })
            .collect();
        let ids = |page: &[Entry]| {
            page.iter()
                .map(|entry| entry.message_id)
                .collect::<Vec<_>>()
        };

        // Newest twenty: over a phone screen, not fifty (core builds each, ~3 ms on phone).
        assert_eq!(
            ids(opening_page(&chat, 0)),
            (2981..=3000).collect::<Vec<_>>()
        );
        // Not in chat: newest too.
        assert_eq!(
            ids(opening_page(&chat, 9999)),
            (2981..=3000).collect::<Vec<_>>()
        );
        // Search hit: ten above, hit, nine below.
        assert_eq!(
            ids(opening_page(&chat, 1500)),
            (1490..=1509).collect::<Vec<_>>()
        );
        // Near either end: what's there.
        assert_eq!(ids(opening_page(&chat, 3)), (1..=20).collect::<Vec<_>>());
        assert_eq!(
            ids(opening_page(&chat, 2999)),
            (2989..=3000).collect::<Vec<_>>()
        );
        assert_eq!(
            ids(opening_page(&chat[..5], 0)),
            (1..=5).collect::<Vec<_>>()
        );
    }
}
