import QtQuick 2.0
import Sailfish.Silica 1.0
import Nemo.KeepAlive 1.2
import Piirit 1.0

/*
 * Voice recording in place of message field; own component, headless-testable. Recorder
 * here; page gets recording or nothing. Tap start, tap send (not hold: no accidental
 * release). Page hides field and attach button meanwhile. Length capped by relay size
 * (over 1.5 h), unshown: at cap, recording stops and sends. Call ends it too, unsent: kept
 * here for reader to send or drop.
 */
Item {
    id: root

    /// Recording possible here.
    readonly property bool available: recorder.available
    /// Running, finishing, or held.
    readonly property bool recording: recorder.recording || root.heldPath.length > 0
    /// Call rings or is on: its sound must not land in recording, nor recording hold mic.
    property bool callBusy: false
    onCallBusyChanged: {
        if (root.callBusy && recorder.recording && !root.sendAsked) {
            root.holding = true
            recorder.stop()
        }
    }
    /// Recording a call ended, waiting for reader; "" none.
    property string heldPath: ""
    /// Recording under way ends up held, not sent.
    property bool holding: false
    /// Send tapped, file still finishing.
    property bool sendAsked: false
    /// Relay max bytes (core limit; 0 = unknown). Recording stops at longest fit.
    property real limitBytes: 0
    /// Quality: 0 balanced, 1 less data. Sets bit rate.
    property int mediaQuality: 0
    /// App in front. Writable: tests set it.
    property bool appActive: Qt.application.state === Qt.ApplicationActive
    /// Done; `path` to send.
    signal recorded(string path)
    /// Asked to record during a call.
    signal refused()
    /// Failed; platform's message.
    signal failed(string message)

    /// Start into fresh capture.
    function start() {
        if (root.callBusy) {
            root.refused()
            return
        }
        if (root.recording || !recorder.available) {
            return
        }
        root.holding = false
        root.sendAsked = false
        var path = captures.new_path("voice", recorder.extension)
        if (path.length > 0) {
            recorder.start(path)
        }
    }

    /// Stop; hand over when finished.
    function send() {
        if (root.heldPath.length > 0) {
            var path = root.heldPath
            root.heldPath = ""
            root.recorded(path)
            return
        }
        root.holding = false
        root.sendAsked = true
        recorder.stop()
    }

    /// Stop and discard.
    function cancel() {
        recorder.cancel()
        root.dropHeld()
    }

    function dropHeld() {
        captures.discard(root.heldPath)
        root.heldPath = ""
    }

    // Nothing else knows of it.
    Component.onDestruction: root.dropHeld()

    /// m:ss from ms.
    function clock(milliseconds) {
        var total = Math.floor(milliseconds / 1000)
        var seconds = total % 60
        return Math.floor(total / 60) + ":" + (seconds < 10 ? "0" : "") + seconds
    }

    Captures {
        id: captures
        objectName: "captures"
        onError: root.failed(message)
    }

    VoiceRecorder {
        id: recorder
        objectName: "recorder"
        limit_bytes: root.limitBytes
        media_quality: root.mediaQuality
        onRecorded: {
            if (root.holding) {
                root.heldPath = path
            } else {
                root.recorded(path)
            }
        }
        onError: root.failed(message)
    }

    // Polled, not signalled: cheap while recording, none otherwise.
    Timer {
        id: ticker
        objectName: "ticker"
        interval: 250
        repeat: true
        running: recorder.recording
        onTriggered: recorder.poll()
    }

    // Lit while recording (no touch while speaking), app in front.
    DisplayBlanking {
        objectName: "voiceDisplay"
        preventBlanking: recorder.recording && root.appActive
    }

    // Own flag, not `visible` (see ReplyBar).
    readonly property bool shown: root.recording
    visible: root.shown
    height: root.shown ? Math.max(timeLabel.height, cancelButton.height) : 0

    // Red dot: recording.
    Rectangle {
        id: dot
        objectName: "recordingDot"
        anchors {
            left: parent.left
            leftMargin: Theme.horizontalPageMargin
            verticalCenter: parent.verticalCenter
        }
        width: recorder.recording ? Theme.paddingLarge : 0
        height: width
        radius: width / 2
        color: Theme.errorColor

        // Blink: stopped strip reads stopped.
        SequentialAnimation on opacity {
            running: recorder.recording
            loops: Animation.Infinite
            NumberAnimation { to: 0.2; duration: 600 }
            NumberAnimation { to: 1.0; duration: 600 }
        }
    }

    Label {
        id: timeLabel
        objectName: "recordingTime"
        anchors {
            left: dot.right
            leftMargin: Theme.paddingMedium
            right: cancelButton.left
            rightMargin: Theme.paddingMedium
            verticalCenter: parent.verticalCenter
        }
        truncationMode: TruncationMode.Fade
        color: Theme.primaryColor
        text: root.heldPath.length > 0
              //: A recorded voice message that waits to be sent; its length follows.
              ? qsTr("Voice message") + " · " + root.clock(recorder.duration_ms)
              //: Shown while a voice message records. %1 is the time so far, such as "0:07".
              : qsTr("Recording %1").arg(root.clock(recorder.duration_ms))
    }

    IconButton {
        id: cancelButton
        objectName: "cancelRecordingButton"
        anchors {
            right: parent.right
            verticalCenter: parent.verticalCenter
        }
        icon.source: "image://theme/icon-m-input-remove"
        icon.color: Theme.secondaryColor
        onClicked: root.cancel()
    }
}
