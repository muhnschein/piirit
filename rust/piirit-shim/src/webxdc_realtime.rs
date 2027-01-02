//! Realtime channel of an open webxdc app (`joinRealtimeChannel`): data between phones that have
//! the app open right now, kept nowhere. Core connects them; app's way there is `webxdc_host.rs`.
//!
//! Out: app's POST, then core. In: core event, [`deliver`] on event loop (never Qt thread: a game
//! sends many a second), [`Inbox`], app's long poll.
//!
//! App picks neither peers nor relay: core does, members of the message's chat only. Peers learn
//! this phone's internet address, as in other clients: none before reader accepted the chat.

use std::collections::{BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use deltachat_jsonrpc::{log_line, CoreEvent, RpcClient, RpcError};
use tokio::runtime::Handle;
use tokio::sync::{Notify, OwnedMutexGuard, RwLock};

use crate::core::client;
use crate::json;
use crate::runtime::Working;

/// Largest piece app may send, bytes: specification's. Core's 128 KiB holds its own additions too.
pub(crate) const MAX_DATA: usize = 128_000;

/// Data kept for an app that has not collected it, bytes; then oldest goes (none is promised).
const MAX_WAITING: usize = 4 * 1024 * 1024;

/// Counted for each piece beside its bytes: empty ones take room too.
const PIECE_COST: usize = 64;

/// Bands of `get_connectivity`: fetching messages, connected and idle.
const WORKING: u32 = 3000;
const IDLE: u32 = 4000;

/// Max wait for data before empty answer: quiet channel's ask rate. As `webxdc_host.rs` updates.
const DATA_WAIT: Duration = Duration::from_secs(20);

/// What others sent, waiting for app to ask.
#[derive(Default)]
struct Inbox {
    data: VecDeque<Vec<u8>>,
    /// [`Self::cost`] of all in `data`.
    size: usize,
    /// Moves with each join and leave: older ask must not take newer stay's data.
    stay: u64,
}

impl Inbox {
    fn cost(piece: &[u8]) -> usize {
        piece.len().saturating_add(PIECE_COST)
    }

    /// Keep `piece`, oldest dropped for room.
    fn push(&mut self, piece: Vec<u8>) {
        self.size = self.size.saturating_add(Self::cost(&piece));
        self.data.push_back(piece);
        while self.size > MAX_WAITING {
            let Some(oldest) = self.data.pop_front() else {
                break;
            };
            self.size = self.size.saturating_sub(Self::cost(&oldest));
        }
    }

    fn take(&mut self) -> Vec<Vec<u8>> {
        self.size = 0;
        self.data.drain(..).collect()
    }

    fn restart(&mut self) {
        self.take();
        self.stay = self.stay.wrapping_add(1);
    }
}

/// Core told to join, not to leave; its client, as a replacement after crash is in no channel.
/// Lock held across core's calls: core wants leave after last send. One per app, not per page:
/// closed page's leave must come before next page's join.
type InCore = Arc<tokio::sync::Mutex<Weak<RpcClient>>>;

/// One running app's channel.
pub(crate) struct Channel {
    runtime: Handle,
    account_id: u32,
    message_id: u32,
    /// Chat is no contact request.
    accepted: bool,
    /// App joined, not left. Moves under `core`'s lock.
    joined: AtomicBool,
    core: InCore,
    inbox: Mutex<Inbox>,
    /// Woken on data, join, leave, close.
    changed: Notify,
    /// App closed.
    closed: AtomicBool,
}

/// How a send went.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    /// Gone out, or to nobody: channel promises neither.
    Done,
    /// App is not in channel.
    NotIn,
    /// Core refused.
    Refused,
}

