//! Reader's sticker collection: received stickers kept for sending.
//!
//! Lives in core's sticker folder (`misc_get_sticker_folder`, per profile, not in backups), one
//! folder per pack, as Delta Chat Desktop's. Only folder is asked of core: its
//! `misc_save_sticker` names files by message (same sticker twice), refuses a second add;
//! `misc_get_stickers` hides `.jpg`, which Delta Chat iOS sends.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use qmetaobject::*;

use crate::chat::local_path;
use crate::core::{connection, reconcile_rows};
use crate::models::{StickerItem, StickerListModel};
use crate::transports::row_id;
use crate::{reasons, saver};

/// Pack own additions go to. Not translated: language change would start a second one.
const PACK: &str = "saved";

/// Held over change, its listing and report: last listing to arrive has every change.
static CHANGING: Mutex<()> = Mutex::new(());

/// Stickers of one profile, newest first.
///
/// ```qml
/// StickerCollection { id: stickers; account_id: page.accountId; onAdded: page.say(qsTr("Saved")) }
/// MenuItem { onClicked: stickers.add(fileUrl) }
/// ```
#[derive(QObject, Default)]
pub struct StickerCollection {
    base: qt_base_class!(trait QObject),

    /// Profile. Set reloads.
    pub account_id: qt_property!(u32; WRITE set_account_id NOTIFY account_changed),
    /// Account changed.
    pub account_changed: qt_signal!(),

    /// Newest first.
    pub rows: qt_property!(RefCell<StickerListModel>; CONST),
    /// Row count; 0 hides way to them.
    pub count: qt_property!(u32; NOTIFY rows_changed),
    /// `rows` read again.
    pub rows_changed: qt_signal!(),

    /// Read folder again (core back up).
    pub reload: qt_method!(fn(&mut self)),
    /// Keep picture at `file_url`; `added` or `error`. Same picture already there: `added` too.
    pub add: qt_method!(fn(&mut self, file_url: QString)),
    /// Delete sticker by its row's `sticker_id`.
    pub remove: qt_method!(fn(&mut self, sticker_id: u32)),
    /// Sticker is in collection.
    pub added: qt_signal!(),
    /// Not added, or not removed.
    pub error: qt_signal!(message: QString),
}

/// What to do before folder is listed.
enum Change {
    None,
    Add(String),
    Remove(u32),
}

impl StickerCollection {
    /// Set profile; reload.
    pub fn set_account_id(&mut self, account_id: u32) {
        if self.account_id != account_id {
            self.account_id = account_id;
            self.account_changed();
            self.reload();
        }
    }

    /// Read folder.
    pub fn reload(&mut self) {
        self.change(Change::None);
    }

    /// Keep picture; see `add` property.
    pub fn add(&mut self, file_url: QString) {
        self.change(Change::Add(local_path(&file_url.to_string())));
    }

    /// Delete sticker; see `remove` property.
    pub fn remove(&mut self, sticker_id: u32) {
        self.change(Change::Remove(sticker_id));
    }

    fn change(&mut self, change: Change) {
        let account_id = self.account_id;
        if account_id == 0 {
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            // Reload alone: page asks again once core is up.
            if !matches!(change, Change::None) {
                self.error(QString::from("not started"));
            }
            return;
        };
        let (adding, reading) = (
            matches!(change, Change::Add(_)),
            matches!(change, Change::None),
        );
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(
            move |(result, found): (Result<(), String>, Option<Vec<PathBuf>>)| {
                let Some(this) = ptr.as_pinned() else { return };
                // Profile changed meanwhile: its own listing comes.
                if let Some(found) = found.filter(|_| this.borrow().account_id == account_id) {
                    this.borrow_mut().listed(&found);
                }
                match result {
                    Ok(()) if adding => this.borrow().added(),
                    Ok(()) => {}
                    // Nobody asked: list stays as is.
                    Err(_) if reading => {}
                    Err(message) => this.borrow().error(message.into()),
                }
            },
        );
        runtime.spawn(async move {
            let folder = rpc
                .call::<_, String>("misc_get_sticker_folder", (account_id,))
                .await;
            let folder = match folder {
                Ok(folder) => PathBuf::from(folder),
                Err(err) => return done((Err(err.to_string()), None)),
            };
            // Off the workers: slow storage. Nobody waits: `done` says how it went.
            drop(tokio::task::spawn_blocking(move || {
                let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
                done((apply(&folder, &change), Some(stickers_in(&folder))));
            }));
        });
    }

