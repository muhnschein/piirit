//! Picked video, recoded smaller before send.
//!
//! Core sends video as is (`media.rs`); gallery video often exceeds recommended size and some
//! relays (issue #111). On pick: plan at media quality's rates, recode on own thread while
//! caption is written. Output in cache beside captures, removed once core copies it or reader
//! drops it; orphans swept a day later (`capture.rs`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use deltachat_jsonrpc::log_to_stderr;
use piirit_video::{Outcome, Target};
use qmetaobject::*;

use crate::chat::local_path;
use crate::qr::cache_file;

/// Cache subdir for recoded videos.
pub(crate) const RECODED_DIR: &str = "recoded";

/// Suffixes FFmpeg reads here: MP4 and QuickTime. Others sent as is.
const VIDEOS: [&str; 5] = ["mp4", "m4v", "mov", "3gp", "3g2"];

/// Whether `path` is a video, by suffix; a picker says no more.
pub(crate) fn is_video(path: &str) -> bool {
    let suffix = Path::new(path)
        .extension()
        .map(|suffix| suffix.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    VIDEOS.contains(&suffix.as_str())
}

/// Smaller encode plan for `path`, or `None` to send as is (not video, small, unreadable).
/// Header only: cheap on pick.
pub(crate) fn plan(path: &str, media_quality: u32, limit: u64) -> Option<Target> {
    if !is_video(path) {
        return None;
    }
    let probe = piirit_video::probe(Path::new(path)).ok()?;
    let bytes = std::fs::metadata(path).ok()?.len();
    piirit_video::plan(
        &probe,
        bytes,
        i32::try_from(media_quality).unwrap_or(0),
        limit,
    )
}

/// Recipient's name: picked name with new suffix.
pub(crate) fn recoded_name(name: &str) -> String {
    let stem = Path::new(name)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "video".into());
    format!("{stem}.mp4")
}

/// Numbers recoded files, process-wide (two chats may each make one).
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Fresh cache path for a recoded video.
fn recoded_path() -> Result<PathBuf, String> {
    let dir = cache_file(&format!("{RECODED_DIR}/.keep"))?
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "no cache directory".to_owned())?;
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    Ok(dir.join(format!("video-{}-{number}.mp4", std::process::id())))
}

/// Remove a recoded video. Limited to recoded dir.
pub(crate) fn discard(path: &str) {
    let Ok(dir) = cache_file(&format!("{RECODED_DIR}/.keep")) else {
        return;
    };
    let path = Path::new(path);
    if path.parent() == dir.parent() && path.file_name().is_some() {
        if let Err(err) = std::fs::remove_file(path) {
            log_to_stderr(format_args!(
                "piirit: removing recoded video {}: {err}",
                path.display()
            ));
        }
    }
}

/// Recode threads not yet ended.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// Recode threads still running: a stopped one removes its file only on the way out. Tests wait
/// on it; app never asks.
#[doc(hidden)]
pub fn recodes_running() -> usize {
    RUNNING.load(Ordering::SeqCst)
}

/// One recode thread in [`RUNNING`]; counted out when dropped, also when the thread never starts.
struct Running;

