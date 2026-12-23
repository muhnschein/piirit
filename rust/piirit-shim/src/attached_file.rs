//! What the file picked for sending is, for the card above the message field: type by suffix, a
//! contact card's contact, an app's name.
//!
//! Core reads a card or app itself once sent (message's `vcardContact`, `webxdcInfo`); this is
//! before.

use std::path::Path;

use qmetaobject::*;
use serde_json::Value;

use crate::chat::local_path;
use crate::core::connection;
use crate::{json, page_preview};

/// MIME type by suffix, core's (`guess_msgtype_from_path_suffix`), plus types only the icon tells
/// apart.
const TYPES: [(&str, &str); 60] = [
    ("3g2", "video/3gpp2"),
    ("3gp", "video/3gpp"),
    ("7z", "application/x-7z-compressed"),
    ("aac", "audio/aac"),
    ("avi", "video/x-msvideo"),
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("csv", "text/csv"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("flac", "audio/flac"),
    ("gif", "image/gif"),
    ("gz", "application/gzip"),
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    ("htm", "text/html"),
    ("html", "text/html"),
    ("jpe", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("json", "text/json"),
    ("log", "text/plain"),
    ("m4a", "audio/m4a"),
    ("m4b", "audio/m4a"),
    ("m4v", "video/mp4"),
    ("md", "text/markdown"),
    ("mka", "audio/x-matroska"),
    ("mkv", "video/x-matroska"),
    ("mov", "video/quicktime"),
    ("mp3", "audio/mpeg"),
    ("mp4", "video/mp4"),
    ("mpeg", "video/mpeg"),
    ("mpg", "video/mpeg"),
    ("odp", "application/vnd.oasis.opendocument.presentation"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("oga", "audio/ogg"),
    ("ogg", "audio/ogg"),
    ("ogv", "video/ogg"),
    ("opus", "audio/ogg"),
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("ppt", "application/vnd.ms-powerpoint"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("rar", "application/vnd.rar"),
    ("rtf", "application/rtf"),
    ("svg", "image/svg+xml"),
    ("tar", "application/x-tar"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("txt", "text/plain"),
    ("vcf", CARD),
    ("wav", "audio/wav"),
    ("webm", "video/webm"),
    ("webp", "image/webp"),
    ("wmv", "video/x-ms-wmv"),
    ("xdc", APP),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("zip", "application/zip"),
];
const CARD: &str = "text/vcard";
const APP: &str = "application/webxdc+zip";

/// What reading the file told.
#[derive(Debug, Default, PartialEq, Eq)]
struct Found {
    kind: &'static str,
    name: String,
    address: String,
    color: String,
}

/// What a picked file is.
///
/// ```qml
/// AttachedFile { id: about; path: root.filePath }
/// Label { text: about.name }
/// ```
#[derive(QObject, Default)]
pub struct AttachedFile {
    base: qt_base_class!(trait QObject),

    /// Picked file, path or URL; empty: none. Setting reads it.
    pub path: qt_property!(QString; WRITE set_path NOTIFY changed),
    /// Path as `file://` takes it, unescaped.
    pub local: qt_property!(QString; NOTIFY changed),
    /// MIME type by suffix; empty if unknown.
    pub mime: qt_property!(QString; NOTIFY changed),
    /// "contact" or "app" once read as such; else empty.
    pub kind: qt_property!(QString; NOTIFY changed),
    /// Card or app still being read: nothing to call it yet.
    pub reading: qt_property!(bool; NOTIFY changed),
    /// Contact's or app's name; empty if none.
    pub name: qt_property!(QString; NOTIFY changed),
    /// Contact's address.
    pub address: qt_property!(QString; NOTIFY changed),
    /// Contact's colour, core's.
    pub color: qt_property!(QString; NOTIFY changed),
    /// Any of the above changed.
    pub changed: qt_signal!(),

    /// Stale answers dropped; see `ChatInfo`.
    generation: u64,
}

impl AttachedFile {
    /// Set file; read it on change.
    pub fn set_path(&mut self, path: QString) {
        if self.path == path {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        let local = local_path(&path.to_string());
        let mime = mime_of(&local);
        self.path = path;
        self.local = local.as_str().into();
        self.mime = mime.into();
        self.show(&Found::default());
        if mime == CARD || mime == APP {
            self.read(local, mime);
        }
        self.changed();
    }

    fn show(&mut self, found: &Found) {
        self.reading = false;
        self.kind = found.kind.into();
        self.name = found.name.as_str().into();
        self.address = found.address.as_str().into();
        self.color = found.color.as_str().into();
    }

    fn read(&mut self, local: String, mime: &'static str) {
        let Some((rpc, runtime)) = connection() else {
            return;
        };
        self.reading = true;
        let generation = self.generation;
        let ptr: QPointer<Self> = QPointer::from(&*self);
        let done = queued_callback(move |found: Found| {
            let Some(this) = ptr.as_pinned() else { return };
            if this.borrow().generation == generation {
                this.borrow_mut().show(&found);
                this.borrow().changed();
            }
        });
        runtime.spawn(async move {
            done(if mime == CARD {
                rpc.call::<_, Value>("parse_vcard", (local,))
                    .await
                    .map(|contacts| contact(&contacts))
                    .unwrap_or_default()
            } else {
                tokio::task::spawn_blocking(move || app(Path::new(&local)))
                    .await
                    .unwrap_or_default()
            });
        });
    }
}

fn mime_of(path: &str) -> &'static str {
    let suffix = Path::new(path)
        .extension()
        .map(|suffix| suffix.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    TYPES
        .iter()
        .find(|(known, _)| *known == suffix)
        .map_or("", |(_, mime)| mime)
}

/// Card's first contact, as message shows it. None, or no key: core sends a plain file
/// (pinned: deltachat-jsonrpc/tests/real_server.rs).
fn contact(contacts: &Value) -> Found {
    let first = contacts.pointer("/0").unwrap_or(&Value::Null);
    if json::str_at(first, "key").is_empty() {
        return Found::default();
    }
    Found {
        kind: "contact",
        name: json::str_at(first, "displayName").to_string(),
        address: json::str_at(first, "addr").to_string(),
        color: json::str_at(first, "color").to_string(),
    }
}

fn app(path: &Path) -> Found {
    page_preview::app_name(path).map_or_else(Found::default, |name| Found {
        kind: "app",
        name,
        ..Found::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_type_is_read_off_the_suffix_whatever_its_case() {
        for (path, mime) in [
            ("/home/user/Pictures/IMG_2041.JPG", "image/jpeg"),
            ("/tmp/clip.final.mp4", "video/mp4"),
            ("/tmp/Morning song.mp3", "audio/mpeg"),
            ("/tmp/contact-1.vcf", CARD),
            ("/tmp/checkers.xdc", APP),
            ("/tmp/no suffix", ""),
            ("/tmp/dir.pdf/file", ""),
            ("/tmp/.zip", ""),
            ("/tmp/odd.xyz", ""),
        ] {
            assert_eq!(mime_of(path), mime, "{path}");
        }
    }

    #[test]
    fn a_card_is_a_contact_only_as_core_sends_one() {
        let card = |key: Value| json!([{"addr": "alice@example.org", "displayName": "Alice Peer", "color": "#00875a", "key": key}]);
        assert_eq!(
            contact(&card(json!("xjMEaywz"))),
            Found {
                kind: "contact",
                name: "Alice Peer".into(),
                address: "alice@example.org".into(),
                color: "#00875a".into(),
            }
        );
        assert_eq!(contact(&card(Value::Null)), Found::default());
        assert_eq!(contact(&json!([])), Found::default());
        assert_eq!(contact(&Value::Null), Found::default());
    }
}
