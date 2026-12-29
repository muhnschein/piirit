//! Capture (photo, video, voice message): from make until sent.
//!
//! Core copies sent files into blob dir, so capture lives only until send lands. In app cache
//! dir (sandbox grant), named kind + time. Discard bounded to captures dir: gallery picks stay.
//!
//! Leftovers (chat closed mid-send, app stopped) swept at run's first `Captures` (chat list's):
//! files over a day old here and in recoded-video dir (`video.rs`).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::{Duration, SystemTime};

use deltachat_jsonrpc::log_to_stderr;
use qmetaobject::*;

use crate::qr::cache_file;
use crate::reasons;

/// Captures dir in cache.
const CAPTURES_DIR: &str = "captures";

/// Sweep age: longer than any send, short enough leftovers don't sit long.
const STALE_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// Hands out capture paths; takes them back.
///
/// ```qml
/// Captures { id: captures }
/// // camera.imageCapture.captureToLocation(captures.new_path("photo", "jpg"))
/// // ... sent: captures.discard(path)
/// ```
#[derive(QObject, Default)]
pub struct Captures {
    base: qt_base_class!(trait QObject),

    /// Fresh path for `kind`, `extension`; dir made if absent. Empty on failure (`error`).
    pub new_path: qt_method!(fn(&mut self, kind: QString, extension: QString) -> QString),
    /// Write `text` as a capture named `name` (shared contact: recipient sees its name); answers
    /// path. Empty on failure (`error`).
    pub keep: qt_method!(fn(&mut self, name: QString, text: QString) -> QString),
    /// Remove `path` if capture; else leave alone.
    pub discard: qt_method!(fn(&mut self, path: QString)),
    /// `path` is a capture: this file only, unlike one from the gallery.
    pub holds: qt_method!(fn(&self, path: QString) -> bool),
    /// Capture `path` renamed so its extension says what container it holds; answers path now in
    /// use. Recorder picks container itself on some phones; name goes to other people.
    pub named_by_content: qt_method!(fn(&mut self, path: QString) -> QString),
    /// Sizes QML `camera` records at (`size` values), asked while it runs in video mode; empty
    /// if unknown.
    pub video_sizes: qt_method!(fn(&self, camera: QVariant) -> QVariantList),
    /// Captures dir not made.
    pub error: qt_signal!(message: QString),

    /// Starts sweep on first make.
    _sweep: Sweep,
}

/// Starts sweep at make (QML: `Default`).
struct Sweep;

impl Default for Sweep {
    fn default() -> Self {
        sweep_once();
        Self
    }
}

/// Once per run, own thread: flash is shared, chat list builds meanwhile.
fn sweep_once() {
    static SWEPT: Once = Once::new();
    SWEPT.call_once(|| {
        let started = std::thread::Builder::new()
            .name("piirit-sweep".into())
            .spawn(|| {
                let now = SystemTime::now();
                for dir in [CAPTURES_DIR, crate::video::RECODED_DIR] {
                    if let Ok(dir) = cache_file(dir) {
                        sweep(&dir, now);
                    }
                }
            });
        if let Err(err) = started {
            log_to_stderr(format_args!("piirit: not sweeping the cache: {err}"));
        }
    });
}

/// Remove files in `dir` older than [`STALE_AFTER`] before `now`. Dirs, links, future files
/// (clock put back) stay.
fn sweep(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        let stale = metadata
            .modified()
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > STALE_AFTER);
        if metadata.is_file() && stale {
            if let Err(err) = std::fs::remove_file(&path) {
                log_to_stderr(format_args!("piirit: sweeping {}: {err}", path.display()));
            }
        }
    }
}

impl Captures {
    /// Fresh capture path.
    pub fn new_path(&mut self, kind: QString, extension: QString) -> QString {
        match new_capture(&kind.to_string(), &extension.to_string()) {
            Ok(path) => path.to_string_lossy().into_owned().into(),
            Err(err) => {
                self.error(err.into());
                QString::default()
            }
        }
    }

    /// Write shared text as a file.
    pub fn keep(&mut self, name: QString, text: QString) -> QString {
        let kept = cache_file(CAPTURES_DIR)
            .and_then(|dir| write_named(&dir, &name.to_string(), &text.to_string()));
        match kept {
            Ok(path) => path.to_string_lossy().into_owned().into(),
            Err(err) => {
                self.error(err.into());
                QString::default()
            }
        }
    }

    /// See [`Self::holds`] property.
    #[must_use]
    pub fn holds(&self, path: QString) -> bool {
        let path = crate::chat::local_path(&path.to_string());
        cache_file(CAPTURES_DIR).is_ok_and(|dir| is_capture(Path::new(&path), &dir))
    }

