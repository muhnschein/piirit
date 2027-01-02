//! Qt/QML layer over `deltachat-jsonrpc`: [`DeltaChatCore`] is a `QObject`,
//! chat and message lists are `QAbstractListModel`s.
//!
//! Needs Qt5 dev headers to build.

// Forced by qmetaobject macros: wildcard imports, generated QObject impl, by-value QString.
#![allow(
    clippy::wildcard_imports,
    clippy::useless_transmute,
    clippy::needless_pass_by_value
)]
// cpp! macro recursion: default 128 too low for pictures.rs; mic_watch.rs needs >1024.
#![recursion_limit = "2048"]

mod attached_file;
mod backup;
mod call_host;
mod call_link;
mod calls;
mod capture;
mod chat;
mod chat_info;
mod chat_media;
mod chatlist;
mod connectivity;
mod contact_card;
mod contacts;
mod core;
mod encryption;
mod entities;
mod full_text;
mod html;
mod json;
mod links;
mod location;
mod maps;
mod markdown;
mod media;
mod message_info;
mod mic_watch;
mod models;
mod mute;
mod notification_hints;
mod page_preview;
#[cfg(test)]
mod parser_checks;
mod pictures;
mod pinned;
mod prefetch;
mod profile;
mod qr;
mod reactions;
mod reasons;
mod recorder;
mod runtime;
mod saver;
mod search;
mod second_device;
mod signup;
mod sounds;
mod stickers;
mod thumbnails;
mod transcripts;
mod transports;
mod unread;
mod update;
mod video;
mod video_sizes;
mod voice;
mod web_profile;
mod webp;
mod webxdc;
mod webxdc_host;
mod webxdc_realtime;

/// `Debug` by name only: fields hold what people wrote, and Qt's base has none.
macro_rules! debug_by_name {
    ($($name:ident),* $(,)?) => {
        $(impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        })*
    };
}
debug_by_name!(
    AccountItem,
    AttachedFile,
    Backup,
    Call,
    Captures,
    ChatInfo,
    ChatList,
    ChatListItem,
    ChatMedia,
    ChatMessages,
    ChatPrefetch,
    ContactCard,
    ContactItem,
    ContactList,
    DeltaChatCore,
    EncryptionInfo,
    FileSaver,
    FullText,
    LiveLocation,
    LocationMap,
    MessageInfo,
    MessageListItem,
    MessageReactions,
    MicWatch,
    MicWatcher,
    MuteState,
    NotificationHints,
    PinnedMessages,
    Profile,
    QrCode,
    QrScanner,
    ReaderItem,
    ReactorItem,
    SearchItem,
    SearchResults,
    SecondDevice,
    SoundFacts,
    StickerCollection,
    StickerItem,
    Transcriber,
    Transcript,
    TransportItem,
    Transports,
    VideoTurn,
    VoiceRecorder,
    WebxdcApp,
    WebxdcStore,
);

pub use crate::attached_file::AttachedFile;
pub use crate::backup::Backup;
pub use crate::call_host::prepare_media_plugins;
pub use crate::calls::Call;
pub use crate::capture::Captures;
pub use crate::chat::{local_day_number, ChatMessages};
pub use crate::chat_info::ChatInfo;
pub use crate::chat_media::ChatMedia;
pub use crate::chatlist::ChatList;
pub use crate::contact_card::ContactCard;
pub use crate::contacts::ContactList;
pub use crate::core::{
    core_settled, server_path, server_pid, shutdown, DeltaChatCore, BUNDLED_SERVER,
    DEFAULT_PROVIDER_QR, HANDLED_EVENT_KINDS,
};
pub use crate::encryption::EncryptionInfo;
pub use crate::full_text::FullText;
pub use crate::location::LiveLocation;
pub use crate::maps::LocationMap;
pub use crate::message_info::MessageInfo;
pub use crate::mic_watch::{MicState, MicWatch, MicWatcher};
pub use crate::mute::MuteState;
pub use crate::notification_hints::NotificationHints;
pub use crate::pictures::{install as install_pictures, render as render_picture};
pub use crate::pinned::PinnedMessages;
pub use crate::prefetch::ChatPrefetch;
pub use crate::profile::Profile;
pub use crate::qr::{QrCode, QrScanner};
pub use crate::reactions::MessageReactions;
pub use crate::recorder::VoiceRecorder;
pub use crate::saver::FileSaver;
pub use crate::search::SearchResults;
pub use crate::second_device::SecondDevice;
pub use crate::sounds::SoundFacts;
pub use crate::stickers::StickerCollection;
pub use crate::transcripts::{
    Transcriber, Transcript, MODEL_ABSENT, MODEL_DOWNLOADING, MODEL_FAILED, MODEL_READY,
    STATE_DONE, STATE_FAILED, STATE_NONE, STATE_NO_SPEECH, STATE_OTHER_LANGUAGE, STATE_QUEUED,
    STATE_RUNNING,
};
pub use crate::transports::Transports;
pub use crate::update::remember as remember_installed;
pub use crate::video::{recodes_running, VideoTurn};
pub use crate::web_profile::{prepare as prepare_web_engine, prepared as web_engine_prepared};
pub use crate::webxdc::{WebxdcApp, WebxdcStore};

