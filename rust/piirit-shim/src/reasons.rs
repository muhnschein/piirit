//! Why something failed, for `error` signals. `qml/js/Errors.js` words them for the reader;
//! details go to the log. Core's own messages are translated already (`set_stock_strings`).

/// Scanned or pasted text leads to no chat.
pub(crate) const NOT_AN_INVITE: &str = "not an invite";
/// Existing group took some of the picked people, or none.
pub(crate) const PEOPLE_NOT_ADDED: &str = "people not added";
/// New group is there, some picked people not in it.
pub(crate) const GROUP_WITHOUT_PEOPLE: &str = "group without people";
/// New group is there, its picture not.
pub(crate) const GROUP_WITHOUT_PICTURE: &str = "group without picture";
/// New channel is there, its picture not.
pub(crate) const CHANNEL_WITHOUT_PICTURE: &str = "channel without picture";
/// File could not be written.
pub(crate) const NOT_SAVED: &str = "not saved";
/// File could not be written: no space.
pub(crate) const STORAGE_FULL: &str = "storage full";

/// Reason a file could not be written, from system's error.
pub(crate) fn not_saved(err: &std::io::Error) -> &'static str {
    eprintln!("piirit: cannot write a file: {err}");
    // ENOSPC, EDQUOT. `ErrorKind::StorageFull`: newer than Rust 1.75.
    match err.raw_os_error() {
        Some(28 | 122) => STORAGE_FULL,
        _ => NOT_SAVED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_has_words() {
        let words = include_str!("../../../qml/js/Errors.js");
        for reason in [
            NOT_AN_INVITE,
            PEOPLE_NOT_ADDED,
            GROUP_WITHOUT_PEOPLE,
            GROUP_WITHOUT_PICTURE,
            CHANNEL_WITHOUT_PICTURE,
            NOT_SAVED,
            STORAGE_FULL,
            "not started",
            "nothing was recorded",
            &deltachat_jsonrpc::RpcError::TransportClosed.to_string(),
            &deltachat_jsonrpc::RpcError::Timeout {
                method: "send_msg".to_string(),
                seconds: 60,
            }
            .to_string(),
        ] {
            assert!(
                words.contains(&format!("case \"{reason}\":")),
                "{reason:?} reaches the reader as it is"
            );
        }
    }

    #[test]
    fn a_full_storage_is_named() {
        for (code, reason) in [(28, STORAGE_FULL), (122, STORAGE_FULL), (5, NOT_SAVED)] {
            assert_eq!(not_saved(&std::io::Error::from_raw_os_error(code)), reason);
        }
    }
}
