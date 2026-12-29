//! Write profile to backup file.
//!
//! Core `export_backup`; other half of `signup.rs` takeover. Page-owned, per profile.
//!
//! Core names file, says nothing: found by folder diff. `ImexFileWritten` unusable: events
//! polled separately (`deltachat-jsonrpc` event loop), may arrive after answer; page would hang.
//!
//! Progress: `ImexProgress`, shared with import, unlabelled; page feeds events (`handle_event`),
//! shown only while this writes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use deltachat_jsonrpc::{log_to_stderr, RpcClient};
use qmetaobject::*;

use crate::core::connection;
use crate::json;

/// Profile backup, written to a folder.
///
/// ```qml
/// Backup { id: backup; account_id: page.accountId }
/// Button { onClicked: backup.write(StandardPaths.documents) }
/// ```
#[derive(QObject, Default)]
pub struct Backup {
    base: qt_base_class!(trait QObject),

    /// Account written. Set once by owning page.
    pub account_id: qt_property!(u32),

    /// True while the core is writing.
    pub running: qt_property!(bool; NOTIFY running_changed),
    /// Emitted when [`Self::running`] changes.
    pub running_changed: qt_signal!(),

    /// Write progress, permille.
    pub permille: qt_property!(u32; NOTIFY permille_changed),
    /// Emitted when [`Self::permille`] changes.
    pub permille_changed: qt_signal!(),

    /// Write into `folder`, made if absent. Answers `written` or `error`.
    pub write: qt_method!(fn(&mut self, folder: QString)),

    /// Stop write. Core's refusal not reported.
    pub cancel: qt_method!(fn(&mut self)),

    /// Feed `core_event`. Other accounts and non-progress kinds ignored.
    pub handle_event:
        qt_method!(fn(&mut self, context_id: u32, kind: QString, payload_json: QString)),

    /// Written to `path`, or folder if file unnamed.
    pub written: qt_signal!(path: QString),

    /// Nothing written; core's words.
    pub error: qt_signal!(message: QString),

    /// Running write's: reader stopped it; core's refusal not a failure.
    cancelled: Arc<AtomicBool>,
}

impl Backup {
    /// Write backup into `folder`.
    pub fn write(&mut self, folder: QString) {
        // Core refuses second (one process per account): would read as failure.
        if self.running {
            return;
        }
        let account_id = self.account_id;
        let folder = folder.to_string();
        if account_id == 0 || folder.is_empty() {
            self.error(QString::from("no profile to back up"));
            return;
        }
        let Some((rpc, runtime)) = connection() else {
            self.error(QString::from("not started"));
            return;
        };
        let asked = folder.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.cancelled = Arc::clone(&cancelled);
        self.set_permille(0);
        self.set_running(true);

        let ptr: QPointer<Self> = QPointer::from(&*self);
        let (stopped, worker) = (Arc::clone(&cancelled), runtime.clone());
        let done = queued_callback(move |result: Result<String, String>| {
            let cancelled = stopped.load(Ordering::SeqCst);
            // Stopped after `export` looked, before this ran: page is gone, nobody told of it.
            if let Some(backup) = unwanted(&result, cancelled, &asked) {
                worker.spawn(remove(backup));
            }
            let Some(this) = ptr.as_pinned() else { return };
            this.borrow_mut().set_running(false);
            match result {
                Ok(path) if !cancelled => this.borrow().written(path.into()),
                Ok(_) => {}
                // Stopped write's refusal is not news.
                Err(err) => {
                    if !cancelled {
                        this.borrow().error(err.into());
                    }
                }
            }
        });

        runtime.spawn(async move {
            done(export(&rpc, account_id, &folder, &cancelled).await);
        });
    }

    /// Stop running write.
    pub fn cancel(&mut self) {
        if !self.running {
            return;
        }
        // Set first: refusal answer must know who asked.
        self.cancelled.store(true, Ordering::SeqCst);
        let account_id = self.account_id;
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        runtime.spawn(async move {
            // Fire and forget; write's answer clears page.
            rpc.call::<_, ()>("stop_ongoing_process", (account_id,))
                .await
                .ok();
        });
    }

    /// Take one core event: write progress, or nothing.
    pub fn handle_event(&mut self, context_id: u32, kind: QString, payload_json: QString) {
        if !self.running || self.account_id == 0 || context_id != self.account_id {
            return;
        }
        if kind.to_string() != "ImexProgress" {
            return;
        }
        let payload: serde_json::Value =
            serde_json::from_str(&payload_json.to_string()).unwrap_or_default();
        let Some(permille) = json::u32_opt(&payload, "progress") else {
            return;
        };
        // 0 = failure, reason in call answer; reset would look like restart.
        if permille > 0 {
            self.set_permille(permille);
        }
    }

    /// Set [`Self::running`] and announce it.
    fn set_running(&mut self, running: bool) {
        if self.running != running {
            self.running = running;
            self.running_changed();
        }
    }

    /// Set [`Self::permille`] and announce it.
    fn set_permille(&mut self, permille: u32) {
        if self.permille != permille {
            self.permille = permille;
            self.permille_changed();
        }
    }
}

