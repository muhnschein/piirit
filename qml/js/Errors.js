// Shim's reasons (rust/piirit-shim/src/reasons.rs) in reader's words. No `.pragma library`:
// qsTr() needs importing component's context.

/// Words for `reason`; anything else (core's message, page's own words) as is.
function words(reason) {
    // Core (2.73) has system's and SQLite's words for a full storage: ENOSPC, EDQUOT, SQLITE_FULL.
    if (/\(os error (28|122)\)|database or disk is full/.test(reason)) {
        return qsTr("The storage is full.")
    }
    // Core (2.73), any language: no name found, or no address answered (ENETUNREACH, ETIMEDOUT,
    // ECONNREFUSED, EHOSTUNREACH). Or call that never left phone (calls.rs).
    if (reason === "not-sent" || /Could not find DNS resolutions for|All connection attempts failed|\(os error (101|110|111|113)\)/
            .test(reason)) {
        //: Shown when a new profile or relay cannot be set up because the server does not answer.
        return qsTr("The server could not be reached. Please check your internet connection.")
    }
    // GStreamer: recorder could not write on.
    if (/^Internal data stream error/.test(reason)) {
        reason = "not saved"
    }
    // Backup not written: folder takes no file (first), or its writing broke off. Core (2.73) has
    // paths, codes behind it; it logs them too.
    if (/^(could not export database|Exporting backup to file failed): /.test(reason)) {
        reason = "not saved"
    }
    switch (reason) {
    case "not started":
        return qsTr("Piirit is not ready. Please try again, or restart Piirit.")
    case "not-connected":
        //: On the call screen, after a call that was answered, but the two phones could not reach
        //: each other. Some networks do not let calls through.
        return qsTr("No connection could be made. Another network may help.")
    case "no answer":
        //: Shown when something the reader asked for, such as sending a message, got no answer
        //: from the core of the app. It may still have worked.
        return qsTr("There was no answer. Please check whether it worked before you try again.")
    case "not an invite":
        //: Shown after scanning a QR code or opening a link that leads to no contact, group or
        //: channel.
        return qsTr("This is not an invite code or invite link.")
    case "card without key":
        //: Shown after opening a contact card from a message, when the card has no key that
        //: messages to this contact could be encrypted with. "Key" as in "Key missing".
        return qsTr("You cannot write to this contact because the contact card has no valid key.")
    case "people not added":
        return qsTr("Some people could not be added.")
    case "nothing was recorded":
        return qsTr("Nothing was recorded.")
    case "not saved":
        return qsTr("The file could not be saved.")
    case "storage full":
        return qsTr("The file could not be saved because the storage is full.")
    }
    return reason
}