    /// Remove a capture.
    pub fn discard(&mut self, path: QString) {
        let path = crate::chat::local_path(&path.to_string());
        let Ok(dir) = cache_file(CAPTURES_DIR) else {
            return;
        };
        if is_capture(Path::new(&path), &dir) {
            if let Err(err) = std::fs::remove_file(&path) {
                log_to_stderr(format_args!("piirit: removing capture {path}: {err}"));
            }
            crate::thumbnails::forget(&path);
        }
    }
}

/// Fresh capture path for `kind`, `extension`; dir made if absent.
pub(crate) fn new_capture(kind: &str, extension: &str) -> Result<PathBuf, String> {
    let name = capture_name(kind, extension, now_stamp());
    cache_file(&format!("{CAPTURES_DIR}/{name}"))
}

/// Most name bytes kept: file systems take 255, `-99` and suffix on top.
const NAME_BYTES: usize = 200;

/// `text` into a new file in `dir` (made if absent) called `name`, numbered while taken: earlier
/// one may wait on another chat's bar. Only last part of `name` counts, other app chose it.
fn write_named(dir: &Path, name: &str, text: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|err| reasons::not_saved(&err))?;
    let given = Path::new(name);
    let extension = given
        .extension()
        .map(|extension| extension.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut stem = given
        .file_stem()
        .map(|stem| stem.to_string_lossy().trim_start_matches('.').to_owned())
        .unwrap_or_default();
    while stem.len() > NAME_BYTES {
        stem.pop();
    }
    if stem.is_empty() {
        stem.push_str("contact");
    }
    let mut number: u32 = 1;
    loop {
        let path = dir.join(if number == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem}-{number}.{extension}")
        });
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path);
        match made {
            Ok(mut file) => {
                if let Err(err) = file.write_all(text.as_bytes()) {
                    // Cut-off copy of no use.
                    std::fs::remove_file(&path).ok();
                    return Err(reasons::not_saved(&err).to_owned());
                }
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && number < 99 => {
                number = number.saturating_add(1);
            }
            Err(err) => return Err(reasons::not_saved(&err).to_owned()),
        }
    }
}

impl Captures {
    /// Recording sizes of a camera.
    #[must_use]
    pub fn video_sizes(&self, camera: QVariant) -> QVariantList {
        crate::video_sizes::of(&camera)
    }

    /// Capture under the name its content calls for; empty if it holds nothing (removed then).
    pub fn named_by_content(&mut self, path: QString) -> QString {
        let path = path.to_string();
        let named = match cache_file(CAPTURES_DIR) {
            Ok(dir) => named_in(Path::new(&path), &dir),
            Err(_) => PathBuf::from(&path),
        };
        named.to_string_lossy().into_owned().into()
    }
}

/// Bytes read to tell container: EBML header with its `DocType` fits.
const HEAD_BYTES: u64 = 64;

/// Usual extension of video container starting with `head`; `None` if not one a recorder here
/// writes (Qt's camerabin candidates: Matroska, `WebM`, Ogg, QuickTime/MP4, AVI).
fn container_extension(head: &[u8]) -> Option<&'static str> {
    if head.get(4..8) == Some(b"ftyp") {
        return Some(if head.get(8..12) == Some(b"qt  ") {
            "mov"
        } else {
            "mp4"
        });
    }
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        let webm = head.windows(4).any(|window| window == b"webm");
        return Some(if webm { "webm" } else { "mkv" });
    }
    if head.starts_with(b"OggS") {
        return Some("ogv");
    }
    if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"AVI ") {
        return Some("avi");
    }
    None
}

/// [`rename_by_content`] for a capture in `dir`; anything else (reader's own file) untouched.
/// Capture with nothing in it (recorder that wrote no data): removed, empty path.
fn named_in(path: &Path, dir: &Path) -> PathBuf {
    if !is_capture(path, dir) {
        return path.to_path_buf();
    }
    if std::fs::metadata(path).is_ok_and(|metadata| metadata.len() == 0) {
        if let Err(err) = std::fs::remove_file(path) {
            log_to_stderr(format_args!(
                "piirit: removing empty capture {}: {err}",
                path.display()
            ));
        }
        return PathBuf::new();
    }
    rename_by_content(path)
}

/// `path` renamed to its container's extension; `path` itself if name fits, content unknown or
/// unreadable, new name taken, or rename fails.
fn rename_by_content(path: &Path) -> PathBuf {
    let mut head = Vec::new();
    let read =
        std::fs::File::open(path).and_then(|file| file.take(HEAD_BYTES).read_to_end(&mut head));
    let Some(extension) = read.ok().and_then(|_| container_extension(&head)) else {
        return path.to_path_buf();
    };
    let fits = path
        .extension()
        .is_some_and(|named| named.eq_ignore_ascii_case(extension));
    let renamed = path.with_extension(extension);
    if fits || renamed.exists() {
        return path.to_path_buf();
    }
    match std::fs::rename(path, &renamed) {
        Ok(()) => renamed,
        Err(err) => {
            log_to_stderr(format_args!(
                "piirit: renaming capture {}: {err}",
                path.display()
            ));
            path.to_path_buf()
        }
    }
}

