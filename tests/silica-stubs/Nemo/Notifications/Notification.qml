import QtQuick 2.0
import "Phone.js" as Phone

// Stub: device-only Notification. Records raise and take-down. Same idea as
// tests/silica-stubs/Sailfish/Silica.
QtObject {
    property string appName
    property string appIcon
    property string icon
    property string summary
    property string body
    property string previewSummary
    property string previewBody
    property string category
    // Real enum on C++ class: `Notification.Critical` resolves here.
    enum Urgency { Low, Normal, Critical }
    // Normal.
    property int urgency: 1
    property int itemCount: 1
    property var timestamp
    property var remoteActions: []
    property int replacesId: 0

    // What the tests read.
    property bool isPublished: false
    property int publishCount: 0
    property int closeCount: 0
    // Publishes that pop up over the screen: platform shows banner when preview text set.
    property int bannerCount: 0

    function publish() {
        isPublished = true
        publishCount += 1
        if (previewSummary !== "" || previewBody !== "") {
            bannerCount += 1
        }
        // Real one allocates id on first publish, reuses it.
        Phone.show(this)
    }

    // Real one: C++ only (NotificationHints calls it).
    property var hints: ({})
    function setHintValue(hint, value) {
        hints[hint] = value
    }

    Component.onCompleted: Phone.objects.push(this)
    Component.onDestruction: {
        var gone = Phone.objects.indexOf(this)
        Phone.objects.splice(gone, 1)
    }

    function notifications() {
        return Phone.list(Qt.createComponent("Notification.qml"))
    }

    // Real one: platform took it down (reason: 0 expired, 1 dismissed by user, 2 closed).
    signal closed(int reason)

    // Tests: platform takes it down, as real one hears it (`checkNotificationClosed`).
    function closeOutside(reason) {
        if (replacesId === 0) {
            return
        }
        Phone.takeDown(replacesId, reason)
    }

    function close() {
        isPublished = false
        closeCount += 1
        // Own `closed` stays silent: id goes first.
        var id = replacesId
        replacesId = 0
        if (id !== 0) {
            Phone.takeDown(id, 2)
        }
    }
}
