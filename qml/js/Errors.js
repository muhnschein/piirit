// Shim's reasons (rust/piirit-shim/src/reasons.rs) in reader's words. No `.pragma library`:
// qsTr() needs importing component's context.

/// Words for `reason`; anything else (core's message, page's own words) as is.
function words(reason) {
    switch (reason) {
    case "not started":
        return qsTr("Piirit is not ready. Please try again, or restart Piirit.")
    case "no answer":
        //: Shown when something the reader asked for, such as sending a message, got no answer
        //: from the core of the app. It may still have worked.
        return qsTr("There was no answer. Please check whether it worked before you try again.")
    case "not an invite":
        //: Shown after scanning a QR code or opening a link that leads to no contact, group or
        //: channel.
        return qsTr("This is not an invite code or invite link.")
    case "people not added":
        return qsTr("Some people could not be added.")
    case "group without people":
        return qsTr("The group was created, but some people could not be added.")
    case "group without picture":
        return qsTr("The group was created, but its picture could not be set.")
    case "channel without picture":
        return qsTr("The channel was created, but its picture could not be set.")
    case "nothing was recorded":
        return qsTr("Nothing was recorded.")
    case "not saved":
        return qsTr("The file could not be saved.")
    case "storage full":
        return qsTr("The file could not be saved because the storage is full.")
    }
    return reason
}
