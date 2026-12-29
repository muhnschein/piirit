//! What bubbles show of sounds beyond core's word: loudness bars, exact length, played here or
//! not. Files are decoded on the phone, one at a time, once per message (`store`).

pub(crate) mod drawing;
mod shape;
mod store;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use deltachat_jsonrpc::log_to_stderr;
use qmetaobject::*;

use shape::Shape;
use store::Store;

/// Profile, message.
type Key = (u32, u32);
type Task = Box<dyn FnOnce(&Store) + Send>;

/// Sounds waiting to be read. More is rows flicked past: oldest goes, asks again when back.
const MOST_WAITING: usize = 16;

/// App's one keeper of sound shapes and heard marks (`components/SoundKeeper.qml`).
#[derive(QObject, Default)]
pub struct SoundFacts {
    base: qt_base_class!(trait QObject),

    /// Ask for message's sound; answer by `known`, now or later. `sent`: Unix seconds.
    pub look:
        qt_method!(fn(&mut self, account_id: u32, message_id: u32, file_path: QString, sent: i64)),
    /// Played: `known` again, now heard.
    pub mark_heard: qt_method!(fn(&mut self, account_id: u32, message_id: u32)),
    /// A sound's bars (`'0'`..`'o'` each; empty: not read yet, or can't be), length (ms; 0
    /// unknown) and whether it was played on this phone.
    pub known: qt_signal!(
        account_id: u32, message_id: u32, bars: QString, duration_ms: u32, heard: bool
    ),
    /// Message deleted.
    pub gone: qt_signal!(account_id: u32, message_id: u32),
    /// App on screen: files are read only then.
    pub active: qt_property!(bool; WRITE set_active),
    /// Core event, wired from QML like other models.
    pub handle_event:
        qt_method!(fn(&mut self, context_id: u32, kind: QString, payload_json: QString)),

    /// Store's own thread: `SQLite` blocks on disk.
    store: Option<mpsc::Sender<Task>>,
    /// Told this run: shape once read, heard.
    seen: BTreeMap<Key, (Option<Shape>, bool)>,
    /// Asked of store, not answered.
    asked: BTreeSet<Key>,
    /// To be read, newest ask last and first served.
    waiting: Vec<(Key, PathBuf)>,
    /// One being read.
    reading: Option<Key>,
    /// Rows of messages gone while app was closed dropped.
    swept: bool,
}

impl SoundFacts {
    /// Ask for message's sound.
    pub fn look(&mut self, account_id: u32, message_id: u32, file_path: QString, sent: i64) {
        let key = (account_id, message_id);
        let path = PathBuf::from(file_path.to_string());
        if self.asked.contains(&key) {
            return;
        }
        if self.seen.contains_key(&key) {
            self.tell(key);
            self.queue(key, path);
            return;
        }
        self.asked.insert(key);
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let answer = queued_callback(move |(shape, heard): (Option<Shape>, bool)| {
            let Some(this) = ptr.as_pinned() else { return };
            this.borrow_mut().found(key, shape, heard, path.clone());
        });
        self.ask(move |store| {
            let shape = store.shape(account_id, message_id);
            let heard = store.heard(account_id, message_id, sent);
            // Unreadable store: no mark rather than a wrong one.
            answer((logged(shape).flatten(), logged(heard).unwrap_or(true)));
        });
    }

    /// Store answered.
    fn found(&mut self, key: Key, shape: Option<Shape>, heard: bool, path: PathBuf) {
        // Deleted meanwhile.
        if !self.asked.remove(&key) {
            return;
        }
        // Played while store looked.
        let heard = heard || self.seen.get(&key).is_some_and(|(_, heard)| *heard);
        self.seen.insert(key, (shape, heard));
        self.tell(key);
        self.queue(key, path);
    }

    fn tell(&self, key: Key) {
        if let Some((shape, heard)) = self.seen.get(&key) {
            let shape = shape.clone().unwrap_or_default();
            self.known(key.0, key.1, shape.bars.into(), shape.ms, *heard);
        }
    }

    fn queue(&mut self, key: Key, path: PathBuf) {
        let read = self
            .seen
            .get(&key)
            .is_some_and(|(shape, _)| shape.is_some());
        if read || self.reading == Some(key) {
            return;
        }
        self.waiting.retain(|(other, _)| *other != key);
        self.waiting.push((key, path));
        if self.waiting.len() > MOST_WAITING {
            self.waiting.remove(0);
        }
        self.read_next();
    }

