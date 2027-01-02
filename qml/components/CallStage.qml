import QtQuick 2.0
import QtSensors 5.0
import Sailfish.Silica 1.0
import "../js/Calls.js" as Calls
import "../js/Viewfinder.js" as Viewfinder
import "."

/*
 * What a call keeps on the window while its page comes and goes: media page (sound, pictures),
 * their picture small over every page, or line atop each (CallLine.qml), ear shield.
 *
 * Window items don't turn with pages: line and picture turned here.
 */
Item {
    id: stage

    /// Window's CallCenter.
    property Item center: null
    /// Window's page stack.
    property var stack: null
    /// Anchored items line pushes down, as Silica fills window with them.
    property var below: []
    /// App in front. Writable: tests.
    property bool appActive: Qt.application.state === Qt.ApplicationActive

    readonly property QtObject call: stage.center !== null ? stage.center.call : null
    readonly property var page: stage.center !== null ? stage.center.page : null
    readonly property bool inCall: stage.center !== null && stage.center.inCall
    readonly property bool video: stage.inCall
                                  && (stage.call.local_video || stage.call.remote_video)
    /// Call page holds media: till it is off screen, so picture leaves with it.
    readonly property bool inPage: !!stage.page && stage.page.holdsMedia === true
    /// Camera lent to another page: no pictures drawn, line in their place.
    readonly property bool small: stage.video && !stage.inPage && !stage.center.cameraLent
    readonly property bool lineWanted: stage.center !== null && !stage.center.pageUp
                                   && !stage.center.placing
                                   && (stage.center.endUnseen
                                       || (stage.inCall && (!stage.video
                                                            || stage.center.cameraLent)))

    /// Not while pages move: both would jump.
    property bool lineUp: false
    onLineWantedChanged: stage.followPages()
    Connections {
        target: stage.stack
        onBusyChanged: stage.followPages()
    }
    function followPages() {
        if (stage.stack.busy !== true) {
            stage.lineUp = stage.lineWanted
        }
    }

    /// Line's way in, 0 to 1.
    property real lineShare: stage.lineUp ? 1 : 0
    Behavior on lineShare {
        NumberAnimation { duration: stage.lineTime; easing.type: Easing.InOutQuad }
    }
    /// ms. Writable: tests.
    property int lineTime: 200

    /// Pages' turn, clockwise.
    readonly property int turn: stage.stack && stage.stack.currentPage
                                ? Viewfinder.pageTurn(stage.stack.currentPage.orientation) : 0

    readonly property bool turning: !!stage.stack && !!stage.stack.currentPage
                                    && stage.stack.currentPage.orientationTransitionRunning === true
    onTurningChanged: {
        if (!stage.turning) {
            turnedLate.restart()
        }
    }
    // Engine's picture is sideways, then black, this long after page (E4504). Also where page
    // comes up turned already.
    readonly property int pictureTurn: stage.inPage ? 0 : stage.turn
    onPictureTurnChanged: turnedLate.restart()
    Timer {
        id: turnedLate
        objectName: "turnedLate"
        interval: 500
    }
    property real pictureShare: stage.turning || turnedLate.running ? 0 : 1
    Behavior on pictureShare { NumberAnimation { duration: Math.min(150, stage.lineTime) } }

    property real now: Date.now()
    readonly property string status: !stage.call ? "" : Calls.underWay(stage.call, stage.now)

    // Only while seen and counting.
    Timer {
        objectName: "stageClock"
        interval: 1000
        repeat: true
        triggeredOnStart: true
        running: stage.appActive && (stage.small || line.visible) && stage.inCall
                 && stage.call.connected_at > 0
        onTriggered: stage.now = Date.now()
    }

    /// Pages start under line, on whichever side their top is. Notch's strip: covered, theirs to
    /// keep clear of.
    readonly property real room: Math.round((line.height - line.topInset) * stage.lineShare)
    readonly property real covered: Math.round(line.topInset * stage.lineShare)
    onRoomChanged: stage.makeRoom()
    onTurnChanged: stage.makeRoom()
    onBelowChanged: stage.makeRoom()
    function makeRoom() {
        for (var i = 0; i < stage.below.length; i++) {
            var anchors = stage.below[i] ? stage.below[i].anchors : null
            if (anchors) {
                anchors.topMargin = stage.turn === 0 ? stage.room : 0
                anchors.rightMargin = stage.turn === 90 ? stage.room : 0
                anchors.bottomMargin = stage.turn === 180 ? stage.room : 0
                anchors.leftMargin = stage.turn === 270 ? stage.room : 0
            }
        }
    }

    // Engine given its profile only once media loads: a ring alone never starts Gecko.
    readonly property bool mediaWanted: stage.call !== null && stage.call.url.length > 0
    property bool engineReady: false
    onMediaWantedChanged: stage.readyEngine()
    Component.onCompleted: stage.readyEngine()
    function readyEngine() {
        if (stage.mediaWanted && !stage.engineReady) {
            core.prepare_web_engine()
            stage.engineReady = true
        }
    }

    // Own picture stays off small one: cut by its edge.
    readonly property bool tellSmall: stage.inCall && !stage.inPage
    onTellSmallChanged: stage.call.set_small(stage.tellSmall)

    Item {
        id: turned
        anchors.centerIn: parent
        width: stage.turn % 180 === 0 ? parent.width : parent.height
        height: stage.turn % 180 === 0 ? parent.height : parent.width
        rotation: stage.turn
        // Gone with turning page (Silica: 150 ms), back just after it.
        opacity: stage.turning ? 0 : 1
        enabled: !stage.turning
        Behavior on opacity { NumberAnimation { duration: Math.min(150, stage.lineTime) } }

        CallLine {
            id: line
            objectName: "callLineBar"
            width: parent.width
            y: stage.room + stage.covered - height
            visible: stage.lineShare > 0
            call: stage.call
            audio: stage.center !== null ? stage.center.audio : null
            over: !stage.inCall
            status: stage.status
            topInset: stage.turn === 0 ? Screen.topCutout.height : 0
            leftInset: stage.turn === 90 ? Screen.topCutout.height : 0
            rightInset: stage.turn === 270 ? Screen.topCutout.height : 0
            onClicked: stage.center.back()
        }

        // Unseen, not hidden, without pictures: hidden pauses engine.
        Item {
            id: frame
            objectName: "callPicture"

            property bool atRight: true
            property bool atBottom: false
            /// Clear of page's header; below, of message field.
            readonly property real topMost: Theme.itemSizeLarge + Theme.paddingMedium
                                            + (stage.turn === 0 ? Screen.topCutout.height : 0)
            readonly property real lowMost: Math.max(0, turned.height - height
                                                     - Theme.itemSizeLarge - Theme.paddingMedium)
            readonly property real side: Theme.paddingLarge

            width: Math.round(Math.min(stage.width, stage.height, Screen.width) * 0.3)
            height: Math.round(width * 4 / 3)
            opacity: stage.small && !turnedLate.running ? stage.pictureShare : 0
            enabled: frame.opacity > 0
            clip: true

            function settle() {
                frame.x = Qt.binding(function () {
                    return frame.atRight ? turned.width - frame.width - frame.side : frame.side
                })
                frame.y = Qt.binding(function () {
                    return frame.atBottom ? frame.lowMost : Math.min(frame.topMost, frame.lowMost)
                })
            }
            Component.onCompleted: frame.settle()

            /// Under a finger. Let go: to nearest corner.
            property bool held: false
            onHeldChanged: {
                if (!frame.held) {
                    frame.atRight = frame.x + frame.width / 2 > turned.width / 2
                    frame.atBottom = frame.y + frame.height / 2 > turned.height / 2
                    frame.settle()
                }
            }

            Behavior on x {
                enabled: stage.small && !frame.held
                NumberAnimation { duration: 200; easing.type: Easing.InOutQuad }
            }
            Behavior on y {
                enabled: stage.small && !frame.held
                NumberAnimation { duration: 200; easing.type: Easing.InOutQuad }
            }

            Rectangle {
                anchors.fill: parent
                z: -2
                color: "black"
            }

            // Kept whole and drawn smaller: resized, page shows a wrong frame first.
            Item {
                id: media
                objectName: "callMedia"
                // Last child each time it comes back from call page.
                z: -1
                parent: stage.inPage ? stage.page.mediaSlot : frame
                width: Screen.width
                height: Screen.height
                transformOrigin: Item.TopLeft
                scale: stage.inPage ? 1 : frame.width / width
                y: stage.inPage ? 0 : (frame.height - height * scale) / 2

                Loader {
                    id: view
                    objectName: "callViewLoader"
                    anchors.fill: parent
                    opacity: stage.video ? 1 : 0
                    active: stage.mediaWanted && stage.engineReady
                    source: Qt.resolvedUrl("CallView.qml")
                    onLoaded: {
                        // Before `url`: page loads only once call sound has output.
                        view.item.allowed = Qt.binding(function () {
                            return stage.center.audio === null || stage.center.audio.ready
                        })
                        view.item.holding = Qt.binding(function () {
                            return stage.center.busy || stage.call.closing === true
                        })
                        // What WebView.qml would bind `active` to.
                        view.item.shown = Qt.binding(function () {
                            return stage.appActive
                                    && (!stage.inPage
                                        || stage.page.status !== PageStatus.Activating)
                        })
                        // Engine draws by it, whatever item around it is turned.
                        view.item.orientation = Qt.binding(function () {
                            return stage.pictureTurn === 90 ? Qt.LandscapeOrientation
                                 : stage.pictureTurn === 180 ? Qt.InvertedPortraitOrientation
                                 : stage.pictureTurn === 270 ? Qt.InvertedLandscapeOrientation
                                                             : Qt.PortraitOrientation
                        })
                        view.item.url = Qt.binding(function () {
                            return stage.call ? stage.call.url : ""
                        })
                    }
                }
            }

            BusyIndicator {
                objectName: "pictureSpinner"
                anchors.centerIn: parent
                size: BusyIndicatorSize.Medium
                running: stage.small && (stage.call.remote_video ? !stage.call.remote_painted
                                                                 : !stage.call.local_painted)
            }

            Rectangle {
                anchors.bottom: parent.bottom
                width: parent.width
                height: time.height + Theme.paddingLarge
                gradient: Gradient {
                    GradientStop { position: 0.0; color: "transparent" }
                    GradientStop { position: 1.0; color: Theme.rgba("black", 0.7) }
                }
            }

            SignalBars {
                objectName: "pictureBars"
                anchors {
                    left: parent.left
                    leftMargin: Theme.paddingSmall
                    bottom: time.top
                }
                visible: stage.small && stage.call.weak
                weak: true
                color: Theme.lightPrimaryColor
            }

            Label {
                id: time
                objectName: "pictureTime"
                anchors {
                    left: parent.left
                    leftMargin: Theme.paddingSmall
                    right: parent.right
                    rightMargin: Theme.paddingSmall
                    bottom: parent.bottom
                    bottomMargin: Theme.paddingSmall / 2
                }
                horizontalAlignment: implicitWidth > width ? Text.AlignLeft : Text.AlignHCenter
                truncationMode: TruncationMode.Fade
                font.pixelSize: Theme.fontSizeExtraSmall
                color: Theme.lightPrimaryColor
                textFormat: Text.PlainText
                text: stage.status
            }

            // Edge: dark picture over dark page.
            Rectangle {
                anchors.fill: parent
                color: "transparent"
                border.width: Math.max(1, Theme.paddingSmall / 4)
                border.color: Theme.rgba(Theme.lightPrimaryColor, Theme.opacityLow)
            }

            // Over web page: a tap there takes keyboard from message field.
            MouseArea {
                id: grip
                objectName: "pictureTap"
                anchors.fill: parent
                preventStealing: true
                drag {
                    target: frame
                    minimumX: 0
                    maximumX: turned.width - frame.width
                    minimumY: 0
                    maximumY: turned.height - frame.height
                    onActiveChanged: frame.held = grip.drag.active
                }
                onClicked: stage.center.show()
            }
        }
    }

    // Held to ear: cheek mustn't touch. App can't blank display: black shield eats touch. Not
    // while ringing or video (held in front), nor in other pages with loudspeaker on. Over: till
    // phone has left ear.
    ProximitySensor {
        id: proximity
        objectName: "proximity"
        readonly property bool near: proximity.active && proximity.reading !== null
                                     && proximity.reading.near === true
        active: stage.appActive && stage.call !== null
                && (stage.call.state === "ended"
                    ? stage.center.atEar
                    : stage.inCall && !stage.video && !stage.call.camera
                      && (stage.center.pageUp || stage.center.audio === null
                          || !stage.center.audio.speaker))
        onNearChanged: stage.center.atEar = proximity.near
    }

    Rectangle {
        id: earShield
        objectName: "earShield"
        // Keyboard is not under it.
        onVisibleChanged: if (earShield.visible) Qt.inputMethod.hide()
        anchors.fill: parent
        color: "black"
        visible: proximity.near

        MouseArea {
            anchors.fill: parent
        }
    }
}