impl Channel {
    /// Channel of app `message_id`, not joined; [`deliver`] finds it. Call on runtime.
    pub(crate) fn new(account_id: u32, message_id: u32, accepted: bool) -> Arc<Self> {
        let mut open = open();
        open.retain(|known| known.strong_count() > 0);
        let core = open
            .iter()
            .filter_map(Weak::upgrade)
            .find(|known| known.is_of(account_id, message_id))
            .map(|known| Arc::clone(&known.core))
            .unwrap_or_default();
        let channel = Arc::new(Self {
            runtime: Handle::current(),
            account_id,
            message_id,
            accepted,
            joined: AtomicBool::new(false),
            core,
            inbox: Mutex::default(),
            changed: Notify::new(),
            closed: AtomicBool::new(false),
        });
        open.push(Arc::downgrade(&channel));
        drop(open);
        channel
    }

    fn is_of(&self, account_id: u32, message_id: u32) -> bool {
        self.account_id == account_id && self.message_id == message_id
    }

    fn inbox(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn restart(&self) {
        self.inbox().restart();
        self.changed.notify_waiters();
    }

    /// App joins. Answered before core is done: its advertisement waits for an address, for as
    /// long as there is no network. Sends and leave queue behind it.
    pub(crate) async fn join(self: &Arc<Self>) {
        let mut core = self.enter().await;
        let this = Arc::clone(self);
        let working = Working::new();
        self.runtime.spawn(async move {
            // Again too: page loaded anew joins without leave, others get told.
            this.settle(&mut core, true).await;
            drop(core);
            drop(working);
        });
    }

    /// App is in; lock kept for core's call.
    async fn enter(&self) -> OwnedMutexGuard<Weak<RpcClient>> {
        let core = Arc::clone(&self.core).lock_owned().await;
        self.joined.store(true, Ordering::SeqCst);
        self.restart();
        core
    }

    /// One piece from app to whoever is in.
    pub(crate) async fn send(&self, data: &[u8]) -> Sent {
        let core = self.core.lock().await;
        if !self.joined.load(Ordering::SeqCst) {
            return Sent::NotIn;
        }
        // Core joins by itself on send: out means no call.
        let inside = client().filter(|rpc| core.ptr_eq(&Arc::downgrade(rpc)));
        let Some(rpc) = inside.filter(|_| !self.closed.load(Ordering::SeqCst)) else {
            return Sent::Done;
        };
        let app = (self.account_id, self.message_id, data);
        let sent = rpc
            .call::<_, serde_json::Value>("send_webxdc_realtime_data", app)
            .await;
        drop(core);
        sent.map_or(Sent::Refused, |_| Sent::Done)
    }

    /// App leaves.
    pub(crate) async fn leave(&self) {
        let mut core = self.core.lock().await;
        self.joined.store(false, Ordering::SeqCst);
        self.restart();
        self.settle(&mut core, false).await;
        drop(core);
    }

    /// This page would have core in.
    fn wanted(&self) -> bool {
        self.accepted && self.joined.load(Ordering::SeqCst) && !self.closed.load(Ordering::SeqCst)
    }

    /// Core in or out, as app's pages, chat, network and screen have it now. `anew`: told to join
    /// though in.
    async fn settle(&self, core: &mut Weak<RpcClient>, anew: bool) {
        let io = IO.read().await;
        let Some(rpc) = client() else { return };
        let this_core = Arc::downgrade(&rpc);
        let wanted = !PAUSED.load(Ordering::SeqCst)
            && !AWAY.load(Ordering::SeqCst)
            && channels()
                .iter()
                .any(|page| page.is_of(self.account_id, self.message_id) && page.wanted());
        if wanted == core.ptr_eq(&this_core) && !(wanted && anew) {
            return;
        }
        // Before the call: a failed join may have joined, and is owed a leave.
        *core = if wanted { this_core } else { Weak::new() };
        let app = (self.account_id, self.message_id);
        let (method, done) = if wanted {
            live().insert(self.account_id);
            // Untimed: core stays busy with it past any timeout, and IO stop must wait.
            let method = "send_webxdc_realtime_advertisement";
            let call = rpc.call_untimed::<_, serde_json::Value>(method, app);
            (method, call.await)
        } else {
            let method = "leave_webxdc_realtime";
            (method, rpc.call(method, app).await)
        };
        drop(io);
        if let Err(err) = done {
            log_line!("piirit: webxdc: {method}: {err}");
        }
    }

    /// [`Self::settle`], after whatever holds the lock.
    async fn settle_now(&self) {
        let mut core = self.core.lock().await;
        self.settle(&mut core, false).await;
        drop(core);
    }

    /// App closed: waiting ask answers, core leaves.
    pub(crate) fn close(self: &Arc<Self>) {
        self.closed.store(true, Ordering::SeqCst);
        self.changed.notify_waiters();
        let this = Arc::clone(self);
        let working = Working::new();
        self.runtime.spawn(async move {
            this.settle_now().await;
            drop(working);
        });
    }

    /// What arrived since last ask, or wait for some. Empty after [`DATA_WAIT`], or once stay it
    /// asked for is over; `None`: app closed.
    pub(crate) async fn receive(&self) -> Option<Vec<Vec<u8>>> {
        let now = tokio::time::Instant::now();
        let deadline = now.checked_add(DATA_WAIT).unwrap_or(now);
        let asked = self.inbox().stay;
        loop {
            // Listen before look: data landing between still wakes.
            let changed = self.changed.notified();
            let mut changed = std::pin::pin!(changed);
            changed.as_mut().enable();
            if self.closed.load(Ordering::SeqCst) {
                return None;
            }
            {
                let mut inbox = self.inbox();
                if inbox.stay != asked {
                    return Some(Vec::new());
                }
                if !inbox.data.is_empty() {
                    return Some(inbox.take());
                }
            }
            if tokio::time::timeout_at(deadline, changed).await.is_err() {
                return Some(Vec::new());
            }
        }
    }

    /// Data of no stay (sent before join, after leave) is dropped with next [`Inbox::restart`].
    fn arrived(&self, piece: Vec<u8>) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        self.inbox().push(piece);
        self.changed.notify_waiters();
    }
}