    fn read_next(&mut self) {
        if !self.active || self.reading.is_some() {
            return;
        }
        let Some((key, path)) = self.waiting.pop() else {
            return;
        };
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |(shape, there): (Option<Shape>, bool)| {
            let Some(this) = ptr.as_pinned() else { return };
            this.borrow_mut().read(key, shape, there);
        });
        let started = std::thread::Builder::new()
            .name("piirit-sound-shape".to_owned())
            .spawn(move || {
                let shape = shape::measure(&path);
                done((shape.ok(), path.is_file()));
            });
        match started {
            Ok(_) => self.reading = Some(key),
            Err(err) => log_to_stderr(format_args!("piirit: could not read a sound: {err}")),
        }
    }

    /// File read; `shape` none: unreadable, or not `there` (core takes files away).
    fn read(&mut self, key: Key, shape: Option<Shape>, there: bool) {
        self.reading = None;
        // Not in `seen`: deleted meanwhile.
        if let Some((kept, _)) = self.seen.get_mut(&key).filter(|_| there) {
            // Unreadable: no second try this run. Next one may have memory, a newer decoder.
            *kept = Some(shape.clone().unwrap_or_default());
            if let Some(shape) = shape {
                self.ask(move |store| {
                    logged(store.keep(key.0, key.1, &shape));
                });
            }
            self.tell(key);
        }
        self.read_next();
    }

    fn set_active(&mut self, active: bool) {
        self.active = active;
        self.read_next();
    }

    /// Mark message played.
    pub fn mark_heard(&mut self, account_id: u32, message_id: u32) {
        let key = (account_id, message_id);
        let (_, heard) = self.seen.entry(key).or_default();
        if std::mem::replace(heard, true) {
            return;
        }
        self.ask(move |store| {
            logged(store.mark_heard(account_id, message_id));
        });
        self.tell(key);
    }

    /// Core event.
    pub fn handle_event(&mut self, context_id: u32, kind: QString, payload_json: QString) {
        // Core talks: its dir is there. Opened at once, so nothing received later passes for
        // sent before the first start.
        if self.store.is_none() {
            self.store = start_store();
        }
        if !self.swept {
            self.swept = self.sweep();
        }
        if kind.to_string() != "MsgDeleted" {
            return;
        }
        let payload: serde_json::Value =
            serde_json::from_str(&payload_json.to_string()).unwrap_or_default();
        let msg = crate::json::u32_at(&payload, "msgId");
        if msg == 0 {
            return;
        }
        let key = (context_id, msg);
        self.seen.remove(&key);
        self.asked.remove(&key);
        self.waiting.retain(|(other, _)| *other != key);
        self.ask(move |store| {
            logged(store.delete(context_id, msg));
        });
        self.gone(context_id, msg);
    }

    /// Forget messages gone without `MsgDeleted`: with their chat, their profile, or while app
    /// was closed. False: no core to ask.
    fn sweep(&self) -> bool {
        let (Some((rpc, runtime)), Some(store)) = (crate::core::connection(), self.store.clone())
        else {
            return false;
        };
        runtime.spawn(async move {
            let (answer, kept) = tokio::sync::oneshot::channel();
            store
                .send(Box::new(move |store| {
                    answer.send(logged(store.messages())).ok();
                }))
                .ok();
            let kept = kept.await.ok().flatten().unwrap_or_default();
            let gone = crate::core::gone_messages(&rpc, &kept).await;
            store
                .send(Box::new(move |store| {
                    for (account, msg) in gone {
                        logged(store.delete(account, msg));
                    }
                }))
                .ok();
        });
        true
    }

    /// Run `task` on store's thread, started on first use.
    fn ask(&mut self, task: impl FnOnce(&Store) + Send + 'static) {
        if self.store.is_none() {
            self.store = start_store();
        }
        if let Some(store) = &self.store {
            // Thread gone: store unusable, logged at open.
            store.send(Box::new(task)).ok();
        }
    }
}

fn start_store() -> Option<mpsc::Sender<Task>> {
    let (tasks, receive) = mpsc::channel::<Task>();
    std::thread::Builder::new()
        .name("piirit-sounds".to_owned())
        .spawn(move || {
            let opened = crate::transcripts::data_path()
                .ok_or_else(|| "neither XDG_DATA_HOME nor HOME is set".to_owned())
                .and_then(|dir| {
                    Store::open(&dir.join("sounds.sqlite"), now()).map_err(|err| err.to_string())
                })
                .or_else(|err| {
                    log_to_stderr(format_args!(
                        "piirit: sounds.sqlite unusable, kept in memory only: {err}"
                    ));
                    Store::open_in_memory(now())
                });
            let Some(store) = logged(opened) else { return };
            while let Ok(task) = receive.recv() {
                task(&store);
            }
        })
        .map_err(|err| {
            log_to_stderr(format_args!(
                "piirit: could not start the sound store: {err}"
            ));
        })
        .ok()?;
    Some(tasks)
}

fn logged<T>(result: rusqlite::Result<T>) -> Option<T> {
    result
        .map_err(|err| log_to_stderr(format_args!("piirit: sound store: {err}")))
        .ok()
}

/// Unix seconds.
fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or(0)
}
