import QtQuick 2.0
import Nemo.Notifications 1.0
import Piirit 1.0

/*
 * Notifies unseen arrivals; withdraws once seen. One per chat, reused (`replacesId`),
 * counting up; phone's ones from before restart or profile switch taken over (`adopt`).
 * Edit updates it; deletion drops it or shows prior message: no banner, sound, screen.
 * ChatList decides arrivals, skips muted. Here: was reader there, how much to say (lock
 * screen shows anyone; `detail` follows setting).
 *
 * Taps return over D-Bus to window's NotifierTaps.qml; remote action names it.
 */
Item {
    id: notifier

    /// Profile chats belong to; tap names it (chat ids are per profile).
    property int accountId: 0
    /// Chat on screen; 0 for none.
    property int viewingChatId: 0
    /// Another page (picture, contact) over it: not seen either. Page binds it.
    property bool covered: false
    /// False in background: on screen isn't seen.
    property bool appActive: Qt.application.state === Qt.ApplicationActive
    /// 0 chat and message, 1 chat only, 2 arrival only. Page binds it: no setting read here,
    /// loads alone.
    property int detail: 0

    // `enabled` off: nothing announced. Page binds it.

    /// Reader wants none: every profile's withdrawn. Apart from `enabled`, off also where another
    /// page's notifier announces. Page binds it.
    property bool off: false
    onOffChanged: {
        if (off && notifier.built) {
            notifier.clearAll()
        }
    }

    // Fewer details asked for: shown ones too, at once. More: from next message on. Not as page
    // is built: shown ones follow setting already.
    onDetailChanged: {
        if (detail > 0 && enabled && notifier.built) {
            notifier.adopt()
            for (var id in notifier.notes) {
                notifier.redact(notifier.notes[id], notifier.counts[id] || 0)
            }
            notifier.others.forEach(function (note) { notifier.redact(note, note.itemCount) })
        }
    }

    /// chatId -> Notification.
    property var notes: ({})
    /// Other profiles' notifications, phone's own list at `adopt`.
    property var others: []
    property bool adopted: false
    /// `adopt` found this profile's chat up, `count` messages announced on it.
    signal tookOver(int chatId, int count)
    /// Platform took it down (swiped away, tapped, expired): its messages are done with.
    signal dismissed(int chatId)

    // Bindings from page come before own properties' values.
    property bool built: false
    Component.onCompleted: {
        notifier.built = true
        if (notifier.off) {
            notifier.clearAll()
        }
    }
    // Early enough for list to withdraw them, not before first frame.
    Timer {
        interval: 0
        running: notifier.built && notifier.enabled && notifier.accountId !== 0
        onTriggered: notifier.adopt()
    }
    // C++ objects, phone's notifications stay up.
    Component.onDestruction: {
        for (var id in notifier.notes) {
            hints.release(notifier.notes[id])
        }
        notifier.others.forEach(hints.release)
    }
    /// chatId -> chat name (notification may not say it).
    property var names: ({})
    /// chatId -> messages announced since notification up.
    property var counts: ({})

    /// Tap D-Bus name, NotifierTaps.qml's.
    readonly property string busName: "piirit.piirit"
    readonly property string busPath: "/"

    // Read chat = seen: drop its notification. Reader back at it: page's `tellSeen`.
    onViewingChatIdChanged: {
        if (viewingChatId !== 0 && notifier.seeing(viewingChatId)) {
            notifier.clear(viewingChatId)
        }
    }

    property Component noteComponent: Component {
        Notification {
            category: "x-nemo.messaging.im"
            appName: "Piirit"
            appIcon: "harbour-piirit"
        }
    }

    NotificationHints { id: hints }

    // Asks phone's list only; never published.
    Notification { id: phone }

    /// Take over chat notifications phone still holds: page and its notes go at quit, profile
    /// switch, notifications stay. Once, at first need: blocking D-Bus call.
    function adopt() {
        if (notifier.adopted) {
            return
        }
        notifier.adopted = true
        // Older versions left one per run for a chat: newest kept.
        var held = phone.notifications().sort(function (a, b) {
            return b.replacesId - a.replacesId
        })
        held.forEach(function (note) {
            var action = note.remoteActions.length > 0 ? note.remoteActions[0] : {}
            if (action.iface !== notifier.busName) {
                // Call's.
                hints.release(note)
                return
            }
            // Older versions' name chat alone, by `showChat`: whose profile's, unknown.
            var chatId = action.arguments[1]
            if (action.method !== "openChat" || action.arguments[0] !== notifier.accountId) {
                notifier.others.push(note)
            } else if (notifier.notes[chatId]) {
                note.close()
                hints.release(note)
            } else {
                notifier.keep(chatId, note, note.itemCount)
                notifier.tookOver(chatId, note.itemCount)
            }
        })
    }

    function keep(chatId, note, count) {
        // Edit must not raise it again. Own `close()` drops id first, so never signals here.
        note.closed.connect(function () {
            notifier.counts[chatId] = 0
            notifier.dismissed(chatId)
        })
        notifier.notes[chatId] = note
        notifier.counts[chatId] = count
    }

    /// `loud`: message arrived. Phone's category brings tone, screen on every publish; `chat`
    /// adds vibration, as stock Messages. Else light alone: no feedback at all puts it out,
    /// message still unread.
    function publish(note, loud) {
        hints.set(note, "x-nemo-feedback", loud ? "chat,chat_exists" : "communication_led")
        hints.set(note, "x-nemo-display-on", loud ? "true" : "false")
        note.publish()
    }

    /// Shown note, `count` messages, down to `detail`.
    function redact(note, count) {
        // No id: taken down. No body: says no more than arrivals already.
        if (note.replacesId === 0 || (notifier.detail < 2 && note.body === "")) {
            return
        }
        var says = notifier.wording(note.summary, "", "", count)
        if (says.summary !== note.summary || says.body !== note.body) {
            notifier.reword(note, says, count)
        }
    }

    /// Changed, nothing arrived: no banner.
    function reword(note, says, count) {
        note.summary = says.summary
        note.body = says.body
        note.previewSummary = ""
        note.previewBody = ""
        note.itemCount = count
        if (notifier.detail >= 2) {
            note.icon = ""
        }
        notifier.publish(note, false)
    }

    /// Chat name, "" none: title tap opens chat under until core says.
    function nameOf(chatId) {
        var name = notifier.names[chatId]
        return name ? name : ""
    }

    /// Notification text at detail. `sender` only in groups.
    function wording(chatName, sender, preview, count) {
        if (notifier.detail >= 2) {
            //: A notification that says no more than this. %n is how many arrived in one chat.
            return { summary: qsTr("%n new message(s)", "", count), body: "" }
        }
        if (notifier.detail === 1) {
            return { summary: chatName, body: qsTr("%n new message(s)", "", count) }
        }
        return {
            summary: chatName,
            body: sender.length > 0 ? sender + ": " + preview : preview
        }
    }

    /// Reader has that chat before them, or it is just opening.
    function seeing(chatId) {
        return appActive && !covered && chatId === viewingChatId
    }

    /// Announce message unless seen. `picture`: chat's picture file, "" none.
    function arrived(chatId, chatName, sender, preview, picture) {
        if (!notifier.enabled) {
            return
        }
        if (notifier.seeing(chatId)) {
            return
        }
        notifier.adopt()
        var note = notifier.notes[chatId]
        if (!note) {
            note = noteComponent.createObject(notifier)
            if (!note) {
                return
            }
            notifier.keep(chatId, note, 0)
        }
        notifier.names[chatId] = chatName
        var count = (notifier.counts[chatId] || 0) + 1
        notifier.counts[chatId] = count
        var says = notifier.wording(chatName, sender, preview, count)
        // Banner and entry: previewed pair pops up.
        note.summary = says.summary
        note.body = says.body
        note.previewSummary = says.summary
        note.previewBody = says.body
        note.itemCount = count
        // Platform shows it beside text (image-path hint); arrival-only detail names no chat.
        note.icon = notifier.detail >= 2 || !picture ? "" : picture
        note.timestamp = new Date()
        note.remoteActions = [{
            "name": "default",
            "service": notifier.busName,
            "path": notifier.busPath,
            "iface": notifier.busName,
            "method": "openChat",
            "arguments": [notifier.accountId, chatId]
        }]
        notifier.publish(note, true)
    }

    /// Restate after edit/delete with `unread` now; zero withdraws. None up: nothing raised;
    /// same text: unchanged.
    function restated(chatId, chatName, sender, preview, unread) {
        if (!notifier.enabled) {
            return
        }
        notifier.adopt()
        var note = notifier.notes[chatId]
        var shown = notifier.counts[chatId] || 0
        if (!note || shown === 0) {
            return
        }
        if (unread === 0) {
            notifier.clear(chatId)
            return
        }
        var count = Math.min(shown, unread)
        var says = notifier.wording(chatName, sender, preview, count)
        if (says.summary === note.summary && says.body === note.body
                && count === shown) {
            return
        }
        notifier.names[chatId] = chatName
        notifier.counts[chatId] = count
        notifier.reword(note, says, count)
    }

    /// Withdraw chat's notification.
    function clear(chatId) {
        if (!notifier.enabled) {
            return
        }
        notifier.adopt()
        var note = notifier.notes[chatId]
        if (note) {
            note.close()
        }
        notifier.counts[chatId] = 0
    }

    /// Withdraw all, every profile's, counts zeroed.
    function clearAll() {
        notifier.adopt()
        for (var id in notifier.notes) {
            notifier.notes[id].close()
            notifier.counts[id] = 0
        }
        notifier.others.forEach(function (note) { note.close() })
        notifier.others = []
    }

    /// Chats with a notification up. For tests.
    function publishedCount() {
        var total = 0
        for (var id in notifier.notes) {
            if (notifier.notes[id].isPublished) {
                total += 1
            }
        }
        return total
    }
}