/// Register shim's QML types; app and tests.
#[allow(clippy::too_many_lines)] // One line per type.
pub fn register_qml_types() {
    webp::install();
    // `c"..."` literals need Rust 1.77; Sailfish floor is 1.75.
    let (Ok(uri), Ok(messages), Ok(list)) = (
        std::ffi::CStr::from_bytes_with_nul(b"Piirit\0"),
        std::ffi::CStr::from_bytes_with_nul(b"ChatMessages\0"),
        std::ffi::CStr::from_bytes_with_nul(b"ChatList\0"),
    ) else {
        return;
    };
    let (Ok(contacts), Ok(search), Ok(profile), Ok(prefetch)) = (
        std::ffi::CStr::from_bytes_with_nul(b"ContactList\0"),
        std::ffi::CStr::from_bytes_with_nul(b"SearchResults\0"),
        std::ffi::CStr::from_bytes_with_nul(b"Profile\0"),
        std::ffi::CStr::from_bytes_with_nul(b"ChatPrefetch\0"),
    ) else {
        return;
    };
    let (Ok(info), Ok(media), Ok(full), Ok(sounds)) = (
        std::ffi::CStr::from_bytes_with_nul(b"ChatInfo\0"),
        std::ffi::CStr::from_bytes_with_nul(b"ChatMedia\0"),
        std::ffi::CStr::from_bytes_with_nul(b"FullText\0"),
        std::ffi::CStr::from_bytes_with_nul(b"SoundFacts\0"),
    ) else {
        return;
    };
    let (Ok(qr_code), Ok(qr_scanner), Ok(saver), Ok(attached_file)) = (
        std::ffi::CStr::from_bytes_with_nul(b"QrCode\0"),
        std::ffi::CStr::from_bytes_with_nul(b"QrScanner\0"),
        std::ffi::CStr::from_bytes_with_nul(b"FileSaver\0"),
        std::ffi::CStr::from_bytes_with_nul(b"AttachedFile\0"),
    ) else {
        return;
    };
    let (Ok(captures), Ok(recorder), Ok(webxdc), Ok(store)) = (
        std::ffi::CStr::from_bytes_with_nul(b"Captures\0"),
        std::ffi::CStr::from_bytes_with_nul(b"VoiceRecorder\0"),
        std::ffi::CStr::from_bytes_with_nul(b"WebxdcApp\0"),
        std::ffi::CStr::from_bytes_with_nul(b"WebxdcStore\0"),
    ) else {
        return;
    };
    let (Ok(backup), Ok(transports), Ok(second_device), Ok(call)) = (
        std::ffi::CStr::from_bytes_with_nul(b"Backup\0"),
        std::ffi::CStr::from_bytes_with_nul(b"Transports\0"),
        std::ffi::CStr::from_bytes_with_nul(b"SecondDevice\0"),
        std::ffi::CStr::from_bytes_with_nul(b"Call\0"),
    ) else {
        return;
    };
    let (Ok(mic_watch), Ok(location_map), Ok(live_location), Ok(transcriber), Ok(transcript)) = (
        std::ffi::CStr::from_bytes_with_nul(b"MicWatch\0"),
        std::ffi::CStr::from_bytes_with_nul(b"LocationMap\0"),
        std::ffi::CStr::from_bytes_with_nul(b"LiveLocation\0"),
        std::ffi::CStr::from_bytes_with_nul(b"Transcriber\0"),
        std::ffi::CStr::from_bytes_with_nul(b"Transcript\0"),
    ) else {
        return;
    };
    let (Ok(encryption), Ok(mute), Ok(pinned), Ok(video_turn), Ok(contact_card)) = (
        std::ffi::CStr::from_bytes_with_nul(b"EncryptionInfo\0"),
        std::ffi::CStr::from_bytes_with_nul(b"MuteState\0"),
        std::ffi::CStr::from_bytes_with_nul(b"PinnedMessages\0"),
        std::ffi::CStr::from_bytes_with_nul(b"VideoTurn\0"),
        std::ffi::CStr::from_bytes_with_nul(b"ContactCard\0"),
    ) else {
        return;
    };
    let (Ok(notification_hints), Ok(message_info), Ok(reactions), Ok(stickers)) = (
        std::ffi::CStr::from_bytes_with_nul(b"NotificationHints\0"),
        std::ffi::CStr::from_bytes_with_nul(b"MessageInfo\0"),
        std::ffi::CStr::from_bytes_with_nul(b"MessageReactions\0"),
        std::ffi::CStr::from_bytes_with_nul(b"StickerCollection\0"),
    ) else {
        return;
    };
    qmetaobject::qml_register_type::<ChatMessages>(uri, 1, 0, messages);
    qmetaobject::qml_register_type::<ChatList>(uri, 1, 0, list);
    qmetaobject::qml_register_type::<ContactList>(uri, 1, 0, contacts);
    qmetaobject::qml_register_type::<SearchResults>(uri, 1, 0, search);
    qmetaobject::qml_register_type::<Profile>(uri, 1, 0, profile);
    qmetaobject::qml_register_type::<ChatPrefetch>(uri, 1, 0, prefetch);
    qmetaobject::qml_register_type::<ChatInfo>(uri, 1, 0, info);
    qmetaobject::qml_register_type::<ChatMedia>(uri, 1, 0, media);
    qmetaobject::qml_register_type::<FullText>(uri, 1, 0, full);
    qmetaobject::qml_register_type::<QrCode>(uri, 1, 0, qr_code);
    qmetaobject::qml_register_type::<QrScanner>(uri, 1, 0, qr_scanner);
    qmetaobject::qml_register_type::<FileSaver>(uri, 1, 0, saver);
    qmetaobject::qml_register_type::<Captures>(uri, 1, 0, captures);
    qmetaobject::qml_register_type::<VoiceRecorder>(uri, 1, 0, recorder);
    qmetaobject::qml_register_type::<WebxdcApp>(uri, 1, 0, webxdc);
    qmetaobject::qml_register_type::<WebxdcStore>(uri, 1, 0, store);
    qmetaobject::qml_register_type::<Backup>(uri, 1, 0, backup);
    qmetaobject::qml_register_type::<Transports>(uri, 1, 0, transports);
    qmetaobject::qml_register_type::<SecondDevice>(uri, 1, 0, second_device);
    qmetaobject::qml_register_type::<Call>(uri, 1, 0, call);
    qmetaobject::qml_register_type::<MicWatch>(uri, 1, 0, mic_watch);
    qmetaobject::qml_register_type::<LocationMap>(uri, 1, 0, location_map);
    qmetaobject::qml_register_type::<LiveLocation>(uri, 1, 0, live_location);
    qmetaobject::qml_register_type::<Transcriber>(uri, 1, 0, transcriber);
    qmetaobject::qml_register_type::<Transcript>(uri, 1, 0, transcript);
    qmetaobject::qml_register_type::<EncryptionInfo>(uri, 1, 0, encryption);
    qmetaobject::qml_register_type::<MuteState>(uri, 1, 0, mute);
    qmetaobject::qml_register_type::<PinnedMessages>(uri, 1, 0, pinned);
    qmetaobject::qml_register_type::<VideoTurn>(uri, 1, 0, video_turn);
    qmetaobject::qml_register_type::<ContactCard>(uri, 1, 0, contact_card);
    qmetaobject::qml_register_type::<AttachedFile>(uri, 1, 0, attached_file);
    qmetaobject::qml_register_type::<NotificationHints>(uri, 1, 0, notification_hints);
    qmetaobject::qml_register_type::<SoundFacts>(uri, 1, 0, sounds);
    qmetaobject::qml_register_type::<MessageInfo>(uri, 1, 0, message_info);
    qmetaobject::qml_register_type::<MessageReactions>(uri, 1, 0, reactions);
    qmetaobject::qml_register_type::<StickerCollection>(uri, 1, 0, stickers);
}
pub use deltachat_jsonrpc::log_line;
pub use models::{
    AccountItem, ChatListItem, ChatListModel, ContactItem, ContactListModel, MessageListItem,
    MessageListModel, ReactorItem, ReactorListModel, ReaderItem, ReaderListModel, SearchItem,
    SearchListModel, StickerItem, StickerListModel, TransportItem, TransportListModel,
};
