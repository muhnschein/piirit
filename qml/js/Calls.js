// Call labels for chat row and Calls page.
//
// No `.pragma library`: qsTr() needs importing file's context.

/// Call row first line: kind or outcome, Delta Chat's words (its translations). `state`:
/// Alerting, Active, Completed, Missed, Declined, Canceled.
function title(state, hasVideo) {
    if (state === "Missed") {
        return qsTr("Missed call")
    }
    if (state === "Declined") {
        return qsTr("Declined call")
    }
    if (state === "Canceled") {
        return qsTr("Canceled call")
    }
    return hasVideo ? qsTr("Video call") : qsTr("Audio call")
}

/// Second line: length, or ringing; none if never connected.
function detail(state, duration, outgoing) {
    if (state === "Completed") {
        if (duration < 60) {
            //: How long a call lasted, when it was shorter than a minute.
            return qsTr("Less than 1 minute")
        }
        //: How long a call lasted. %n is whole minutes.
        return qsTr("%n minute(s) duration", "", Math.floor(duration / 60))
    }
    if (state === "Alerting") {
        return outgoing ? qsTr("Ringing…") : qsTr("Incoming call")
    }
    return ""
}

/// Call that didn't happen: warning colour.
function failed(state) {
    return state === "Missed" || state === "Declined" || state === "Canceled"
}

/// Call page's words (its context: translated there), or connected time, short. Ended: says so.
function underWay(call, now) {
    switch (call.state) {
    case "starting":
    case "connecting": return qsTranslate("CallPage", "Connecting…")
    case "calling": return call.sent ? qsTranslate("CallPage", "Ringing…")
                                     : qsTranslate("CallPage", "Connecting…")
    case "reconnecting": return qsTranslate("CallPage", "Reconnecting…")
    case "ended": return call.end_reason === "failed" ? qsTranslate("CallPage", "Call failed")
                                                      : qsTranslate("CallPage", "Call ended")
    case "connected": break
    default: return ""
    }
    var seconds = Math.max(0, Math.floor(now / 1000 - call.connected_at))
    var parts = [Math.floor(seconds / 60) % 60, seconds % 60]
    if (seconds >= 3600) {
        parts.unshift(Math.floor(seconds / 3600))
    }
    return parts.map(function (part) { return (part < 10 ? "0" : "") + part }).join(":")
}
