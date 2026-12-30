//! Notices an update installed under the running app.
//!
//! QML pages load from disk when first opened: after an update new pages meet old binary's types.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Inode plus mtime: rpm renames a new file into place, but may only touch one whose content stayed.
type Stamp = (u64, i64, i64);

static LOADED: OnceLock<(PathBuf, Option<Stamp>)> = OnceLock::new();

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.ino(), meta.mtime(), meta.mtime_nsec()))
}

/// Remember installed `file` as it was when app loaded it. First call counts.
pub fn remember(file: &Path) {
    LOADED.get_or_init(|| (file.to_path_buf(), stamp(file)));
}

/// Whether remembered file is another one now. Missing (mid-update, uninstalled): no.
pub(crate) fn replaced() -> bool {
    LOADED
        .get()
        .is_some_and(|(path, loaded)| differs(*loaded, stamp(path)))
}

fn differs(loaded: Option<Stamp>, now: Option<Stamp>) -> bool {
    matches!((loaded, now), (Some(loaded), Some(now)) if loaded != now)
}

#[cfg(test)]
mod tests {
    use super::{differs, stamp};

    #[test]
    fn only_a_file_put_in_place_of_the_loaded_one_is_an_update() {
        let dir = std::env::temp_dir().join(format!("piirit-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let (file, new) = (dir.join("piirit.qml"), dir.join("piirit.qml;new"));
        std::fs::write(&file, "Item {}").expect("write");
        let loaded = stamp(&file);
        assert!(!differs(loaded, stamp(&file)), "nothing happened");

        // As rpm does it: same content and mtime, renamed over.
        std::fs::copy(&file, &new).expect("copy");
        let mtime = std::fs::metadata(&file).and_then(|meta| meta.modified());
        std::fs::File::options()
            .write(true)
            .open(&new)
            .and_then(|open| open.set_modified(mtime?))
            .expect("same mtime");
        std::fs::rename(&new, &file).expect("rename");
        assert!(differs(loaded, stamp(&file)), "new file, same date");

        // Unchanged content: rpm may keep file and set its date only.
        let loaded = stamp(&file);
        std::fs::File::options()
            .write(true)
            .open(&file)
            .and_then(|open| open.set_modified(std::time::UNIX_EPOCH))
            .expect("touch");
        assert!(differs(loaded, stamp(&file)), "same file, new date");

        std::fs::remove_file(&file).expect("remove");
        assert!(!differs(loaded, stamp(&file)), "mid-update or uninstalled");
        std::fs::remove_dir_all(&dir).ok();
    }
}