/// Run core export into `folder`; answer with what it wrote.
///
/// One new `.tar` = backup; none or several: folder. Cancelled: not asked, or, stop too late,
/// file removed (page gone, nobody told a whole profile lies there).
async fn export(
    rpc: &RpcClient,
    account_id: u32,
    folder: &str,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let path = folder.to_owned();
    let before = off_the_runtime(move || prepare(&path)).await?;
    // Stop sent before export: found nothing to stop.
    if cancelled.load(Ordering::SeqCst) {
        return Err("cancelled".to_owned());
    }
    rpc.call_untimed::<_, ()>(
        "export_backup",
        (account_id, folder, Option::<String>::None),
    )
    .await
    .map_err(|err| err.to_string())?;
    let path = folder.to_owned();
    let mut written = off_the_runtime(move || Ok(tars_in(&path))).await?;
    for existing in &before {
        written.remove(existing);
    }
    let mut written = written.into_iter();
    match (written.next(), written.next()) {
        (Some(one), None) if cancelled.load(Ordering::SeqCst) => {
            remove(one).await;
            Err("cancelled".to_owned())
        }
        (Some(one), None) => Ok(one.to_string_lossy().into_owned()),
        _ => Ok(folder.to_owned()),
    }
}

/// Written file to delete, if write was cancelled. Never `folder` itself: `export` names it when
/// it can't tell the file.
fn unwanted(result: &Result<String, String>, cancelled: bool, folder: &str) -> Option<PathBuf> {
    match result {
        Ok(path) if cancelled && path != folder => Some(PathBuf::from(path)),
        _ => None,
    }
}

/// Delete a cancelled backup.
async fn remove(backup: PathBuf) {
    if let Err(err) = off_the_runtime(move || discard(&backup)).await {
        log_to_stderr(format_args!("piirit: removing a cancelled backup: {err}"));
    }
}

/// Run blocking fs work off runtime threads.
///
/// Runtime threads carry core's connection and events; `spawn_blocking` pool takes `std::fs`.
async fn off_the_runtime<T, F>(work: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String> + Send + 'static,
    T: Send + 'static,
{
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result,
        // Pool dropped work: runtime shutting down.
        Err(err) => Err(err.to_string()),
    }
}

/// Make folder if absent; answer existing `.tar`s.
///
/// Core makes it too, but late: fail now, not after a minute. Plain fn for `off_the_runtime`.
fn prepare(folder: &str) -> Result<BTreeSet<PathBuf>, String> {
    std::fs::create_dir_all(folder).map_err(|err| crate::reasons::not_saved(&err))?;
    Ok(tars_in(folder))
}

/// Delete backup nobody wants. Plain fn for `off_the_runtime`.
fn discard(backup: &Path) -> Result<(), String> {
    std::fs::remove_file(backup).map_err(|err| err.to_string())
}

/// `.tar` files in folder; none if unreadable.
fn tars_in(folder: &str) -> BTreeSet<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return BTreeSet::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "tar"))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use deltachat_jsonrpc::RpcClient;

    use super::{export, tars_in, unwanted};

    /// Server notes that it was asked anything, then dies.
    #[test]
    #[allow(clippy::expect_used)]
    fn a_write_cancelled_before_the_folder_is_ready_is_never_asked_for() {
        let folder = std::env::temp_dir().join(format!("piirit-unasked-{}", std::process::id()));
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(&folder).expect("create the folder");
        let asked = folder.join("asked");
        let result = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("a runtime")
            .block_on(async {
                let script = r#"read -r line && echo "$line" > "$0""#;
                let server = ["-c".as_ref(), script.as_ref(), asked.as_os_str()];
                let rpc = RpcClient::spawn("sh", server).await.expect("a server");
                export(&rpc, 1, &folder.to_string_lossy(), &AtomicBool::new(true)).await
            });
        assert_eq!(result, Err("cancelled".to_owned()));
        assert!(!asked.exists(), "the cancelled export still went out");
        std::fs::remove_dir_all(&folder).ok();
    }

    /// Reader taps Cancel while "written" is on its way to the page.
    #[test]
    fn a_backup_cancelled_as_it_ends_is_the_file_to_delete() {
        let written = Ok("/documents/one.tar".to_owned());
        let gone = unwanted(&written, true, "/documents");
        assert_eq!(gone, Some("/documents/one.tar".into()));
        assert_eq!(unwanted(&written, false, "/documents"), None);
        let folder = Ok("/documents".to_owned());
        assert_eq!(unwanted(&folder, true, "/documents"), None);
    }

    #[test]
    fn a_folder_that_is_not_there_holds_no_backups() {
        assert!(tars_in("/nowhere/piirit/does/not/exist").is_empty());
    }

    #[test]
    fn only_the_tar_files_count() {
        let folder = std::env::temp_dir().join(format!("piirit-tars-{}", std::process::id()));
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(&folder).expect("create the folder");
        for name in ["one.tar", "two.tar", "notes.txt", "picture.jpg"] {
            std::fs::write(folder.join(name), b"x").expect("write a file");
        }
        let found = tars_in(&folder.to_string_lossy());
        assert_eq!(found.len(), 2, "found {found:?}");
        assert!(found.contains(&folder.join("one.tar")));
        std::fs::remove_dir_all(&folder).ok();
    }
}
