import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Sound's loudness as bars, played ones lit. Tap jumps. Drag moves playback, only while
 * `draggable`: elsewhere a sideways move is the page's (back, details).
 */
Item {
    id: root

    /// `SoundFacts.known`'s bars; empty draws a flat line.
    property string bars: ""
    /// Played part, 0..1.
    property real played: 0
    /// Sound playing or paused.
    property bool draggable: false

    /// Finger moves playback; `at` is where to, 0..1.
    property bool dragging: false
    property real at: 0

    /// Reader wants to hear from here, 0..1.
    signal jumped(real share)
    /// Playback dragged there, 0..1.
    signal moved(real share)
    /// Long press: row menu.
    signal menuRequested()

    readonly property int barWidth: 2 * Math.max(1, Math.round(Theme.paddingSmall * 0.4))
    readonly property int step: root.barWidth + Math.max(1, Math.round(Theme.paddingSmall * 0.6))
    readonly property int count: Math.max(0, Math.floor((root.width + root.step - root.barWidth)
                                                        / root.step))
    /// Loudest bar. Even, as bar's width: sharp ends.
    readonly property int tall: 2 * Math.round(Theme.paddingLarge)
    /// Bars lit. Whole bars: repaints a few times a second, not each tick.
    readonly property int lit: Math.round((root.dragging ? root.at : root.played) * root.count)

    /// All bars in one colour (src/sounds/drawing.rs).
    function picture(colour) {
        return root.count === 0 ? ""
               : "image://piirit/wave?bars=" + encodeURIComponent(root.bars)
                 + "&colour=" + encodeURIComponent("" + colour)
                 + "&bar=" + root.barWidth + "&step=" + root.step
    }

    function shareOf(x) {
        return root.width > 0 ? Math.max(0, Math.min(1, x / root.width)) : 0
    }

    // Drag is relative: finger needn't hit the thin edge of the played part, nor hide it.
    property real grabbedX: 0
    property real grabbedAt: 0
    /// This press was a drag, so no tap.
    property bool wasDrag: false

    function grab(x) {
        root.grabbedX = x
        root.grabbedAt = root.played
        root.at = root.played
        root.wasDrag = true
        root.dragging = true
    }
    function follow(x) {
        if (root.dragging) {
            root.at = root.shareOf(root.grabbedAt * root.width + x - root.grabbedX)
        }
    }
    function letGo() {
        if (root.dragging) {
            root.moved(root.at)
            root.dragging = false
        }
    }
    function tap(x) {
        if (!root.wasDrag) {
            root.jumped(root.shareOf(x))
        }
    }

    // Message ended under the finger.
    onDraggableChanged: if (!root.draggable) root.dragging = false

    // Not `asynchronous`: blank for a frame between flat line and bars.
    Image {
        objectName: "waveRest"
        y: Math.round((root.height - root.tall) / 2)
        sourceSize.width: Math.floor(root.width)
        sourceSize.height: root.tall
        source: root.picture(Theme.rgba(Theme.primaryColor, Theme.opacityLow))
    }

    MouseArea {
        anchors.fill: parent
        enabled: !root.draggable
        onPressed: root.wasDrag = false
        onClicked: root.tap(mouse.x)
        onPressAndHold: root.menuRequested()
    }

    // Over the others.
    Loader {
        active: root.draggable
        sourceComponent: Item {
            objectName: "waveLit"
            y: Math.round((root.height - root.tall) / 2)
            width: root.lit * root.step
            height: root.tall
            clip: true

            Image {
                sourceSize.width: Math.floor(root.width)
                sourceSize.height: root.tall
                source: root.picture(Theme.highlightColor)
            }
        }
    }

    // Stock slider, unseen: tells a sideways drag from a scroll before page or list takes the
    // finger.
    Loader {
        anchors.fill: parent
        active: root.draggable
        sourceComponent: Slider {
            id: grip
            objectName: "waveGrip"
            opacity: 0
            leftMargin: 0
            rightMargin: 0
            // Relative drag may start at either end and go on outwards.
            drag.minimumX: -root.width
            drag.maximumX: 2 * root.width
            readonly property bool dragged: grip.drag.active
            onDraggedChanged: if (grip.dragged) root.grab(grip.mouseX)
            onPressed: root.wasDrag = false
            onPositionChanged: root.follow(mouse.x)
            onReleased: root.letGo()
            onCanceled: root.dragging = false
            onClicked: root.tap(mouse.x)
            onPressAndHold: root.menuRequested()
        }
    }
}