    fn listed(&mut self, found: &[PathBuf]) {
        let rows: Vec<StickerItem> = found
            .iter()
            .map(|path| {
                let path = path.to_string_lossy();
                StickerItem {
                    sticker_id: row_id(&path),
                    file_path: path.as_ref().into(),
                }
            })
            .collect();
        self.count = u32::try_from(rows.len()).unwrap_or(u32::MAX);
        // Not reset: grid keeps its place, rows their countdown.
        reconcile_rows(&mut self.rows.borrow_mut(), rows, |row| row.sticker_id);
        self.rows_changed();
    }
}

fn apply(folder: &Path, change: &Change) -> Result<(), String> {
    match change {
        Change::None => Ok(()),
        // Core names files by content: same picture, same name, no second copy.
        Change::Add(source) => {
            saver::copy_into(source, &folder.join(PACK).to_string_lossy(), "", true).map(|_| ())
        }
        // Only what listing names: nothing outside folder.
        Change::Remove(sticker_id) => stickers_in(folder)
            .iter()
            .find(|path| row_id(&path.to_string_lossy()) == *sticker_id)
            .map_or(Ok(()), |path| {
                std::fs::remove_file(path).map_err(|err| reasons::not_saved(&err).to_owned())
            }),
    }
}

/// Files of every pack in `folder`, newest first. Unreadable: none.
fn stickers_in(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<(SystemTime, PathBuf)> = entries(folder)
        .filter(|pack| pack.is_dir())
        .flat_map(|pack| entries(&pack))
        .filter(|path| path.is_file())
        .map(|path| {
            let modified = std::fs::metadata(&path).and_then(|meta| meta.modified());
            (modified.unwrap_or(SystemTime::UNIX_EPOCH), path)
        })
        .collect();
    found.sort_by(|one, other| other.cmp(one));
    found.into_iter().map(|(_, path)| path).collect()
}

fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::{apply, row_id, stickers_in, Change};
    use std::time::{Duration, SystemTime};

    #[test]
    fn a_sticker_is_kept_once_listed_newest_first_and_only_a_listed_one_removed() {
        let temp = std::env::temp_dir().join(format!("piirit-stickers-{}", std::process::id()));
        std::fs::remove_dir_all(&temp).ok();
        let folder = temp.join("stickers");
        assert!(stickers_in(&folder).is_empty(), "no folder yet");
        std::fs::create_dir_all(folder.join("Cats")).expect("other pack");
        let old = folder.join("Cats/a.webp");
        std::fs::write(&old, b"old").expect("old sticker");
        std::fs::File::options()
            .write(true)
            .open(&old)
            .and_then(|file| file.set_modified(SystemTime::now() - Duration::from_secs(60)))
            .expect("age it");
        // Not in a pack: not a sticker.
        std::fs::write(folder.join("notes.txt"), b"x").expect("loose file");

        let source = temp.join("z.jpg");
        std::fs::write(&source, b"new").expect("source");
        let add = Change::Add(source.to_string_lossy().into_owned());
        assert_eq!(apply(&folder, &add), Ok(()));
        assert_eq!(apply(&folder, &add), Ok(()), "second add is no failure");
        let new = folder.join("saved/z.jpg");
        assert_eq!(stickers_in(&folder), [new.clone(), old.clone()]);

        let outside = Change::Remove(row_id(&source.to_string_lossy()));
        assert_eq!(apply(&folder, &outside), Ok(()));
        assert!(source.exists(), "file outside the collection removed");
        let remove = Change::Remove(row_id(&new.to_string_lossy()));
        assert_eq!(apply(&folder, &remove), Ok(()));
        assert_eq!(stickers_in(&folder), [old]);
        assert!(source.exists(), "message's own file went with it");

        let gone = Change::Add(temp.join("gone.png").to_string_lossy().into_owned());
        assert!(apply(&folder, &gone).is_err(), "missing file added");
        std::fs::remove_dir_all(&temp).ok();
    }
}
