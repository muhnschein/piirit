//! Platform's thumbnails of chat files, removed with the file.
//!
//! QML `Thumbnail` stores video frames, PDF pages, scaled photos in
//! `org.nemomobile/thumbnails/<first two>/<SHA-1 of path>-<size>`, readable by every app with
//! Pictures; platform never removes them (issue #568).

use std::path::Path;
use std::time::Duration;

use deltachat_jsonrpc::log_to_stderr;

/// Remove every thumbnail of `file`, gone or about to be.
pub(crate) fn forget(file: &str) {
    if let Ok(cache) = crate::qr::cache_home() {
        forget_in(&cache.join("org.nemomobile/thumbnails"), file);
    }
}

/// Core's hour (`remove_unused_files`), and some.
const RECENT: Duration = Duration::from_secs(70 * 60);

/// Written or read lately: core keeps such a file for now when its message goes.
pub(crate) fn is_recent(file: &str) -> bool {
    std::fs::metadata(file).is_ok_and(|about| {
        [about.modified(), about.accessed()]
            .into_iter()
            .flatten()
            .any(|time| time.elapsed().map_or(true, |age| age < RECENT))
    })
}

/// [`forget`] in `thumbnails`: all sizes, cropped or not.
fn forget_in(thumbnails: &Path, file: &str) {
    let name = format!("{}-", crate::pictures::sha1_hex(file));
    let Ok(entries) = std::fs::read_dir(thumbnails.join(name.get(..2).unwrap_or_default())) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&name) {
            if let Err(err) = std::fs::remove_file(entry.path()) {
                log_to_stderr(format_args!("piirit: removing a thumbnail: {err}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::forget_in;

    #[test]
    fn every_size_of_the_files_thumbnail_goes_and_no_other() {
        let dir = std::env::temp_dir().join(format!("piirit-thumbs-{}", std::process::id()));
        // `printf %s /blobs/ä.mp4 | sha1sum`
        let sum = "1bf11999025338b81910144d3a2305b350538bd8";
        let folder = dir.join("1b");
        std::fs::create_dir_all(&folder).expect("folder");
        let other = format!(
            "{}{}",
            sum.strip_suffix('8').expect("the sum's last digit"),
            '0'
        );
        for name in [
            format!("{sum}-256"),
            format!("{sum}-480F"),
            format!("{other}-256"),
        ] {
            std::fs::write(folder.join(name), "x").expect("thumbnail");
        }

        forget_in(&dir, "/blobs/ä.mp4");

        let left: Vec<String> = std::fs::read_dir(&folder)
            .expect("read")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(left, [format!("{other}-256")]);
    }
}
