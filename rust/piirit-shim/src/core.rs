use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use deltachat_jsonrpc::{log_line, spawn_event_loop, CoreEvent, RpcClient};
use qmetaobject::*;

use crate::json;
use crate::models::{AccountItem, AccountListModel};
use crate::runtime::{CoreRuntime, Working};
use crate::signup::{self, Attempts, Outcome, Source, Taken, Transport};

/// Live server connection, shared by per-chat models. One per process, unenforced: `start` guard
/// is per object; second instance would spawn second server and take this over.
static CONNECTION: Mutex<Option<(Arc<RpcClient>, CoreRuntime)>> = Mutex::new(None);

/// Transport and runtime, once [`DeltaChatCore::start`] done.
pub(crate) fn connection() -> Option<(Arc<RpcClient>, CoreRuntime)> {
    CONNECTION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// Client of core as it is now. Asked anew for each call by what outlives one core: replacement
/// after crash has its own.
pub(crate) fn client() -> Option<Arc<RpcClient>> {
    connection().map(|(rpc, _)| rpc)
}

/// Those of `kept` (account, message) whose message or account is gone. Core unsure (error): not
/// among them.
pub(crate) async fn gone_messages(rpc: &RpcClient, kept: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let Ok(accounts) = rpc.call_unit::<Vec<u32>>("get_all_account_ids").await else {
        return Vec::new();
    };
    let mut messages: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (account, message) in kept {
        messages.entry(*account).or_default().push(*message);
    }
    let mut gone = Vec::new();
    for (account, messages) in messages {
        // Per call, as transcripts sweep (`transcripts/hub.rs`).
        for some in messages.chunks(500) {
            let existing = if accounts.contains(&account) {
                match rpc
                    .call::<_, Vec<u32>>("get_existing_msg_ids", (account, some))
                    .await
                {
                    Ok(existing) => existing,
                    Err(_) => continue,
                }
            } else {
                Vec::new()
            };
            gone.extend(
                some.iter()
                    .filter(|message| !existing.contains(message))
                    .map(|message| (account, *message)),
            );
        }
    }
    gone
}

/// Server being spawned: no connection yet, but answers coming. See [`core_settled`].
static SPAWNING: AtomicBool = AtomicBool::new(false);

/// Silence after last answer that counts as settled: covers answer's hop to Qt thread and event
/// that triggers another read.
const SETTLED_QUIET: Duration = Duration::from_millis(100);

/// No server spawning, no spawned work unfinished, no call open, server silent [`SETTLED_QUIET`].
/// Tests wait on it in place of fixed delays; app never asks.
#[doc(hidden)]
pub fn core_settled() -> bool {
    if SPAWNING.load(Ordering::SeqCst) {
        return false;
    }
    if crate::runtime::working() > 0 {
        return false;
    }
    connection().map_or(true, |(rpc, _)| {
        rpc.quiet_for().is_some_and(|quiet| quiet >= SETTLED_QUIET)
    })
}

fn set_connection(value: Option<(Arc<RpcClient>, CoreRuntime)>) {
    *CONNECTION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = value;
}

/// Default chatmail server, `dcaccount:` payload. See `docs/PROJECT.md`.
pub const DEFAULT_PROVIDER_QR: &str = "dcaccount:nine.testrun.org";

/// RPM install path: not on `PATH`.
pub const BUNDLED_SERVER: &str = "/usr/share/harbour-piirit/libexec/deltachat-rpc-server";

/// Kinds reaching `core_event`; rest (log, unused: most of bulk syncs) dropped early.
///
/// Union of kinds matched by any `handle_event` here and named by any `onCore_event` in `qml/`.
/// **New reader kind: add here**, or it never arrives. `tests/event_kinds.rs`: sides match;
/// `tests/event_fanout.rs`: gate applied.
pub const HANDLED_EVENT_KINDS: &[&str] = &[
    "AccountsChanged",
    "CallEnded",
    "ChatDeleted",
    "ChatEphemeralTimerModified",
    "ChatModified",
    "ChatlistChanged",
    "ChatlistItemChanged",
    "ConnectivityChanged",
    "ContactsChanged",
    "EventChannelOverflow",
    "ImexProgress",
    "IncomingCall",
    "IncomingCallAccepted",
    "IncomingMsg",
    "MsgDeleted",
    "MsgDelivered",
    "MsgFailed",
    "MsgRead",
    "MsgReadCountChanged",
    "MsgsChanged",
    "MsgsNoticed",
    "OutgoingCallAccepted",
    "PinnedMessagesChanged",
    "ReactionsChanged",
    "TransportsModified",
    "WebxdcInstanceDeleted",
    "WebxdcStatusUpdate",
];

/// Kinds that can move unread count (overflow may hide any); `relay` rereads it on each.
const UNREAD_EVENT_KINDS: &[&str] = &[
    "ChatDeleted",
    "ChatModified",
    "ChatlistChanged",
    "ChatlistItemChanged",
    "EventChannelOverflow",
    "IncomingMsg",
    "IncomingMsgBunch",
    "MsgsChanged",
    "MsgsNoticed",
];

/// Kinds `relay` turns into typed signals. Keep in step by hand.
const SIGNALLED_EVENT_KINDS: &[&str] = &["ConfigureProgress", "Error", "ImexProgress"];

/// Remove thumbnails of files `events` name as gone; accounts that lost unnamed ones go to `lost`,
/// for [`forget_recent`].
fn forget_thumbnails(events: &[CoreEvent], lost: &tokio::sync::mpsc::UnboundedSender<u32>) {
    let mut gone: Vec<String> = Vec::new();
    for event in events {
        match json::str_at(&event.event, "kind") {
            "DeletedBlobFile" => gone.push(json::str_at(&event.event, "file").to_owned()),
            "MsgDeleted" | "ChatDeleted" => {
                lost.send(event.context_id).ok();
            }
            _ => {}
        }
    }
    if !gone.is_empty() {
        tokio::task::spawn_blocking(move || {
            for file in &gone {
                crate::thumbnails::forget(file);
            }
        });
    }
}

/// Core keeps a deleted message's file for a day if written or read in the last hour, and doesn't
/// say which: thumbnails of all such files go, one still needed is made again.
async fn forget_recent(rpc: Arc<RpcClient>, accounts: BTreeSet<u32>) {
    for account in accounts {
        let files = blob_files(&rpc, account, crate::thumbnails::is_recent).await;
        tokio::task::spawn_blocking(move || {
            for file in &files {
                crate::thumbnails::forget(file);
            }
        })
        .await
        .ok();
    }
}

/// `work` on what arrives, one round at a time: all that came during a round shares the next, each
/// once.
async fn in_rounds<T: Ord, W>(
    mut arriving: tokio::sync::mpsc::UnboundedReceiver<T>,
    work: impl Fn(BTreeSet<T>) -> W,
) where
    W: std::future::Future<Output = ()>,
{
    let mut round = Vec::new();
    while arriving.recv_many(&mut round, usize::MAX).await > 0 {
        work(round.drain(..).collect()).await;
    }
}

/// `wanted` files in `account_id`'s blob dir; none if unreadable.
async fn blob_files(rpc: &RpcClient, account_id: u32, wanted: fn(&str) -> bool) -> Vec<String> {
    let dir = rpc
        .call::<_, Option<String>>("get_blob_dir", (account_id,))
        .await;
    match dir {
        Ok(Some(dir)) => files_in(dir, wanted).await,
        _ => Vec::new(),
    }
}

/// `wanted` files in `dir`. Off the workers: thousands of files, slow storage.
async fn files_in(dir: String, wanted: fn(&str) -> bool) -> Vec<String> {
    tokio::task::spawn_blocking(move || {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .map_while(Result::ok)
            .map(|entry| entry.path().to_string_lossy().into_owned())
            .filter(|file| wanted(file))
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// Cross to Qt thread only if `core_event` or `relay` reads it.
fn is_relayed(kind: &str) -> bool {
    HANDLED_EVENT_KINDS.contains(&kind)
        || UNREAD_EVENT_KINDS.contains(&kind)
        || SIGNALLED_EVENT_KINDS.contains(&kind)
}

/// Max events per queued call; sync floods split so Qt draws between.
const EVENT_BATCH_LIMIT: usize = 256;

/// Exit wait for server.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);

/// Exit wait for live call to end (`call_host::end_all`) before server stop.
const CALL_END_TIMEOUT: Duration = Duration::from_secs(3);

/// Server binary: `--rpc-server <path>` / `--rpc-server=<path>`, else `PIIRIT_RPC_SERVER`, else
/// [`BUNDLED_SERVER`]. Never `PATH`: server gets mail password, keys. Flag, not `argv[1]`: Sailfish
/// invoker passes own args.
#[must_use]
pub fn server_path<I>(args: I, env: Option<String>) -> String
where
    I: IntoIterator<Item = String>,
{
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--rpc-server" {
            if let Some(path) = args.next() {
                return path;
            }
        } else if let Some(path) = arg.strip_prefix("--rpc-server=") {
            return path.to_owned();
        }
    }
    env.filter(|path| !path.is_empty())
        .unwrap_or_else(|| BUNDLED_SERVER.to_owned())
}

/// Server pid, `None` before start or after exit. For `PIIRIT_MEMORY_LOG`.
#[must_use]
pub fn server_pid() -> Option<u32> {
    CONNECTION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|(rpc, _)| rpc.pid())
}

/// Exit wait for core to take a message: photo is shrunk first, seconds on a phone, and till then
/// is stored nowhere.
const SEND_TAKEN_TIMEOUT: Duration = Duration::from_secs(15);

/// Exit wait for stored messages to go out. Short: what is left goes on next start, and Piirit
/// can't be opened again while this one is closing.
const SEND_GONE_TIMEOUT: Duration = Duration::from_secs(5);

/// Between looks at both.
const SEND_POLL: Duration = Duration::from_millis(50);

/// `get_connectivity` below this: no network.
const CONNECTING: u32 = 2000;

/// Messages handed to core, not answered yet.
static OPEN_SENDS: AtomicUsize = AtomicUsize::new(0);

/// Account last message went from; 0: none sent this run.
static SENT_FROM: AtomicU32 = AtomicU32::new(0);

/// Qt loop is over: no page takes answers any more.
static CLOSING: AtomicBool = AtomicBool::new(false);

pub(crate) fn closing() -> bool {
    CLOSING.load(Ordering::SeqCst)
}

/// One message on its way to core; hold until answered. Exit waits for it.
pub(crate) struct OpenSend(());

impl OpenSend {
    pub(crate) fn new(account_id: u32) -> Self {
        OPEN_SENDS.fetch_add(1, Ordering::SeqCst);
        SENT_FROM.store(account_id, Ordering::SeqCst);
        Self(())
    }
}

impl Drop for OpenSend {
    fn drop(&mut self) {
        OPEN_SENDS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Until what was sent this run is stored and, with network, out.
async fn sends_done(rpc: &RpcClient) {
    let account_id = SENT_FROM.load(Ordering::SeqCst);
    if account_id == 0 {
        return;
    }
    let taken = async {
        while OPEN_SENDS.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(SEND_POLL).await;
        }
    };
    if tokio::time::timeout(SEND_TAKEN_TIMEOUT, taken)
        .await
        .is_err()
    {
        log_line!("piirit: a message was not stored in time; stopping the core anyway");
        return;
    }
    let gone = async {
        // Core that can't say: no reason to stay.
        while !rpc
            .call_unit::<bool>("is_sending_finished")
            .await
            .unwrap_or(true)
        {
            let network: u32 = rpc
                .call("get_connectivity", (account_id,))
                .await
                .unwrap_or_default();
            if network < CONNECTING {
                return;
            }
            tokio::time::sleep(SEND_POLL).await;
        }
    };
    // Late: goes out on next start.
    tokio::time::timeout(SEND_GONE_TIMEOUT, gone).await.ok();
}

/// Stop server after Qt loop returns, bounded; else child dies only with last `RpcClient` (statics
/// never drop). Ends live call first, telling peer: only here is window (call host) up and server
/// not yet gone; then waits for messages being sent. False: a call did not end in time (or the
/// stop itself overran).
#[must_use]
pub fn shutdown() -> bool {
    CLOSING.store(true, Ordering::SeqCst);
    let Some((rpc, runtime)) = CONNECTION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
    else {
        return true;
    };
    let (done_tx, done_rx) = std::sync::mpsc::channel::<bool>();
    runtime.spawn(async move {
        // Call not ended in time: left to server exit.
        let ended = tokio::time::timeout(CALL_END_TIMEOUT, crate::call_host::end_all())
            .await
            .is_ok();
        if !ended {
            log_line!("piirit: a call did not end in time; stopping the core anyway");
        }
        sends_done(&rpc).await;
        if let Err(err) = rpc.shutdown().await {
            log_line!("piirit: stopping the core: {err}");
        }
        // Receiver gone only if wait gave up.
        done_tx.send(ended).ok();
    });
    // Timeout quits without goodbye.
    done_rx
        .recv_timeout(
            CALL_END_TIMEOUT
                .saturating_add(SEND_TAKEN_TIMEOUT)
                .saturating_add(SEND_GONE_TIMEOUT)
                .saturating_add(SHUTDOWN_TIMEOUT),
        )
        .unwrap_or(false)
}

/// Last server stderr lines, if any: user's only crash clue.
fn last_words(tail: &[String]) -> Option<String> {
    const KEEP: usize = 5;
    if tail.is_empty() {
        return None;
    }
    let start = tail.len().saturating_sub(KEEP);
    Some(format!(
        "the core's last output was: {}",
        tail.get(start..).unwrap_or(tail).join(" | ")
    ))
}

/// First restart wait, doubling to ceiling (stops spin). Short: phone reclaims memory, respawn
/// works.
const RESTART_DELAY_MIN: Duration = Duration::from_secs(1);
const RESTART_DELAY_MAX: Duration = Duration::from_secs(30);

/// Uptime counting as healthy; next failure backs off from minimum.
const HEALTHY_UPTIME: Duration = Duration::from_secs(60);

/// Restarts without healthy run before giving up (~3 min): outlasts transients; stops dead binary
/// keeping phone awake.
const RESTART_LIMIT: u32 = 12;

/// Wait before restart `attempt`.
fn restart_delay(attempt: u32) -> Duration {
    RESTART_DELAY_MIN
        .saturating_mul(1_u32.checked_shl(attempt).unwrap_or(u32::MAX))
        .min(RESTART_DELAY_MAX)
}

/// Owns spawned `deltachat-rpc-server`; slice of ~100 JSON-RPC methods. Fire-and-forget; results
/// via [`qmetaobject::queued_callback`] on Qt thread.
#[derive(QObject, Default)]
// Independent flags, not one state machine.
#[allow(clippy::struct_excessive_bools)]
pub struct DeltaChatCore {
    base: qt_base_class!(trait QObject),

    /// "idle", "starting", "ready", "stopped" (server died), or `"error: ..."`.
    pub status: qt_property!(QString; NOTIFY status_changed),
    /// `status` changed.
    pub status_changed: qt_signal!(),

    /// `get_system_info` JSON. Empty until [`DeltaChatCore::check_health`] runs.
    pub system_info: qt_property!(QString; NOTIFY system_info_changed),
    /// `system_info` refreshed.
    pub system_info_changed: qt_signal!(),
    /// Core's version from `system_info`, no leading `v`; empty until known.
    pub core_version: qt_property!(QString; NOTIFY system_info_changed),
    /// Piirit's own version, as the crates and spec carry it.
    pub app_version: qt_property!(QString; READ app_version CONST),

    /// Raw core event, whole as `payload_json`; untyped so QML reads any kind.
    pub core_event: qt_signal!(context_id: u32, kind: QString, payload_json: QString),

    /// New unconfigured account created.
    pub account_added: qt_signal!(account_id: u32),
    /// Account-scoped call failed.
    pub account_error: qt_signal!(message: QString),

    /// Spawn server, drain events. No-op if started.
    pub start: qt_method!(fn(&mut self, rpc_server_path: QString)),

    /// `get_system_info` round trip.
    pub check_health: qt_method!(fn(&mut self)),

    /// Web engine's profile into Piirit's data dir. Before pushing any page that has a web view
    /// (each push site; `qml_syntax.rs` checks); see `web_profile`.
    pub prepare_web_engine: qt_method!(fn(&self)),
    /// `prepare_web_engine` ran (tests' page stacks check at push).
    pub web_engine_prepared: qt_method!(fn(&self) -> bool),

    /// Create unconfigured account.
    pub add_account: qt_method!(fn(&mut self)),
    /// Delete profile and contents from device; no undo. `remove_account`: pinned core lacks
    /// `delete_account`.
    pub remove_account: qt_method!(fn(&mut self, account_id: u32)),

    /// All accounts known to core.
    pub account_list: qt_property!(RefCell<AccountListModel>; CONST),
    /// Configured ones in `account_list`: failed "Add profile" leaves an account that is none.
    pub profile_count: qt_property!(u32; NOTIFY profile_count_changed),
    /// `profile_count` changed.
    pub profile_count_changed: qt_signal!(),

    /// Core `download_limit`: attachments over this many bytes fetched on request; 0: all. Future
    /// messages only. Reader's, all accounts: written on set and on list reads to accounts lacking
    /// it (later profiles); same for settings below.
    pub download_limit: qt_property!(u32; WRITE set_download_limit NOTIFY download_limit_changed),
    /// `download_limit` changed.
    pub download_limit_changed: qt_signal!(),

    /// Core `media_quality`: 0 balanced, 1 smaller; read when recoding outgoing picture.
    pub media_quality: qt_property!(u32; WRITE set_media_quality NOTIFY media_quality_changed),
    /// `media_quality` changed.
    pub media_quality_changed: qt_signal!(),

    /// Core `who_can_call_me`: 0 all, 1 contacts, 2 nobody ring. Unrung call kept, answerable
    /// from chat.
    pub who_can_call_me: qt_property!(u32; WRITE set_who_can_call_me NOTIFY who_can_call_me_changed),
    /// `who_can_call_me` changed.
    pub who_can_call_me_changed: qt_signal!(),

    /// Core `delete_device_after`: delete from device after this many seconds; 0 keeps. Overrides
    /// chat timers; spares "Saved messages".
    pub delete_device_after: qt_property!(u32; WRITE set_delete_device_after NOTIFY delete_device_after_changed),
    /// `delete_device_after` changed.
    pub delete_device_after_changed: qt_signal!(),
    /// Count what `seconds` period would delete now, all accounts (shown before confirm). Answers
    /// `auto_deletion_estimated` or `core_error`.
    pub estimate_auto_deletion: qt_method!(fn(&mut self, seconds: u32)),
    /// Answer to `estimate_auto_deletion`; `seconds` tells stale ones apart.
    pub auto_deletion_estimated: qt_signal!(seconds: u32, count: u32),

    /// Repopulate `account_list`; QML resumes or onboards on `accounts_refreshed`.
    pub refresh_accounts: qt_method!(fn(&mut self)),
    /// `account_list` repopulated. `configured_count`: usable. `resume_account_id`: see
    /// `resume_account`.
    pub accounts_refreshed: qt_signal!(configured_count: u32, resume_account_id: u32),
    /// `account_id` configured, per last list read? Window asks per held id on refresh, to leave
    /// deleted profiles.
    pub is_configured_account: qt_method!(fn(&self, account_id: u32) -> bool),

    /// Tell core shown profile, for next start. Chat list calls per opened profile.
    pub select_account: qt_method!(fn(&mut self, account_id: u32)),

    /// Resume IO, one configured account.
    pub start_account_io: qt_method!(fn(&mut self, account_id: u32)),
    /// Resume IO, all configured accounts. All receive, even off-screen.
    pub start_all_account_io: qt_method!(fn(&mut self)),
    /// Result of resume. `account_id` 0: all.
    pub io_started: qt_signal!(account_id: u32, success: bool, error: QString),

    /// Stop IO, all accounts, only while phone reports no network
    /// (`qml/components/NetworkWatch.qml`): dead-network IO retries forever, each try waking radio;
    /// nothing to lose. Never on background: backgrounded app is only way messages arrive. Forgets
    /// requested IO, so offline restart stays stopped; restarter asks afresh.
    pub stop_all_account_io: qt_method!(fn(&mut self)),
    /// Stop-IO result, for tests.
    pub io_stopped: qt_signal!(success: bool, error: QString),

    /// Piirit off screen for good while, or back: web apps' live channels rest, join again; see
    /// `webxdc_realtime::rest`.
    pub set_live_away: qt_method!(fn(&mut self, away: bool)),

    /// Core `maybe_network` hint: wi-fi/mobile switch kills connection silently, noticed only at
    /// IDLE timeout (5 min); this reconnects now.
    pub maybe_network: qt_method!(fn(&mut self)),

    /// Whether an update replaced app's files since it started. See `update.rs`.
    pub was_updated: qt_method!(fn(&self) -> bool),

    /// Default chatmail server's `dcaccount:` payload.
    pub default_provider_qr: qt_method!(fn(&mut self) -> QString),

    /// Create profile on chatmail server; core mints address. Empty `provider_qr`: core picks
    /// relays. Results: `profile_created`, `profile_error`, `profile_timed_out`; latest attempt
    /// only (`signup.rs`).
    pub create_profile: qt_method!(fn(&mut self, display_name: QString, provider_qr: QString)),

    /// Configure existing mailbox as transport.
    pub create_profile_with_email:
        qt_method!(fn(&mut self, display_name: QString, addr: QString, password: QString)),

    /// Profile ready; `account_id` has working transport.
    pub profile_created: qt_signal!(account_id: u32),
    /// Profile creation failed; core's message.
    pub profile_error: qt_signal!(message: QString),
    /// Relay silent for `seconds`; attempt abandoned, core process stopped, late profile removed.
    pub profile_timed_out: qt_signal!(seconds: u32),
    /// Seconds before abandon; 0 = thirty (`signup::DEADLINE`). Only tests set it.
    pub profile_timeout: qt_property!(u32; NOTIFY profile_timeout_changed),
    /// [`DeltaChatCore::profile_timeout`] changed.
    pub profile_timeout_changed: qt_signal!(),

    /// Configure progress for `account_id`: 0 failure, 1..=999 permille, 1000 done.
    pub configure_progress: qt_signal!(account_id: u32, permille: u32),

    /// Abort running attempt. No account id: onboarding has none; attempt knows its own.
    pub cancel_ongoing: qt_method!(fn(&mut self)),

    /// Take profile over from device showing this code.
    pub restore_from_device: qt_method!(fn(&mut self, qr_text: QString)),

    /// Take profile over from backup file.
    pub restore_from_file: qt_method!(fn(&mut self, path: QString)),

    /// Takeover progress, permille. 0: core gave up.
    pub restore_progress: qt_signal!(permille: u32),

    /// Profile on device, IO started.
    pub profile_restored: qt_signal!(account_id: u32),

    /// Takeover refused: `not-a-backup`, `too-new`, `stalled`.
    pub restore_refused: qt_signal!(reason: QString),

    /// Takeover refused, core's words.
    pub restore_failed: qt_signal!(message: QString),

    /// Add relay from `dcaccount:`, kept beside others (`Transports`). Results: `relay_added`,
    /// `relay_error`, `relay_timed_out`; latest attempt only. Progress on `configure_progress`;
    /// `cancel_ongoing` aborts. Late relay kept, not undone (`signup.rs`).
    pub add_relay: qt_method!(fn(&mut self, account_id: u32, provider_qr: QString)),
    /// Relay answered; one more transport.
    pub relay_added: qt_signal!(account_id: u32),
    /// Adding relay failed. Core's message.
    pub relay_error: qt_signal!(message: QString),
    /// Relay silent for `seconds`; attempt abandoned.
    pub relay_timed_out: qt_signal!(seconds: u32),

    /// Classify QR. `qr_checked`: upstream `Qr` JSON, `kind` `camelCase`, fields `snake_case`.
    pub check_qr: qt_method!(fn(&mut self, account_id: u32, qr_content: QString)),
    /// QR classified.
    pub qr_checked: qt_signal!(account_id: u32, kind: QString, payload_json: QString),
    /// Classifying QR failed.
    pub qr_error: qt_signal!(message: QString),

    /// Core `Error` event: message for user. Typed, so pages skip parsing.
    pub core_error: qt_signal!(message: QString),

    /// Reader's words for core text ("Draft", "Saved messages", errors): JSON stock id to
    /// translation (`qml/js/StockStrings.js`). Kept, given to each spawned server first, else text
    /// written to DB on arrival stays English.
    pub set_stock_strings: qt_method!(fn(&mut self, strings_json: QString)),

    rpc: Option<Arc<RpcClient>>,
    runtime: Option<CoreRuntime>,

    /// Server binary from `start`, for restart.
    rpc_server_path: String,
    /// Accounts with IO resumed; replayed after restart (fresh server runs none).
    io_accounts: BTreeSet<u32>,
    /// IO resumed for all accounts; repeated after restart.
    io_all: bool,
    /// Restarts since last healthy run; drives backoff.
    restart_attempt: u32,
    /// When current server spawned, for `HEALTHY_UPTIME`.
    server_started_at: Option<Instant>,
    /// True once a spawn succeeded. Before: failure is app failing to start.
    supervising: bool,
    /// True once QML gave a download limit. Before: default nobody chose.
    download_limit_set: bool,
    /// Same, deletion period.
    delete_device_after_set: bool,
    /// Same, media quality.
    media_quality_set: bool,
    /// Same, whose calls ring.
    who_can_call_me_set: bool,
    /// `write_config`'s writes per account and key, so list re-reads write only what's missing
    /// (writes cost; `delete_device_after` starts deletion pass). Cleared with server: old writes
    /// may not have landed.
    written_config: RefCell<BTreeMap<(u32, &'static str), String>>,
    /// Settings writes, one at a time in order asked: as separate tasks a later choice could
    /// land first and core keep older (two runtime threads; server answers out of order).
    /// Dropped with server.
    config_lane: RefCell<Option<ConfigLane>>,
    /// Profiles with unread read running, each with 'asked since' flag. One at a time: a message
    /// is 3-4 events; each read returns every unread id.
    unread_reads: RefCell<BTreeMap<u32, bool>>,
    /// Attempts per profile, shared with their tasks.
    attempts: Arc<Attempts>,
    /// Last `set_stock_strings` input.
    stock_strings: StockStrings,
}

/// Core's stock strings by id, reader's language.
type StockStrings = Arc<Mutex<BTreeMap<u32, String>>>;

impl DeltaChatCore {
    /// Spawn server, drain events. See `start`.
    pub fn start(&mut self, rpc_server_path: QString) {
        if self.runtime.is_some() {
            return;
        }

        // Own thread; see `crate::runtime`.
        let runtime = match CoreRuntime::new() {
            Ok(runtime) => runtime,
            Err(err) => {
                self.status = format!("error: failed to start async runtime: {err}").into();
                self.status_changed();
                return;
            }
        };

        let path = rpc_server_path.to_string();
        self.rpc_server_path.clone_from(&path);
        self.runtime = Some(runtime.clone());
        self.restart_attempt = 0;
        self.supervising = false;

        self.status = QString::from("starting");
        self.status_changed();

        let stock = Arc::clone(&self.stock_strings);
        Self::spawn_server(QPointer::from(&*self), path, runtime, stock);
    }

    /// Spawn server, wire result; for `start` and restarts. Associated fn: QML's `start` holds a
    /// mutable borrow and `status_changed` handler calls straight back in, so mutations stay in
    /// scoped borrows, signals emit with none held.
    fn spawn_server(ptr: QPointer<Self>, path: String, runtime: CoreRuntime, stock: StockStrings) {
        let started_ptr = ptr;
        let retry_path = path.clone();
        SPAWNING.store(true, Ordering::SeqCst);
        let started = queued_callback(move |result: Result<Arc<RpcClient>, String>| {
            SPAWNING.store(false, Ordering::SeqCst);
            let Some(this) = started_ptr.as_pinned() else {
                return;
            };
            match result {
                Ok(rpc) => {
                    let (runtime, accounts, all) = {
                        let mut this_mut = this.borrow_mut();
                        this_mut.rpc = Some(Arc::clone(&rpc));
                        this_mut.status = QString::from("ready");
                        this_mut.server_started_at = Some(Instant::now());
                        this_mut.supervising = true;
                        set_connection(this_mut.runtime.clone().map(|rt| (Arc::clone(&rpc), rt)));
                        (
                            this_mut.runtime.clone(),
                            this_mut.io_accounts.clone(),
                            this_mut.io_all,
                        )
                    };
                    // Drain first, or IO events go nowhere.
                    if let Some(runtime) = runtime {
                        Self::forward_events(started_ptr.clone(), rpc, runtime, retry_path.clone());
                    }
                    if all {
                        Self::resume_io(started_ptr.clone(), None);
                    }
                    for account_id in accounts {
                        Self::resume_io(started_ptr.clone(), Some(account_id));
                    }
                    // Rows of messages gone while away dropped; backlog read.
                    crate::transcripts::connected();
                    crate::chat::connected();
                    // Last: handler may call back in.
                    this.borrow().status_changed();
                }
                Err(err) => {
                    // Only a server that worked once is retried.
                    if this.borrow().supervising {
                        Self::schedule_restart(
                            started_ptr.clone(),
                            retry_path.clone(),
                            Some(format!("could not restart the core: {err}")),
                        );
                        return;
                    }
                    // Never started: app failing to start.
                    {
                        // Dropped so later `start()` isn't blocked.
                        let mut this_mut = this.borrow_mut();
                        this_mut.runtime = None;
                        set_connection(None);
                        this_mut.status = format!("error: {err}").into();
                    }
                    this.borrow().status_changed();
                }
            }
        });

        runtime.spawn(async move {
            let result = async {
                let accounts_dir = Self::accounts_dir()?;
                RpcClient::spawn_with_env(
                    path,
                    Vec::<&str>::new(),
                    [("DC_ACCOUNTS_PATH", accounts_dir)],
                )
                .await
                .map(Arc::new)
                .map_err(|err| err.to_string())
            }
            .await;
            if let Ok(rpc) = &result {
                send_stock_strings(rpc, &stock).await;
            }
            started(result);
        });
    }

    /// Server gone: `reconnecting` + respawn after backoff, or `stopped`. `failure` (spawn error,
    /// last words, or `None`) reported on give-up.
    fn schedule_restart(ptr: QPointer<Self>, path: String, failure: Option<String>) {
        let Some(this) = ptr.as_pinned() else { return };
        set_connection(None);

        let next = {
            let mut this_mut = this.borrow_mut();
            this_mut.rpc = None;
            // In-flight work died with server; next starts clean.
            this_mut.written_config.get_mut().clear();
            *this_mut.config_lane.get_mut() = None;
            this_mut.unread_reads.get_mut().clear();
            // Nothing to restart: `start` never called, or gave up.
            let Some(runtime) = this_mut.runtime.clone() else {
                return;
            };
            // Long uptime resets backoff.
            if this_mut
                .server_started_at
                .is_some_and(|at| at.elapsed() >= HEALTHY_UPTIME)
            {
                this_mut.restart_attempt = 0;
            }
            this_mut.server_started_at = None;

            if this_mut.restart_attempt >= RESTART_LIMIT {
                // Drop runtime, or later `start()` no-ops.
                this_mut.runtime = None;
                // `stopped`, not `error:`: pages have a message for it. Reason on `core_error`.
                this_mut.status = QString::from("stopped");
                None
            } else {
                let delay = restart_delay(this_mut.restart_attempt);
                this_mut.restart_attempt = this_mut.restart_attempt.saturating_add(1);
                this_mut.status = QString::from("reconnecting");
                Some((delay, runtime, Arc::clone(&this_mut.stock_strings)))
            }
        };
        this.borrow().status_changed();

        let Some((delay, runtime, stock)) = next else {
            if let Some(detail) = failure {
                this.borrow().core_error(detail.into());
            }
            return;
        };
        let spawn_runtime = runtime.clone();
        let retry = queued_callback(move |()| {
            Self::spawn_server(
                ptr.clone(),
                path.clone(),
                spawn_runtime.clone(),
                Arc::clone(&stock),
            );
        });
        runtime.spawn_untracked(async move {
            tokio::time::sleep(delay).await;
            retry(());
        });
    }

    /// Resume IO after restart, without `io_started` signal: nothing asked.
    fn resume_io(ptr: QPointer<Self>, account_id: Option<u32>) {
        let Some(this) = ptr.as_pinned() else { return };
        let Some((rpc, runtime)) = this.borrow().connection() else {
            return;
        };
        let failed = queued_callback(move |err: String| {
            if let Some(this) = ptr.as_pinned() {
                this.borrow().core_error(err.into());
            }
        });
        runtime.spawn(async move {
            if let Err(err) = start_io(&rpc, account_id).await {
                failed(err);
            }
            // Fresh core: in no channel.
            crate::webxdc_realtime::settle_all().await;
        });
    }

    /// Account dir: `PIIRIT_ACCOUNTS_DIR`, else inside sailjail's grant,
    /// `~/.local/share/<OrganizationName>/<ApplicationName>`; piirit.desktop declares both as
    /// `piirit`. Old name Postivene: profiles looked up once.
    ///
    /// # Errors
    ///
    /// No `XDG_DATA_HOME` or `HOME`, or not creatable.
    pub fn accounts_dir() -> Result<String, String> {
        let dir = if let Ok(dir) = std::env::var("PIIRIT_ACCOUNTS_DIR") {
            std::path::PathBuf::from(dir)
        } else {
            let base = std::env::var("XDG_DATA_HOME")
                .map(std::path::PathBuf::from)
                .or_else(|_| {
                    std::env::var("HOME")
                        .map(|home| std::path::PathBuf::from(home).join(".local/share"))
                })
                .map_err(|err| format!("neither XDG_DATA_HOME nor HOME is set: {err}"))?;
            let dir = base.join("piirit/piirit/accounts");
            Self::adopt_legacy_accounts(&base.join("postivene/postivene/accounts"), &dir);
            dir
        };
        // Private (keys, mail password); mode set on existing dirs too.
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(&dir)
            .map_err(|err| format!("cannot create accounts dir {}: {err}", dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
                .map_err(|err| format!("cannot restrict accounts dir {}: {err}", dir.display()))?;
        }
        Ok(dir.to_string_lossy().into_owned())
    }

    /// Move profile from old app name, once. Best effort: confined app can't see old dir. Never
    /// overwrites.
    fn adopt_legacy_accounts(legacy: &Path, wanted: &Path) {
        if wanted.exists() || !legacy.is_dir() {
            return;
        }
        let Some(parent) = wanted.parent() else {
            return;
        };
        if std::fs::create_dir_all(parent).is_ok() {
            // Failure leaves old dir intact.
            if let Err(err) = std::fs::rename(legacy, wanted) {
                log_line!(
                    "piirit: could not move the old profiles from {} to {}: {err}",
                    legacy.display(),
                    wanted.display()
                );
            }
        }
    }

    /// Forward `is_relayed` events to `relay`, one queued callback per batch (Qt 5.6: each
    /// costly). One `runtime.spawn`: `spawn_event_loop` needs runtime context.
    fn forward_events(
        ptr: QPointer<Self>,
        rpc: Arc<RpcClient>,
        runtime: CoreRuntime,
        path: String,
    ) {
        // Stream ends only when server dies; next server starts here.
        let stopped_ptr = ptr.clone();
        let stopped = queued_callback(move |tail: Vec<String>| {
            Self::schedule_restart(stopped_ptr.clone(), path.clone(), last_words(&tail));
        });
        // Batch counted till relayed: handlers' own asks start before it ends.
        let emit = queued_callback(move |(batch, _working): (Vec<CoreEvent>, Working)| {
            for event in &batch {
                // Looked up per event: handler may remove the object.
                let Some(this) = ptr.as_pinned() else { return };
                this.borrow().relay(event);
            }
        });
        runtime.spawn_untracked(async move {
            let (mut events, _handle) = spawn_event_loop(Arc::clone(&rpc));
            let (lost, losing) = tokio::sync::mpsc::unbounded_channel();
            let cleaner = Arc::clone(&rpc);
            tokio::spawn(in_rounds(losing, move |accounts| {
                forget_recent(Arc::clone(&cleaner), accounts)
            }));
            let mut arrived = Vec::new();
            while events.recv_many(&mut arrived, EVENT_BATCH_LIMIT).await > 0 {
                forget_thumbnails(&arrived, &lost);
                let batch: Vec<CoreEvent> = arrived
                    .drain(..)
                    .filter(|event| {
                        let kind = json::str_at(&event.event, "kind");
                        // Here, before filter (drops `SmtpMessageSent`): read at exit, after Qt
                        // thread stopped.
                        crate::call_host::note_sent(kind);
                        crate::webxdc_realtime::deliver(event);
                        is_relayed(kind)
                    })
                    .collect();
                if !batch.is_empty() {
                    emit((batch, Working::new()));
                }
            }
            // Server gone; stderr only clue.
            stopped(rpc.stderr_tail());
        });
    }

    /// One event as signals: `core_event` for read kinds, typed signals for some.
    fn relay(&self, event: &CoreEvent) {
        let kind = match json::str_at(&event.event, "kind") {
            "" => "Unknown".to_owned(),
            kind => kind.to_owned(),
        };
        if kind == "Error" {
            // Core's log line, no answer to anything asked: not for the reader.
            log_line!("piirit: core: {}", json::str_at(&event.event, "msg"));
        }
        if kind == "ConfigureProgress" {
            if let Some(permille) = json::u32_opt(&event.event, "progress") {
                self.configure_progress(event.context_id, permille);
            }
        }
        // Takeover reported like configure; account is page's business.
        if kind == "ImexProgress" {
            if let Some(permille) = json::u32_opt(&event.event, "progress") {
                self.restore_progress(permille);
            }
        }
        if UNREAD_EVENT_KINDS.contains(&kind.as_str()) {
            self.refresh_unread(event.context_id);
        }
        // Fan-out only read kinds: per-listener serialising costs with screen off.
        if !HANDLED_EVENT_KINDS.contains(&kind.as_str()) {
            return;
        }
        let payload = serde_json::to_string(&event.event).unwrap_or_default();
        self.core_event(event.context_id, kind.into(), payload.into());
    }

    /// See field `prepare_web_engine`.
    pub fn prepare_web_engine(&self) {
        crate::web_profile::prepare();
    }

    /// See field `web_engine_prepared`.
    pub fn web_engine_prepared(&self) -> bool {
        crate::web_profile::prepared()
    }

    /// `get_system_info` round trip into [`DeltaChatCore::system_info`].
    pub fn check_health(&mut self) {
        let Some((rpc, runtime)) = self.connection() else {
            self.core_error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<String, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(info) => {
                    let version = core_version_of(&info);
                    let mut core = this.borrow_mut();
                    core.system_info = info.into();
                    core.core_version = version.into();
                    drop(core);
                    this.borrow().system_info_changed();
                }
                // Own signal: timed-out check isn't a gone core; ready-gated buttons would die.
                Err(err) => this.borrow().core_error(err.into()),
            }
        });

        runtime.spawn(async move {
            let result = rpc
                .call_unit::<BTreeMap<String, String>>("get_system_info")
                .await
                .map(|info| serde_json::to_string(&info).unwrap_or_default())
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// Crate version: bumped with spec and the other crates on release.
    #[allow(clippy::unused_self)]
    fn app_version(&self) -> QString {
        env!("CARGO_PKG_VERSION").into()
    }

    /// Create unconfigured account.
    pub fn add_account(&mut self) {
        let Some((rpc, runtime)) = self.connection() else {
            self.account_error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<u32, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(account_id) => this.borrow().account_added(account_id),
                Err(err) => this.borrow().account_error(err.into()),
            }
        });

        runtime.spawn(async move {
            let result = rpc
                .call_unit::<u32>("add_account")
                .await
                .map_err(|err| err.to_string());
            done(result);
        });
    }

    /// Delete profile. Refreshes after; list decides if a profile remains.
    pub fn remove_account(&mut self, account_id: u32) {
        let Some((rpc, runtime)) = self.connection() else {
            self.account_error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => this.borrow_mut().refresh_accounts(),
                Err(err) => this.borrow().account_error(err.into()),
            }
        });

        runtime.spawn(async move {
            // Core drops whole dir, naming no file: listed while there.
            let files = blob_files(&rpc, account_id, |_| true).await;
            let result = rpc
                .call::<_, ()>("remove_account", (account_id,))
                .await
                .map_err(|err| err.to_string());
            done(result);
            tokio::task::spawn_blocking(move || {
                for file in files.iter().filter(|file| !Path::new(file).exists()) {
                    crate::thumbnails::forget(file);
                }
            });
        });
    }

    /// Set download limit, all accounts.
    pub fn set_download_limit(&mut self, bytes: u32) {
        if self.download_limit_set && self.download_limit == bytes {
            return;
        }
        self.download_limit = bytes;
        self.download_limit_set = true;
        self.download_limit_changed();
        self.spread("download_limit", bytes.to_string());
    }

    /// Set media quality, all accounts.
    pub fn set_media_quality(&mut self, quality: u32) {
        if self.media_quality_set && self.media_quality == quality {
            return;
        }
        self.media_quality = quality;
        self.media_quality_set = true;
        self.media_quality_changed();
        self.spread("media_quality", quality.to_string());
    }

    /// Set whose calls ring, all accounts.
    pub fn set_who_can_call_me(&mut self, who: u32) {
        if self.who_can_call_me_set && self.who_can_call_me == who {
            return;
        }
        self.who_can_call_me = who;
        self.who_can_call_me_set = true;
        self.who_can_call_me_changed();
        self.spread("who_can_call_me", who.to_string());
    }

    /// Set deletion period, all accounts.
    pub fn set_delete_device_after(&mut self, seconds: u32) {
        if self.delete_device_after_set && self.delete_device_after == seconds {
            return;
        }
        self.delete_device_after = seconds;
        self.delete_device_after_set = true;
        self.delete_device_after_changed();
        self.spread("delete_device_after", seconds.to_string());
    }

    /// Write one setting to current accounts. Before core up: `refresh_accounts`.
    fn spread(&self, key: &'static str, value: String) {
        let ptr: QPointer<Self> = QPointer::from(self);
        let done = queued_callback(move |result: Result<Vec<u32>, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(ids) => this.borrow().write_config(&ids, key, value.clone()),
                Err(err) => this.borrow().core_error(err.into()),
            }
        });
        // In lane: callbacks queue in order asked, so their writes do too.
        self.in_config_lane(Box::new(move |rpc| {
            Box::pin(async move {
                done(account_ids(&rpc).await);
            })
        }));
    }

    /// Run `job` after every settings job asked before it has finished. No server: dropped.
    fn in_config_lane(&self, job: ConfigJob) {
        let mut lane = self.config_lane.borrow_mut();
        if lane.is_none() {
            let Some((rpc, runtime)) = self.connection() else {
                return;
            };
            let (sender, mut jobs) = tokio::sync::mpsc::unbounded_channel::<(ConfigJob, Working)>();
            runtime.spawn_untracked(async move {
                while let Some((job, _working)) = jobs.recv().await {
                    job(Arc::clone(&rpc)).await;
                }
            });
            *lane = Some(sender);
        }
        if let Some(sender) = lane.as_ref() {
            // Closed only with runtime gone: nothing left to write to.
            sender.send((job, Working::new())).ok();
        }
    }

    /// Write settings to accounts lacking them. `ids`: whole list; gone ones forgotten.
    fn apply_settings(&self, ids: &[u32]) {
        self.written_config
            .borrow_mut()
            .retain(|(account_id, _), _| ids.contains(account_id));
        if self.download_limit_set {
            self.write_config(ids, "download_limit", self.download_limit.to_string());
        }
        if self.delete_device_after_set {
            self.write_config(
                ids,
                "delete_device_after",
                self.delete_device_after.to_string(),
            );
        }
        if self.media_quality_set {
            self.write_config(ids, "media_quality", self.media_quality.to_string());
        }
        if self.who_can_call_me_set {
            self.write_config(ids, "who_can_call_me", self.who_can_call_me.to_string());
        }
    }

    /// Write value to each account not last given it; failure reported, others written, failed one
    /// retried next time. Remembered, not `get_config`: per-key reads would eat the saving.
    fn write_config(&self, ids: &[u32], key: &'static str, value: String) {
        if self.connection().is_none() {
            return;
        }
        let ids: Vec<u32> = {
            let mut written = self.written_config.borrow_mut();
            ids.iter()
                .copied()
                .filter(|&account_id| {
                    let unchanged = written.get(&(account_id, key)) == Some(&value);
                    if !unchanged {
                        written.insert((account_id, key), value.clone());
                    }
                    !unchanged
                })
                .collect()
        };
        if ids.is_empty() {
            return;
        }
        let ptr: QPointer<Self> = QPointer::from(self);
        let tried = value.clone();
        let failed = queued_callback(move |(account_id, err): (u32, String)| {
            let Some(this) = ptr.as_pinned() else { return };
            // Forgotten: next read retries, unless newer write kept.
            let this_ref = this.borrow();
            {
                let mut written = this_ref.written_config.borrow_mut();
                if written.get(&(account_id, key)) == Some(&tried) {
                    written.remove(&(account_id, key));
                }
            }
            this_ref.core_error(err.into());
        });
        self.in_config_lane(Box::new(move |rpc| {
            Box::pin(async move {
                for account_id in ids {
                    if let Err(err) = rpc
                        .call::<_, ()>("set_config", (account_id, key, Some(value.clone())))
                        .await
                    {
                        log_line!("piirit: set_config {key}: {err:#}");
                        failed((account_id, err.to_string()));
                    }
                }
            })
        }));
    }

    /// Count what deletion period would delete now, all accounts.
    pub fn estimate_auto_deletion(&mut self, seconds: u32) {
        let Some((rpc, runtime)) = self.connection() else {
            self.core_error(QString::from("not started"));
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<u32, String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(count) => this.borrow().auto_deletion_estimated(seconds, count),
                Err(err) => this.borrow().core_error(err.into()),
            }
        });
        runtime.spawn(async move {
            let result = async {
                let mut total: u64 = 0;
                for account_id in account_ids(&rpc).await? {
                    // From this device: setting is device's.
                    let count: u64 = rpc
                        .call(
                            "estimate_auto_deletion_count",
                            (account_id, false, i64::from(seconds)),
                        )
                        .await
                        .map_err(|err| err.to_string())?;
                    total = total.saturating_add(count);
                }
                Ok::<_, String>(u32::try_from(total).unwrap_or(u32::MAX))
            }
            .await;
            done(result);
        });
    }

    /// Repopulate [`DeltaChatCore::account_list`].
    pub fn refresh_accounts(&mut self) {
        let Some((rpc, runtime)) = self.connection() else {
            self.account_error(QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(
            move |result: Result<(Vec<AccountItem>, Option<u32>), String>| {
                let Some(this) = ptr.as_pinned() else { return };
                match result {
                    Ok((items, selected)) => {
                        // Saturating: "very many" is right for has-any-configured.
                        let configured_count =
                            u32::try_from(items.iter().filter(|item| item.is_configured).count())
                                .unwrap_or(u32::MAX);
                        let resume_account_id = resume_account(&items, selected);
                        let ids: Vec<u32> = items.iter().map(|item| item.account_id).collect();
                        reconcile_accounts(&mut this.borrow_mut().account_list.borrow_mut(), items);
                        if this.borrow().profile_count != configured_count {
                            this.borrow_mut().profile_count = configured_count;
                            this.borrow().profile_count_changed();
                        }
                        this.borrow().apply_settings(&ids);
                        this.borrow()
                            .accounts_refreshed(configured_count, resume_account_id);
                    }
                    Err(err) => this.borrow().account_error(err.into()),
                }
            },
        );

        runtime.spawn(async move {
            let result = async {
                // Upstream `Account`: `kind` "Configured"/"Unconfigured", camelCase.
                let accounts: Vec<serde_json::Value> = rpc
                    .call_unit("get_all_accounts")
                    .await
                    .map_err(|err| err.to_string())?;
                // Core's selected profile, on disk. Null if never selected.
                let selected: Option<u32> = rpc
                    .call_unit("get_selected_account_id")
                    .await
                    .unwrap_or(None);
                let mut items: Vec<AccountItem> = accounts
                    .iter()
                    .filter_map(|account| {
                        Some(AccountItem {
                            account_id: json::u32_opt(account, "id")?,
                            display_name: json::text(account, "displayName"),
                            // Filled below (`own_address`).
                            addr: QString::default(),
                            is_configured: json::str_at(account, "kind") == "Configured",
                            avatar_path: json::text(account, "profileImage"),
                            color: json::text(account, "color"),
                            unread_count: 0,
                        })
                    })
                    .collect();
                // Two calls per configured profile: address, badge.
                for item in items.iter_mut().filter(|item| item.is_configured) {
                    if let Some(addr) = own_address(&rpc, item.account_id).await {
                        item.addr = addr.into();
                    }
                    item.unread_count = fresh_count(&rpc, item.account_id).await;
                }
                Ok::<_, String>((items, selected))
            }
            .await;
            done(result);
        });
    }

    /// Configured, per last read?
    pub fn is_configured_account(&self, account_id: u32) -> bool {
        self.account_list
            .borrow()
            .iter()
            .any(|row| row.account_id == account_id && row.is_configured)
    }

    /// Tell core shown profile.
    pub fn select_account(&mut self, account_id: u32) {
        if account_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = self.connection() else {
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let failed = queued_callback(move |err: String| {
            if let Some(this) = ptr.as_pinned() {
                this.borrow().account_error(err.into());
            }
        });
        runtime.spawn(async move {
            if let Err(err) = rpc.call::<_, ()>("select_account", (account_id,)).await {
                log_line!("piirit: select_account: {err:#}");
                failed(err.to_string());
            }
        });
    }

    /// Re-read profile's unread count into its row; asks mid-read rerun after.
    pub fn refresh_unread(&self, account_id: u32) {
        if account_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = self.connection() else {
            return;
        };
        {
            let mut reads = self.unread_reads.borrow_mut();
            if let Some(again) = reads.get_mut(&account_id) {
                *again = true;
                return;
            }
            reads.insert(account_id, false);
        }
        let ptr: QPointer<Self> = QPointer::from(self);
        let done = queued_callback(move |count: u32| {
            let Some(this) = ptr.as_pinned() else { return };
            let this_ref = this.borrow();
            {
                let mut rows = this_ref.account_list.borrow_mut();
                // Read first: iterator borrows rows.
                let changed = rows
                    .iter()
                    .enumerate()
                    .find(|(_, row)| row.account_id == account_id && row.unread_count != count)
                    .map(|(index, row)| (index, row.clone()));
                if let Some((index, mut row)) = changed {
                    row.unread_count = count;
                    rows.change_line(index, row);
                }
            }
            let again = this_ref
                .unread_reads
                .borrow_mut()
                .remove(&account_id)
                .unwrap_or(false);
            if again {
                this_ref.refresh_unread(account_id);
            }
        });
        runtime.spawn(async move {
            done(fresh_count(&rpc, account_id).await);
        });
    }

    /// Resume IO, one configured account.
    pub fn start_account_io(&mut self, account_id: u32) {
        // Remembered before call: restart must resume what was asked.
        self.io_accounts.insert(account_id);
        let Some((rpc, runtime)) = self.connection() else {
            self.io_started(account_id, false, QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: (u32, Result<(), String>)| {
            let Some(this) = ptr.as_pinned() else { return };
            let (account_id, result) = result;
            match result {
                Ok(()) => this
                    .borrow()
                    .io_started(account_id, true, QString::default()),
                Err(err) => this.borrow().io_started(account_id, false, err.into()),
            }
        });

        runtime.spawn(async move {
            let result = start_io(&rpc, Some(account_id)).await;
            done((account_id, result));
        });
    }

    /// Resume IO, all configured accounts.
    pub fn start_all_account_io(&mut self) {
        // Remembered before call, as above.
        self.io_all = true;
        crate::webxdc_realtime::set_paused(false);
        let Some((rpc, runtime)) = self.connection() else {
            self.io_started(0, false, QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => this.borrow().io_started(0, true, QString::default()),
                Err(err) => this.borrow().io_started(0, false, err.into()),
            }
        });

        runtime.spawn(async move {
            done(start_io(&rpc, None).await);
            crate::webxdc_realtime::settle_all().await;
        });
    }

    /// Stop IO for all accounts.
    pub fn stop_all_account_io(&mut self) {
        // Forgotten before call: offline restart must not run IO.
        self.io_all = false;
        self.io_accounts.clear();
        crate::webxdc_realtime::set_paused(true);
        let Some((rpc, runtime)) = self.connection() else {
            self.io_stopped(false, QString::from("not started"));
            return;
        };

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |result: Result<(), String>| {
            let Some(this) = ptr.as_pinned() else { return };
            match result {
                Ok(()) => this.borrow().io_stopped(true, QString::default()),
                Err(err) => this.borrow().io_stopped(false, err.into()),
            }
        });

        runtime.spawn(async move {
            let stopped = crate::webxdc_realtime::stop_io(&rpc).await;
            done(stopped.map_err(|err| err.to_string()));
        });
    }

    /// See field `set_live_away`.
    pub fn set_live_away(&mut self, away: bool) {
        crate::webxdc_realtime::set_away(away);
        let Some((rpc, runtime)) = self.connection() else {
            return;
        };
        runtime.spawn(async move {
            if away {
                crate::webxdc_realtime::rest(&rpc).await;
            } else {
                crate::webxdc_realtime::settle_all().await;
            }
        });
    }

    /// Network hint. Best effort; dropped before core up.
    pub fn maybe_network(&mut self) {
        let Some((rpc, runtime)) = self.connection() else {
            return;
        };
        runtime.spawn(async move {
            rpc.call_unit::<()>("maybe_network").await.ok();
        });
    }

    /// Whether app's installed files are newer than running app.
    pub fn was_updated(&self) -> bool {
        crate::update::replaced()
    }

    /// `dcaccount:` payload, default chatmail server.
    pub fn default_provider_qr(&mut self) -> QString {
        QString::from(DEFAULT_PROVIDER_QR)
    }

    /// Create profile on chatmail, or core-picked relays (`init_transports`).
    pub fn create_profile(&mut self, display_name: QString, provider_qr: QString) {
        let transport = match provider_qr.to_string() {
            qr if qr.is_empty() => Transport::Automatic,
            qr => Transport::Qr(qr),
        };
        self.begin_profile(display_name.to_string(), transport);
    }

    /// Create profile on existing mailbox: `addr` and `password` only (docs/PROJECT.md).
    pub fn create_profile_with_email(
        &mut self,
        display_name: QString,
        addr: QString,
        password: QString,
    ) {
        self.begin_profile(
            display_name.to_string(),
            Transport::Mailbox {
                addr: addr.to_string(),
                password: password.to_string(),
            },
        );
    }

    /// Shared start of `create_profile*`.
    fn begin_profile(&mut self, display_name: String, transport: Transport) {
        let Some((rpc, runtime)) = self.connection() else {
            self.profile_error(QString::from("not started"));
            return;
        };
        let attempt = self.attempts.begin(self.deadline());
        let done = self.profile_callback(attempt.id());
        let task_runtime = runtime.clone();
        runtime.spawn(async move {
            done(
                attempt
                    .run(&task_runtime, rpc, display_name, transport)
                    .await,
            );
        });
    }

    /// Abort attempt: answers ignored; core process stopped for held accounts.
    pub fn cancel_ongoing(&mut self) {
        let held = self.attempts.cancel();
        let Some((rpc, runtime)) = self.connection() else {
            return;
        };
        runtime.spawn(async move {
            // Fire and forget: UI reacts to `ConfigureProgress(0)`.
            for account_id in held {
                rpc.call::<_, ()>("stop_ongoing_process", (account_id,))
                    .await
                    .ok();
            }
        });
    }

    /// Take over from device showing `qr_text`.
    pub fn restore_from_device(&mut self, qr_text: QString) {
        self.begin_restore(Source::Device(qr_text.to_string()));
    }

    /// Take over from backup at `path`.
    pub fn restore_from_file(&mut self, path: QString) {
        self.begin_restore(Source::File(path.to_string()));
    }

    /// Shared start of `restore_from_*`: one attempt at a time with signups.
    fn begin_restore(&mut self, source: Source) {
        let Some((rpc, runtime)) = self.connection() else {
            self.restore_failed(QString::from("not started"));
            return;
        };
        let attempt = self.attempts.begin(signup::TRANSFER_DEADLINE);
        let done = self.restore_callback(attempt.id());
        let task_runtime = runtime.clone();
        runtime.spawn(async move {
            done(attempt.restore(&task_runtime, rpc, source).await);
        });
    }

    /// Add relay from `dcaccount:` to `account_id`. One attempt at a time, as signups.
    pub fn add_relay(&mut self, account_id: u32, provider_qr: QString) {
        if account_id == 0 {
            self.relay_error(QString::from("no profile to add a relay to"));
            return;
        }
        let Some((rpc, runtime)) = self.connection() else {
            self.relay_error(QString::from("not started"));
            return;
        };
        let attempt = self.attempts.begin(self.deadline());
        // Before task: same-turn Cancel finds account.
        attempt.hold(account_id);
        let done = self.relay_callback(attempt.id());
        let task_runtime = runtime.clone();
        let transport = Transport::Qr(provider_qr.to_string());
        runtime.spawn(async move {
            done(
                attempt
                    .add_transport(&task_runtime, rpc, account_id, transport)
                    .await,
            );
        });
    }

    /// Relay timeout: `profile_timeout` if set, else thirty seconds.
    fn deadline(&self) -> Duration {
        match self.profile_timeout {
            0 => signup::DEADLINE,
            seconds => Duration::from_secs(u64::from(seconds)),
        }
    }

    /// Completion of `check_qr`.
    fn qr_callback(&self) -> impl Fn((u32, Result<serde_json::Value, String>)) {
        let ptr: QPointer<Self> = QPointer::from(self);
        queued_callback(move |result: (u32, Result<serde_json::Value, String>)| {
            let Some(this) = ptr.as_pinned() else { return };
            let (account_id, result) = result;
            match result {
                Ok(qr) => {
                    let kind = match json::str_at(&qr, "kind") {
                        "" => "unknown".to_owned(),
                        kind => kind.to_owned(),
                    };
                    let payload = serde_json::to_string(&qr).unwrap_or_default();
                    this.borrow()
                        .qr_checked(account_id, kind.into(), payload.into());
                }
                Err(err) => this.borrow().qr_error(err.into()),
            }
        })
    }

    /// Completion of `create_profile*`. Stale profile (relay answered after cancel) removed, not
    /// announced: else app opens on it next start.
    fn profile_callback(&self, attempt: u64) -> impl Fn(Outcome) {
        let ptr: QPointer<Self> = QPointer::from(self);
        queued_callback(move |outcome: Outcome| {
            let Some(this) = ptr.as_pinned() else { return };
            let wanted = this.borrow().attempts.is_current(attempt);
            match outcome {
                Outcome::Created(account_id) if wanted => {
                    this.borrow().profile_created(account_id);
                }
                Outcome::Created(account_id) => {
                    if let Some((rpc, runtime)) = this.borrow().connection() {
                        runtime.spawn(async move { signup::discard(&rpc, account_id).await });
                    }
                }
                Outcome::Failed(err) if wanted => this.borrow().profile_error(err.into()),
                Outcome::TimedOut(seconds) if wanted => {
                    this.borrow().profile_timed_out(seconds);
                }
                Outcome::Failed(_) | Outcome::TimedOut(_) => {}
            }
        })
    }

    /// Completion of `add_relay`. Not undone when stale.
    fn relay_callback(&self, attempt: u64) -> impl Fn(Outcome) {
        let ptr: QPointer<Self> = QPointer::from(self);
        queued_callback(move |outcome: Outcome| {
            let Some(this) = ptr.as_pinned() else { return };
            if !this.borrow().attempts.is_current(attempt) {
                return;
            }
            match outcome {
                Outcome::Created(account_id) => this.borrow().relay_added(account_id),
                Outcome::Failed(err) => this.borrow().relay_error(err.into()),
                Outcome::TimedOut(seconds) => this.borrow().relay_timed_out(seconds),
            }
        })
    }

    /// Completion of `restore_from_*`: stale profile removed. Starts IO here (import leaves none
    /// running) and repopulates list (page may be gone).
    fn restore_callback(&self, attempt: u64) -> impl Fn(Taken) {
        let ptr: QPointer<Self> = QPointer::from(self);
        queued_callback(move |taken: Taken| {
            let Some(this) = ptr.as_pinned() else { return };
            let wanted = this.borrow().attempts.is_current(attempt);
            match taken {
                Taken::Done(account_id) if wanted => {
                    if let Some((rpc, runtime)) = this.borrow().connection() {
                        runtime.spawn(async move {
                            if let Err(err) = start_io(&rpc, Some(account_id)).await {
                                log_line!("piirit: starting IO for a restored profile: {err}");
                            }
                        });
                    }
                    this.borrow_mut().refresh_accounts();
                    this.borrow().profile_restored(account_id);
                }
                Taken::Done(account_id) => {
                    if let Some((rpc, runtime)) = this.borrow().connection() {
                        runtime.spawn(async move { signup::discard(&rpc, account_id).await });
                    }
                }
                Taken::Refused(reason) if wanted => {
                    this.borrow().restore_refused(reason.into());
                }
                Taken::Failed(err) if wanted => this.borrow().restore_failed(err.into()),
                Taken::Refused(_) | Taken::Failed(_) => {}
            }
        })
    }

    /// Transport and runtime, once [`DeltaChatCore::start`] done.
    fn connection(&self) -> Option<(Arc<RpcClient>, CoreRuntime)> {
        Some((self.rpc.clone()?, self.runtime.clone()?))
    }

    /// Keep stock strings; hand to running server.
    pub fn set_stock_strings(&mut self, strings_json: QString) {
        let strings = match parse_stock_strings(&strings_json.to_string()) {
            Ok(strings) => strings,
            Err(err) => {
                self.core_error(format!("stock strings: {err}").into());
                return;
            }
        };
        *self
            .stock_strings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = strings;
        let Some((rpc, runtime)) = self.connection() else {
            return;
        };
        let stock = Arc::clone(&self.stock_strings);
        runtime.spawn(async move {
            send_stock_strings(&rpc, &stock).await;
        });
    }

    /// Classify QR via core.
    pub fn check_qr(&mut self, account_id: u32, qr_content: QString) {
        let Some((rpc, runtime)) = self.connection() else {
            self.qr_error(QString::from("not started"));
            return;
        };

        let done = self.qr_callback();

        let qr_content = qr_content.to_string();
        runtime.spawn(async move {
            let result = rpc
                .call::<_, serde_json::Value>("check_qr", (account_id, qr_content))
                .await
                .map_err(|err| err.to_string());
            done((account_id, result));
        });
    }
}

/// `deltachat_core_version` out of `get_system_info` JSON, `v` dropped; empty if absent.
fn core_version_of(info: &str) -> String {
    serde_json::from_str::<BTreeMap<String, String>>(info)
        .ok()
        .and_then(|map| map.get("deltachat_core_version").cloned())
        .map(|version| version.trim_start_matches('v').to_owned())
        .unwrap_or_default()
}

/// Read `set_stock_strings` input: id to text. Non-numeric key: error, not skipped.
fn parse_stock_strings(text: &str) -> Result<BTreeMap<u32, String>, String> {
    let map: BTreeMap<String, String> =
        serde_json::from_str(text).map_err(|err| err.to_string())?;
    map.into_iter()
        .map(|(id, value)| {
            id.parse::<u32>()
                .map(|id| (id, value))
                .map_err(|err| format!("{id:?} is not a stock string id: {err}"))
        })
        .collect()
}

/// Hand core stock strings. Refusal: core keeps English; stderr line only.
async fn send_stock_strings(rpc: &RpcClient, stock: &StockStrings) {
    let strings = stock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if strings.is_empty() {
        return;
    }
    if let Err(err) = rpc.call::<_, ()>("set_stock_strings", (strings,)).await {
        log_line!("piirit: the core refused the stock strings: {err:#}");
    }
}

/// One settings job: runs with server's client, finished before next starts.
type ConfigJob = Box<
    dyn FnOnce(Arc<RpcClient>) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>
        + Send,
>;

/// Feeds the task running [`ConfigJob`]s in order. Dropped: task ends after jobs queued.
type ConfigLane = tokio::sync::mpsc::UnboundedSender<(ConfigJob, Working)>;

/// Id of every account core has, configured or not.
async fn account_ids(rpc: &RpcClient) -> Result<Vec<u32>, String> {
    rpc.call_unit::<Vec<serde_json::Value>>("get_all_accounts")
        .await
        .map(|accounts| {
            accounts
                .iter()
                .filter_map(|account| json::u32_opt(account, "id"))
                .collect()
        })
        .map_err(|err| err.to_string())
}

/// Own address: own contact's (id 1), core 2.66+ first relay's. Account list lacks it since
/// 2.61; `configured_addr` gone in 2.66. `None` if core can't say (no relay yet).
pub(crate) async fn own_address(rpc: &RpcClient, account_id: u32) -> Option<String> {
    rpc.call::<_, serde_json::Value>("get_contact", (account_id, 1_u32))
        .await
        .ok()
        .map(|contact| json::str_at(&contact, "address").to_owned())
        .filter(|addr| !addr.is_empty())
}

/// Unread messages across account's chats, via `get_fresh_msgs`, as reference clients badge.
/// Muted out; uncountable: zero.
async fn fresh_count(rpc: &RpcClient, account_id: u32) -> u32 {
    rpc.call::<_, Vec<u32>>("get_fresh_msgs", (account_id,))
        .await
        .map_or(0, |ids| u32::try_from(ids.len()).unwrap_or(u32::MAX))
}

/// Start IO for one account, or `None` for all.
async fn start_io(rpc: &RpcClient, account_id: Option<u32>) -> Result<(), String> {
    match account_id {
        Some(account_id) => rpc.call::<_, ()>("start_io", (account_id,)).await,
        None => rpc.call_unit::<()>("start_io_for_all_accounts").await,
    }
    .map_err(|err| err.to_string())
}

/// Profile to open on: core's selected (last shown, kept across runs) if configured, else first
/// configured, else 0.
fn resume_account(items: &[AccountItem], selected: Option<u32>) -> u32 {
    let usable = |item: &&AccountItem| item.is_configured;
    selected
        .and_then(|id| {
            items
                .iter()
                .filter(usable)
                .find(|item| item.account_id == id)
        })
        .or_else(|| items.iter().find(usable))
        .map_or(0, |item| item.account_id)
}

/// `reset_data` destroys delegates, and Silica remorse countdown for deletion lives on row: reset
/// killed other pending deletions. Rows edited in place instead.
fn reconcile_accounts(rows: &mut AccountListModel, wanted: Vec<AccountItem>) {
    reconcile_rows(rows, wanted, |item| item.account_id);
}

/// Remove, insert, change rows until `rows` holds `wanted`, matched by `id`.
pub(crate) fn reconcile_rows<T, K>(
    rows: &mut SimpleListModel<T>,
    wanted: Vec<T>,
    id: impl Fn(&T) -> K,
) where
    T: SimpleListItem + PartialEq,
    K: Ord,
{
    // Nothing to keep: one reset is cheaper.
    if rows.iter().next().is_none() {
        rows.reset_data(wanted);
        return;
    }
    let wanted_ids: BTreeSet<K> = wanted.iter().map(&id).collect();
    let gone: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| !wanted_ids.contains(&id(row)))
        .map(|(index, _)| index)
        .collect();
    // Backwards: indices stay valid.
    for index in gone.into_iter().rev() {
        rows.remove(index);
    }
    let count = wanted.len();
    for (index, item) in wanted.into_iter().enumerate() {
        // Read first: iterator borrows rows.
        let current = rows.iter().nth(index).map(&id);
        match current {
            Some(current) if current == id(&item) => {
                if rows[index] != item {
                    rows.change_line(index, item);
                }
            }
            _ => rows.insert(index, item),
        }
    }
    // Only reorder leaves rows past end.
    while rows.iter().count() > count {
        rows.remove(count);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{
        core_version_of, files_in, in_rounds, is_relayed, last_words, reconcile_accounts,
        restart_delay, resume_account, server_path, AccountItem, AccountListModel, BUNDLED_SERVER,
        HANDLED_EVENT_KINDS, RESTART_DELAY_MAX, RESTART_DELAY_MIN, RESTART_LIMIT,
    };

    #[test]
    fn the_core_log_stays_on_the_tokio_side_and_the_rest_crosses() {
        for kind in ["Info", "Warning", "SmtpConnected", "ImapConnected", ""] {
            assert!(!is_relayed(kind), "{kind:?} would cross for nothing");
        }
        // Read by `core_event` or `relay`.
        for kind in HANDLED_EVENT_KINDS.iter().chain(&[
            "Error",
            "ConfigureProgress",
            "ImexProgress",
            "IncomingMsgBunch",
        ]) {
            assert!(is_relayed(kind), "{kind:?} would never reach the app");
        }
    }

    #[test]
    fn a_big_folder_is_not_read_on_a_worker() {
        thread_local!(static WORKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        WORKER.set(true);
        let dir = std::env::temp_dir().join(format!("piirit-files-in-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("folder");
        for name in ["old.jpg", "new.jpg"] {
            std::fs::write(dir.join(name), "x").expect("file");
        }
        let folder = dir.to_string_lossy().into_owned();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .build()
            .expect("runtime");
        let files = runtime.block_on(async {
            // Only blocking thread taken: a scan that goes on is on the worker.
            let (free, taken) = std::sync::mpsc::channel::<()>();
            tokio::task::spawn_blocking(move || taken.recv().ok());
            let scan = tokio::spawn(files_in(folder.clone(), |file| {
                assert!(!WORKER.get(), "file checked on a worker");
                file.ends_with("new.jpg")
            }));
            for _ in 0..10 {
                tokio::task::yield_now().await;
            }
            assert!(!scan.is_finished(), "folder read on a worker");
            drop(free);
            scan.await.expect("scan")
        });
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(files, [format!("{folder}/new.jpg")]);
    }

    #[test]
    fn what_arrives_during_a_round_shares_the_next() {
        let (send, arriving) = tokio::sync::mpsc::unbounded_channel();
        send.send(0).expect("sent");
        let send = std::cell::RefCell::new(Some(send));
        let rounds = std::cell::RefCell::new(Vec::new());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        runtime.block_on(in_rounds(arriving, |round| {
            rounds.borrow_mut().push(round);
            let send = send.take();
            async move {
                if let Some(send) = send {
                    (0..300).for_each(|n| send.send(n % 3).expect("sent"));
                }
            }
        }));
        assert_eq!(
            rounds.into_inner(),
            [BTreeSet::from([0]), BTreeSet::from([0, 1, 2])]
        );
    }

    #[test]
    fn the_core_version_is_read_without_its_v() {
        let info = r#"{"arch":"64","deltachat_core_version":"v2.68.0","level":"awesome"}"#;
        assert_eq!(core_version_of(info), "2.68.0");
        // Older or odd core: nothing shown, not a wrong number.
        assert_eq!(core_version_of(r#"{"name":"fake"}"#), "");
        assert_eq!(core_version_of("not json"), "");
    }

    fn account(id: u32, name: &str) -> AccountItem {
        AccountItem {
            account_id: id,
            display_name: name.into(),
            is_configured: true,
            ..AccountItem::default()
        }
    }

    fn ids(rows: &AccountListModel) -> Vec<(u32, String)> {
        rows.iter()
            .map(|row| (row.account_id, row.display_name.to_string()))
            .collect()
    }

    #[test]
    fn a_refresh_removes_inserts_and_changes_rows_where_they_stand() {
        let mut rows = AccountListModel::default();
        reconcile_accounts(
            &mut rows,
            vec![account(1, "a"), account(2, "b"), account(3, "c")],
        );
        assert_eq!(
            ids(&rows),
            vec![(1, "a".into()), (2, "b".into()), (3, "c".into())]
        );
        // One gone, one renamed, one new.
        reconcile_accounts(
            &mut rows,
            vec![account(1, "ada"), account(3, "c"), account(4, "d")],
        );
        assert_eq!(
            ids(&rows),
            vec![(1, "ada".into()), (3, "c".into()), (4, "d".into())]
        );
        // Ends with exactly wanted rows.
        reconcile_accounts(&mut rows, vec![account(4, "d"), account(1, "ada")]);
        assert_eq!(ids(&rows), vec![(4, "d".into()), (1, "ada".into())]);
        reconcile_accounts(&mut rows, Vec::new());
        assert_eq!(ids(&rows), Vec::<(u32, String)>::new());
    }

    #[test]
    fn the_app_comes_back_to_the_selected_profile_when_it_is_usable() {
        let unconfigured = AccountItem {
            account_id: 3,
            is_configured: false,
            ..AccountItem::default()
        };
        let items = vec![account(1, "a"), account(2, "b"), unconfigured];
        // Core's selected profile wins.
        assert_eq!(resume_account(&items, Some(2)), 2);
        assert_eq!(resume_account(&items, Some(1)), 1);
        // Nothing selected, gone, or unfinished: first that works.
        assert_eq!(resume_account(&items, None), 1);
        assert_eq!(resume_account(&items, Some(9)), 1);
        assert_eq!(resume_account(&items, Some(3)), 1);
        // Nothing usable: nothing to return to.
        assert_eq!(resume_account(&[], Some(1)), 0);
        assert_eq!(resume_account(&items[2..], None), 0);
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_server_is_the_flag_then_the_environment_then_the_bundle() {
        assert_eq!(
            server_path(args(&["--rpc-server", "/x/server"]), Some("/env".into())),
            "/x/server"
        );
        assert_eq!(
            server_path(args(&["--rpc-server=/y/server"]), None),
            "/y/server"
        );
        // Invoker's own args are not a server.
        assert_eq!(
            server_path(
                args(&["-prestart", "--type=silica-qt5"]),
                Some("/env".into())
            ),
            "/env"
        );
        assert_eq!(server_path(args(&[]), None), BUNDLED_SERVER);
    }

    #[test]
    fn the_server_is_never_looked_up_on_path() {
        // Bare name would go to PATH, which gets mail password.
        for env in [None, Some(String::new())] {
            let path = server_path(args(&["--rpc-server"]), env);
            assert!(path.starts_with('/'), "{path:?} would be looked up on PATH");
        }
    }

    #[test]
    fn last_words_keep_the_tail_and_say_nothing_for_silence() {
        assert_eq!(last_words(&[]), None);
        let lines: Vec<String> = (1..=7).map(|n| format!("line {n}")).collect();
        let words = last_words(&lines).unwrap_or_default();
        assert!(words.ends_with("line 3 | line 4 | line 5 | line 6 | line 7"));
        assert!(!words.contains("line 2"));
    }

    #[test]
    fn the_backoff_doubles_and_then_stops_doubling() {
        assert_eq!(restart_delay(0), RESTART_DELAY_MIN);
        assert_eq!(restart_delay(1), RESTART_DELAY_MIN * 2);
        assert_eq!(restart_delay(2), RESTART_DELAY_MIN * 4);
        assert_eq!(restart_delay(5), RESTART_DELAY_MAX);
        // Later attempts wait ceiling; no overflow panic.
        assert_eq!(restart_delay(RESTART_LIMIT), RESTART_DELAY_MAX);
        assert_eq!(restart_delay(u32::MAX), RESTART_DELAY_MAX);
    }

    #[test]
    fn giving_up_takes_longer_than_anything_transient() {
        let total: std::time::Duration = (0..RESTART_LIMIT).map(restart_delay).sum();
        assert!(
            total >= std::time::Duration::from_secs(180),
            "the app gives up after {total:?}, which is not long enough to \
             outlast a phone that is briefly out of memory"
        );
    }
}