/// Channels of running apps. Weak: host's end is theirs.
static OPEN: Mutex<Vec<Weak<Channel>>> = Mutex::new(Vec::new());

fn open() -> MutexGuard<'static, Vec<Weak<Channel>>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn channels() -> Vec<Arc<Channel>> {
    open().iter().filter_map(Weak::upgrade).collect()
}

/// IO stopped for no network, see [`set_paused`].
static PAUSED: AtomicBool = AtomicBool::new(false);

/// Piirit off screen for good while, see [`set_away`].
static AWAY: AtomicBool = AtomicBool::new(false);

/// Accounts core keeps live endpoint open for: left channels or not, it talks to relay every few
/// seconds till account's IO stops.
static LIVE: Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());

fn live() -> MutexGuard<'static, BTreeSet<u32>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Join and leave read, IO stop writes: core's stop waits for a running advertisement, for all
/// accounts with every other call behind it.
static IO: RwLock<()> = RwLock::const_new(());

/// All accounts' IO is to stop ([`stop_io`]), or started again ([`settle_all`] after).
pub(crate) fn set_paused(paused: bool) {
    PAUSED.store(paused, Ordering::SeqCst);
}

/// Piirit off screen for good while ([`rest`]), or back ([`settle_all`]).
pub(crate) fn set_away(away: bool) {
    AWAY.store(away, Ordering::SeqCst);
}

/// Each running app's channel left or joined, as [`set_paused`] and [`set_away`] last said.
pub(crate) async fn settle_all() {
    for channel in channels() {
        channel.settle_now().await;
    }
}

/// All accounts' IO stops, channels left before: core drops them with no word. Not if
/// [`set_paused`] was taken back meanwhile.
pub(crate) async fn stop_io(rpc: &RpcClient) -> Result<(), RpcError> {
    settle_all().await;
    let io = IO.write().await;
    if !PAUSED.load(Ordering::SeqCst) {
        return Ok(());
    }
    live().clear();
    let stopped = rpc.call_unit::<()>("stop_io_for_all_accounts").await;
    drop(io);
    stopped
}