/// File directly in `dir`: what `discard` may remove.
fn is_capture(path: &Path, dir: &Path) -> bool {
    path.parent() == Some(dir) && path.file_name().is_some()
}

/// `photo-20260904-151212.jpg`: kind, local time, extension. Other end sees it: must read well.
fn capture_name(kind: &str, extension: &str, stamp: String) -> String {
    let kind = kind
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>();
    let extension = extension
        .trim_start_matches('.')
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>();
    let kind = if kind.is_empty() { "capture" } else { &kind };
    if extension.is_empty() {
        format!("{kind}-{stamp}")
    } else {
        format!("{kind}-{stamp}.{extension}")
    }
}

/// The local time now, as `YYYYMMDD-HHMMSS`.
fn now_stamp() -> String {
    jiff::Zoned::now().strftime("%Y%m%d-%H%M%S").to_string()
}

#[cfg(test)]
mod tests {
    use super::{
        capture_name, container_extension, is_capture, named_in, now_stamp, rename_by_content,
        sweep, write_named, STALE_AFTER,
    };

    /// First bytes as `GStreamer`'s muxers write them.
    const MP4: &[u8] = b"\x00\x00\x00\x1cftypisom\x00\x00\x02\x00isomiso2mp41";
    const MOV: &[u8] = b"\x00\x00\x00\x14ftypqt  \x20\x04\x06\x00qt  ";
    const MATROSKA: &[u8] =
        b"\x1a\x45\xdf\xa3\x01\x00\x00\x00\x00\x00\x00\x23\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\x42\xf3\x81\x08\x42\x82\x88matroska\x42\x87\x81\x04";
    const WEBM: &[u8] =
        b"\x1a\x45\xdf\xa3\x01\x00\x00\x00\x00\x00\x00\x1f\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\x42\xf3\x81\x08\x42\x82\x84webm\x42\x87\x81\x02";

    #[test]
    fn a_container_is_told_by_its_first_bytes() {
        assert_eq!(container_extension(MP4), Some("mp4"));
        assert_eq!(container_extension(MOV), Some("mov"));
        assert_eq!(container_extension(MATROSKA), Some("mkv"));
        assert_eq!(container_extension(WEBM), Some("webm"));
        assert_eq!(container_extension(b"OggS\x00\x02"), Some("ogv"));
        assert_eq!(
            container_extension(b"RIFF\x10\x00\x00\x00AVI LIST"),
            Some("avi")
        );
        assert_eq!(container_extension(b"RIFF\x10\x00\x00\x00WAVEfmt "), None);
        assert_eq!(container_extension(b"\xff\xd8\xff\xe0\x00\x10JFIF"), None);
        assert_eq!(container_extension(b"ftyp"), None);
        assert_eq!(container_extension(b""), None);
    }

