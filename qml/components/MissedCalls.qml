import QtQuick 2.0
import Nemo.Notifications 1.0
import Piirit 1.0
import "."

/*
 * Missed-call notifications, phone's category: one per chat, latest call; chat holds each as
 * row. Gone once chat is before reader, or call returned. Say no more than reader lets message
 * notifications (Notifier.qml). Taps: CallCenter.qml's adaptor.
 */
Item {
    id: root

    /// CallCenter.qml: makes remote actions.
    property var calls: null

    /// CallCenter.qml's words.
    property string word: ""
    property string callBackWord: ""

    /// "account:chat" -> Notification.
    property var notes: ({})
    /// Phone asked for those from before app was closed.
    property bool adopted: false
    property bool built: false
    Component.onCompleted: built = true

    /// 2: no names, as Notifier.qml's.
    readonly property int detail: Settings.notificationDetail
    onDetailChanged: {
        if (root.built && root.detail >= 2) {
            root.adopt()
            for (var key in root.notes) {
                var note = root.notes[key]
                // Swiped away: stays so.
                if (note.replacesId !== 0) {
                    root.say(note, "")
                    root.publish(note, false)
                }
            }
        }
    }
    readonly property bool off: Settings.notificationsEnabled === false
    onOffChanged: {
        if (root.built && root.off) {
            root.adopt()
            for (var key in root.notes) {
                root.drop(key)
            }
        }
    }

    Component {
        id: noteComponent
        Notification {
            category: "x-nemo.call.missed"
            appName: "Piirit"
            appIcon: "harbour-piirit"
        }
    }

    NotificationHints { id: hints }

    // C++ objects, phone's notifications stay up.
    Component.onDestruction: {
        for (var key in root.notes) {
            hints.release(root.notes[key])
        }
    }

    function adopt() {
        if (root.adopted) {
            return
        }
        root.adopted = true
        phone.notifications().forEach(function (note) {
            var tap = note.remoteActions.length > 0 ? note.remoteActions[0] : {}
            var key = tap.iface === "piirit.piirit.Call" && tap.method === "showChat"
                    ? tap.arguments.join(":") : ""
            if (key === "" || root.notes[key]) {
                hints.release(note)
            } else {
                root.notes[key] = note
            }
        })
    }

    // Never published: asks phone for this app's.
    Notification { id: phone }

    function say(note, name) {
        var missed = "📞 " + root.word
        note.summary = root.detail >= 2 ? missed : name
        note.body = root.detail >= 2 ? "" : missed
    }

    /// `loud`: category's own, said each time, as quiet stays on note. Quiet: light alone.
    function publish(note, loud) {
        note.previewSummary = loud ? note.summary : ""
        note.previewBody = loud ? note.body : ""
        hints.set(note, "x-nemo-feedback", loud ? "call_exists" : "communication_led")
        hints.set(note, "x-nemo-display-on", loud ? "true" : "false")
        note.publish()
    }

    function missed(accountId, chatId, name) {
        if (root.off) {
            return
        }
        root.adopt()
        var key = accountId + ":" + chatId
        var note = root.notes[key]
        // Swiped away, or its adopted object: new one.
        if (!note || note.replacesId === 0) {
            root.drop(key)
            note = noteComponent.createObject(root)
            root.notes[key] = note
        }
        root.say(note, name)
        note.timestamp = new Date()
        note.remoteActions = [
            root.calls.action("default", "", "showChat", [accountId, chatId]),
            root.calls.action("callBack", root.callBackWord, "callBack", [accountId, chatId])
        ]
        root.publish(note, true)
    }

    function drop(key) {
        var note = root.notes[key]
        if (note) {
            delete root.notes[key]
            note.close()
            hints.release(note)
        }
    }

    function withdraw(accountId, chatId) {
        root.adopt()
        root.drop(accountId + ":" + chatId)
    }

    /// Tapped, nothing done with it: phone took it down, back up quietly.
    function keep(accountId, chatId) {
        root.adopt()
        var note = root.notes[accountId + ":" + chatId]
        if (note) {
            note.close()
            root.publish(note, false)
        }
    }
}