impl Running {
    fn start() -> Self {
        RUNNING.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How a recoding came out.
pub(crate) enum Prepared {
    /// Smaller file.
    Made(String),
    /// Reader stopped it; nothing sent.
    Cancelled,
    /// Could not be made; original sent instead.
    Failed(String),
}

/// Start recoding `input` smaller on own thread. `progress` gets whole percents, `done` the
/// outcome, both on that thread (pass `queued_callback`s). `cancel` stops it.
///
/// # Errors
///
/// When no thread could start; neither is called.
pub(crate) fn start<P, D>(
    input: String,
    target: Target,
    cancel: Arc<AtomicBool>,
    progress: P,
    done: D,
) -> Result<(), String>
where
    P: Fn(f64) + Send + 'static,
    D: Fn(Prepared) + Send + 'static,
{
    let running = Running::start();
    let work = move || {
        let _running = running;
        let output = match recoded_path() {
            Ok(output) => output,
            Err(err) => return done(Prepared::Failed(err)),
        };
        let mut last = -1;
        let result = piirit_video::recode(Path::new(&input), &output, &target, |fraction| {
            // Whole percents only.
            #[allow(clippy::cast_possible_truncation)]
            let percent = (fraction * 100.0) as i32;
            if percent != last {
                last = percent;
                progress(fraction);
            }
            !cancel.load(Ordering::Relaxed)
        });
        let output_text = output.to_string_lossy().into_owned();
        match result {
            Ok(Outcome::Done) => done(Prepared::Made(output_text)),
            Ok(Outcome::Cancelled) => {
                discard(&output_text);
                done(Prepared::Cancelled);
            }
            Err(err) => {
                discard(&output_text);
                done(Prepared::Failed(err));
            }
        }
    };
    std::thread::Builder::new()
        .name("piirit-recode".into())
        .spawn(work)
        .map(drop)
        .map_err(|err| format!("could not start recoding: {err}"))
}

/// `GStreamer` plugin of `droideglsink` (gst-droid, hybris phones only). Nemo's video backend
/// draws through it and turns by stream's `image-orientation` tag; without it (mainline ports)
/// Qt's own renderer draws frame as stored.
const DROID_SINK_PLUGIN: &str = "/usr/lib64/gstreamer-1.0/libgstdroid.so";

/// Turn `path`'s display matrix asks, clockwise degrees (0, 90, 180, 270); 0 if unreadable.
fn display_turn(path: &str) -> i32 {
    if path.is_empty() {
        return 0;
    }
    piirit_video::probe(Path::new(path))
        .ok()
        .and_then(|probe| i32::try_from(probe.rotation).ok())
        .unwrap_or(0)
}

/// How in-app player must turn a video: file's display matrix (phone recording upright:
/// stored sideways, 90), and whether platform's player does it itself.
///
/// ```qml
/// VideoTurn { id: turn; file_url: player.source }
/// VideoOutput { rotation: turn.player_turns ? 0 : turn.degrees }
/// ```
#[derive(QObject, Default)]
pub struct VideoTurn {
    base: qt_base_class!(trait QObject),

    /// File (`file://`, encoded, or path); set: header read. Empty: 0.
    pub file_url: qt_property!(QString; WRITE set_file_url NOTIFY degrees_changed),
    /// Clockwise turn [`Self::file_url`] asks, degrees: 0, 90, 180, 270.
    pub degrees: qt_property!(i32; NOTIFY degrees_changed),
    /// Emitted when [`Self::degrees`] read anew.
    pub degrees_changed: qt_signal!(),
    /// Platform's player turns by file itself (gst-droid there: hybris phones).
    pub player_turns: qt_property!(bool; READ player_turns CONST),
}

impl VideoTurn {
    fn set_file_url(&mut self, file_url: QString) {
        self.degrees = display_turn(&local_path(&file_url.to_string()));
        self.file_url = file_url;
        self.degrees_changed();
    }

    // `qt_property!` READ wants a method.
    #[allow(clippy::unused_self)]
    fn player_turns(&self) -> bool {
        static TURNS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *TURNS.get_or_init(|| Path::new(DROID_SINK_PLUGIN).exists())
    }
}

#[cfg(test)]
mod tests {
    use super::{discard, display_turn, is_video, recoded_name};

    #[test]
    fn the_videos_a_phone_records_are_recognised_by_suffix() {
        for path in [
            "/home/user/Videos/clip.mp4",
            "/home/user/Videos/CLIP.MP4",
            "export.m4v",
            "IMG_0001.MOV",
            "old phone.3gp",
            "older phone.3g2",
        ] {
            assert!(is_video(path), "{path}");
        }
        for path in [
            "movie.mkv",
            "movie.webm",
            "movie.avi",
            "photo.jpg",
            "notes",
            "",
        ] {
            assert!(!is_video(path), "{path}");
        }
    }

    #[test]
    fn a_recoded_video_keeps_its_name_with_the_new_suffix() {
        assert_eq!(recoded_name("IMG_0001.MOV"), "IMG_0001.mp4");
        assert_eq!(
            recoded_name("holiday at the lake.mp4"),
            "holiday at the lake.mp4"
        );
        assert_eq!(recoded_name("no suffix"), "no suffix.mp4");
        assert_eq!(recoded_name(""), "video.mp4");
    }

    #[test]
    fn only_a_recoded_video_can_be_discarded() {
        let picked = std::env::temp_dir().join(format!("piirit-picked-{}.mp4", std::process::id()));
        std::fs::write(&picked, b"the reader's own video").expect("write");
        discard(&picked.to_string_lossy());
        assert!(picked.exists(), "a picked file is the reader's, not ours");
        std::fs::remove_file(&picked).ok();
    }

    #[test]
    fn a_videos_display_turn_is_read_from_its_header() {
        let dir = std::env::temp_dir().join(format!("piirit-turn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        for degrees in [0, 90, 180, 270] {
            let clip = dir.join(format!("turn {degrees}.mp4"));
            piirit_video::synth(&clip, (64, 48), 1, 100_000, degrees, false).expect("make a clip");
            let path = clip.to_string_lossy();
            assert_eq!(
                display_turn(&path),
                i32::try_from(degrees).expect("small"),
                "{path}"
            );
        }
        let text = dir.join("notes.mp4");
        std::fs::write(&text, b"not a video").expect("write");
        assert_eq!(display_turn(&text.to_string_lossy()), 0);
        assert_eq!(display_turn(&dir.join("missing.mp4").to_string_lossy()), 0);
        assert_eq!(display_turn(""), 0);
        std::fs::remove_dir_all(&dir).ok();
    }
}