/// Core's connection moved.
static CONNECTIVITY: Notify = Notify::const_new();

/// Channels left and live endpoints closed: IO of their accounts stops, starts at once (messages
/// go on arriving). Not if Piirit is back meanwhile, or IO is to stay stopped.
///
/// Nor while core takes in messages: stop cuts it off anywhere, message stored with no word of
/// it, web app's update lost. (Large attachments come while it says idle: begun anew.)
pub(crate) async fn rest(rpc: &RpcClient) {
    settle_all().await;
    let accounts = live().clone();
    for account_id in accounts {
        loop {
            // Listen before look, as in `receive`.
            let changed = CONNECTIVITY.notified();
            let mut changed = std::pin::pin!(changed);
            changed.as_mut().enable();
            let io = IO.write().await;
            let band = rpc.call::<_, u32>("get_connectivity", (account_id,)).await;
            // Last thing before restart: may have changed while core answered.
            if !AWAY.load(Ordering::SeqCst) || PAUSED.load(Ordering::SeqCst) {
                return;
            }
            // No answer (profile deleted): not to hold up the others.
            if !(WORKING..IDLE).contains(&band.unwrap_or(IDLE)) {
                restart_io(rpc, account_id).await;
                break;
            }
            drop(io);
            changed.await;
        }
    }
}

/// Once per stay in background: core opens no endpoint till an app joins.
async fn restart_io(rpc: &RpcClient, account_id: u32) {
    if !live().remove(&account_id) {
        return;
    }
    // Start whatever stop said: account without IO gets no message.
    for method in ["stop_io", "start_io"] {
        if let Err(err) = rpc.call::<_, ()>(method, (account_id,)).await {
            log_line!("piirit: webxdc: {method}: {err}");
        }
    }
}

/// Core event to the app it is for, if realtime data; to [`rest`] if of connection; any other
/// untouched.
pub(crate) fn deliver(event: &CoreEvent) {
    match json::str_at(&event.event, "kind") {
        "WebxdcRealtimeData" => {}
        "ConnectivityChanged" => return CONNECTIVITY.notify_waiters(),
        _ => return,
    }
    let message_id = json::u32_opt(&event.event, "msgId");
    // List of numbers; one that is no byte: not core's, dropped whole.
    let piece = event
        .event
        .get("data")
        .and_then(serde_json::Value::as_array)
        .and_then(|data| {
            data.iter()
                .map(|byte| byte.as_u64().and_then(|byte| u8::try_from(byte).ok()))
                .collect::<Option<Vec<u8>>>()
        });
    let Some(piece) = piece else {
        return;
    };
    for channel in channels() {
        if Some(channel.message_id) == message_id && channel.account_id == event.context_id {
            channel.arrived(piece.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Inbox, MAX_WAITING, PIECE_COST};

    #[test]
    fn an_app_that_stopped_asking_loses_the_oldest_data_first() {
        let mut inbox = Inbox::default();
        let half = MAX_WAITING / 2 - PIECE_COST;
        for mark in 1..=3_u8 {
            inbox.push(vec![mark; half]);
        }
        assert_eq!(inbox.size, MAX_WAITING);
        let kept: Vec<u8> = inbox
            .take()
            .iter()
            .filter_map(|piece| piece.first().copied())
            .collect();
        assert_eq!(kept, [2, 3]);
        assert_eq!(inbox.size, 0);
    }

    #[test]
    fn empty_pieces_take_room_too() {
        let mut inbox = Inbox::default();
        let most = MAX_WAITING / PIECE_COST;
        for _ in 0..=most {
            inbox.push(Vec::new());
        }
        assert_eq!(inbox.take().len(), most);
    }

    #[test]
    fn a_new_stay_starts_empty() {
        let mut inbox = Inbox::default();
        inbox.push(vec![1]);
        let before = inbox.stay;
        inbox.restart();
        assert_eq!(inbox.take(), Vec::<Vec<u8>>::new());
        assert_ne!(inbox.stay, before);
    }
}