    #[test]
    fn a_name_from_another_app_stays_in_the_directory() {
        let dir = std::env::temp_dir().join(format!("piirit-kept-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let kept = |name: &str| {
            let path = write_named(&dir, name, "words").expect("write");
            assert_eq!(path.parent(), Some(dir.as_path()), "{name}");
            assert_eq!(std::fs::read_to_string(&path).expect("read"), "words");
            path.file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned()
        };
        assert_eq!(kept("../../etc/Ada Lovelace.vcf"), "Ada Lovelace.vcf");
        // Taken: numbered, first one untouched.
        assert_eq!(kept("Ada Lovelace.vcf"), "Ada Lovelace-2.vcf");
        assert_eq!(kept("..Ada.vcf"), "Ada.vcf");
        assert_eq!(kept("...vcf"), "contact.vcf");
        // Over file system's 255 bytes, cut between characters.
        let long = kept(&format!("{}.vcf", "ä".repeat(300)));
        assert_eq!(long, format!("{}.vcf", "ä".repeat(100)));
        // File in directory's place: reader gets a reason, not system's words.
        let blocked = write_named(&dir.join("Ada.vcf"), "a.vcf", "words");
        assert_eq!(blocked, Err(crate::reasons::NOT_SAVED.to_owned()));
        std::fs::remove_dir_all(&dir).expect("clean up");
    }

    #[test]
    fn a_recording_is_renamed_to_what_it_holds() {
        let dir = std::env::temp_dir().join(format!("piirit-named-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let write = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).expect("write capture");
            path
        };

        // Matroska under an MP4 name: what Qt's own pick gave.
        let wrong = write("video-1.mp4", MATROSKA);
        let renamed = rename_by_content(&wrong);
        assert_eq!(renamed, dir.join("video-1.mkv"));
        assert!(!wrong.exists(), "the wrongly named file is still there");
        assert_eq!(std::fs::read(&renamed).expect("read renamed"), MATROSKA);

        // Name fits, in any case: left alone.
        let right = write("video-2.MP4", MP4);
        assert_eq!(rename_by_content(&right), right);
        assert!(right.exists());

        // Not a video container, or nothing to read: left alone.
        let unknown = write("video-3.mp4", b"not a video at all");
        assert_eq!(rename_by_content(&unknown), unknown);
        let missing = dir.join("video-4.mp4");
        assert_eq!(rename_by_content(&missing), missing);

        // Name already taken: nothing overwritten.
        let taken = write("video-5.webm", b"earlier");
        let second = write("video-5.mp4", WEBM);
        assert_eq!(rename_by_content(&second), second);
        assert_eq!(std::fs::read(&taken).expect("read taken"), b"earlier");

        // Only captures: a file elsewhere keeps its name whatever it holds.
        let captures = dir.join("captures");
        std::fs::create_dir_all(&captures).expect("create captures dir");
        std::fs::write(captures.join("video-6.mp4"), MATROSKA).expect("write capture");
        assert_eq!(
            named_in(&captures.join("video-6.mp4"), &captures),
            captures.join("video-6.mkv")
        );
        let own = write("holiday.mp4", MATROSKA);
        assert_eq!(named_in(&own, &captures), own);
        assert!(own.exists(), "a file outside the captures was renamed");

        // Recorder that wrote nothing (encoder missing): no capture, file gone. No file at all, or
        // an empty file of the reader's own: as before.
        std::fs::write(captures.join("video-7.mp4"), b"").expect("write capture");
        assert_eq!(
            named_in(&captures.join("video-7.mp4"), &captures),
            std::path::PathBuf::new()
        );
        assert!(
            !captures.join("video-7.mp4").exists(),
            "an empty capture was kept"
        );
        assert_eq!(
            named_in(&captures.join("video-8.mp4"), &captures),
            captures.join("video-8.mp4")
        );
        let own_empty = write("empty.mp4", b"");
        assert_eq!(named_in(&own_empty, &captures), own_empty);
        assert!(
            own_empty.exists(),
            "an empty file outside the captures was removed"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_capture_is_named_by_what_it_is_and_when() {
        let stamp = || "20260904-151212".to_owned();
        assert_eq!(
            capture_name("photo", "jpg", stamp()),
            "photo-20260904-151212.jpg"
        );
        assert_eq!(
            capture_name("voice", ".ogg", stamp()),
            "voice-20260904-151212.ogg"
        );
        assert_eq!(capture_name("", "", stamp()), "capture-20260904-151212");
        assert_eq!(
            capture_name("../etc", "p/asswd", stamp()),
            "etc-20260904-151212.passwd"
        );
        let stamp = now_stamp();
        assert_eq!(stamp.len(), 15, "{stamp}");
        assert_eq!(stamp.as_bytes()[8], b'-');
    }

    #[test]
    fn only_a_file_inside_the_captures_directory_can_be_discarded() {
        let dir = std::path::Path::new("/tmp/cache/captures");
        assert!(is_capture(
            std::path::Path::new("/tmp/cache/captures/photo.jpg"),
            dir
        ));
        assert!(!is_capture(
            std::path::Path::new("/home/user/Pictures/holiday.jpg"),
            dir
        ));
        assert!(!is_capture(
            std::path::Path::new("/tmp/cache/captures/deeper/photo.jpg"),
            dir
        ));
        assert!(!is_capture(
            std::path::Path::new("/tmp/cache/captures"),
            dir
        ));
    }

    /// Leftovers go at a day old, not younger: this run's send may still read it.
    #[test]
    fn the_sweep_takes_only_files_older_than_a_day() {
        let dir = std::env::temp_dir().join(format!("piirit-sweep-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(dir.join("deeper")).expect("temp dir");
        let left = dir.join("photo-20260904-151212.jpg");
        std::fs::write(&left, b"jpeg").expect("write");
        let inside = dir.join("deeper").join("kept.jpg");
        std::fs::write(&inside, b"jpeg").expect("write");

        let now = std::time::SystemTime::now();
        sweep(&dir, now);
        assert!(left.exists(), "a file written just now was swept");

        let almost = STALE_AFTER
            .checked_sub(std::time::Duration::from_secs(60))
            .expect("a day is longer than a minute");
        sweep(&dir, now + almost);
        assert!(left.exists(), "a file under a day old was swept");

        let later = STALE_AFTER + std::time::Duration::from_secs(60);
        sweep(&dir, now + later);
        assert!(!left.exists(), "a file over a day old was left");
        assert!(inside.exists(), "the sweep went into a directory");

        sweep(&dir.join("missing"), now + later);
        std::fs::remove_dir_all(&dir).ok();
    }
}
