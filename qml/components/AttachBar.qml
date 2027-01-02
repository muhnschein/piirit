import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Icons.js" as Icons

/*
 * "+" menu: one row of icons in message field's place, as message menu (MessageBar.qml).
 * Tap on "+" leaves it open for a tap. Hold: grown, name above icons, room for finger below;
 * slide, let go. Fills page; opens nothing itself: page does what was picked.
 */
Item {
    id: bar

    /// Field's row, same parent as bar, and "+" in it.
    property Item row
    property Item plus
    property bool stickersAvailable: false
    property bool appsAvailable: false
    property bool locationAvailable: false
    property bool voiceAvailable: false

    /// sticker, app, contact, location, camera, library, voice.
    signal picked(string name)

    property bool open: false
    /// Three lines high, while finger is on it.
    property bool grown: false
    /// Animated, 0 to 1.
    property real shown: bar.open ? 1 : 0
    Behavior on shown { NumberAnimation { duration: 120 } }
    property real rise: bar.grown ? 1 : 0
    // Closed: folds at once, or next tap's icons come down from above.
    Behavior on rise { enabled: bar.open; NumberAnimation { duration: 150 } }

    readonly property real line: Theme.itemSizeSmall
    /// "+"'s top: icons' too, until grown.
    readonly property real foot: bar.row.y + bar.plus.y
    /// Name's top, once grown.
    readonly property real crest: bar.foot - 2 * bar.line

    readonly property var offered: ({
        sticker: bar.stickersAvailable, app: bar.appsAvailable,
        location: bar.locationAvailable, voice: bar.voiceAvailable
    })
    /// As bar opened: a send that ends meanwhile would move icons under finger.
    property var kept: null

    /// `{ name, icon, label, x, width }`, most used nearest thumb. `library` lies over "+": holding
    /// without sliding picks it. Those after it share what is right of "+".
    readonly property var cells: {
        var offered = bar.kept || bar.offered
        var all = [
            //: Attach menu, name of one button: sends one of reader's stickers.
            { name: "sticker", label: qsTr("Sticker"), shown: offered.sticker,
              icon: Qt.resolvedUrl("../art/menu/sticker.svg") },
            //: Attach menu, name of one button: sends a mini app (webxdc).
            { name: "app", label: qsTr("App"), shown: offered.app, icon: "" },
            //: Attach menu, name of one button: sends a person's contact card.
            { name: "contact", label: qsTr("Contact"), shown: true, icon: "icon-m-contact" },
            //: Attach menu, name of one button: sends reader's place, once or live.
            { name: "location", label: qsTr("Location"), shown: offered.location,
              icon: "icon-m-location" },
            //: Attach menu, name of one button: takes a photo or video.
            { name: "camera", label: qsTr("Camera"), shown: true, icon: "icon-m-camera" },
            //: Attach menu, name of one button: sends a photo or any other file from the phone.
            { name: "library", label: qsTr("Photo or file"), shown: true, icon: "icon-m-attach" },
            //: Attach menu, name of one button: records a voice message.
            { name: "voice", label: qsTr("Voice message"), shown: offered.voice,
              icon: "icon-m-mic" }
        ].filter(function(cell) { return cell.shown })
        var last = all.length - 1
        while (all[last].name !== "library") { last-- }
        var start = bar.row.x + bar.plus.x
        var end = last < all.length - 1 ? start + bar.plus.width : bar.width
        var over = Math.max(end - start, end / (last + 1))
        var x = 0
        all.forEach(function(cell, at) {
            cell.x = x
            cell.width = at < last ? (end - over) / last
                         : at === last ? over : (bar.width - end) / (all.length - 1 - last)
            x += cell.width
        })
        return all
    }

    /// Finger on "+" or bar since press; its place, and where it was pressed.
    property bool held: false
    property point finger
    property point pressedAt
    /// This press opened bar.
    property bool opening: false
    /// Cell under finger counts: moved, or longer than a tap.
    property bool counts: false

    /// Cell under finger, "" none: off bar, or a press still taken for a tap.
    readonly property string lit: bar.held && bar.open && bar.counts ? bar.cellAt(bar.finger) : ""

    function cellAt(at) {
        if (at.y < (bar.grown ? bar.crest : bar.foot) || at.y >= bar.height + bar.line / 2) {
            return ""
        }
        for (var i = 0; i < bar.cells.length - 1; i++) {
            if (at.x < bar.cells[i].x + bar.cells[i].width) {
                return bar.cells[i].name
            }
        }
        return bar.cells[i].name
    }

    function close() {
        tap.stop()
        hold.stop()
        bar.held = false
        bar.open = false
    }

    function grow() {
        bar.open = true
        bar.grown = true
    }

    function press(at) {
        // Blank of a tall row, over icons: as beside bar.
        if (bar.open && bar.cellAt(at) === "") {
            bar.close()
            return
        }
        bar.finger = bar.pressedAt = at
        bar.opening = !bar.open
        if (bar.opening) {
            bar.kept = bar.offered
            bar.grown = false
        }
        bar.counts = !bar.opening
        bar.held = true
        tap.restart()
        hold.restart()
    }

    function move(at) {
        bar.finger = at
        if (bar.held && Math.abs(at.x - bar.pressedAt.x) + Math.abs(at.y - bar.pressedAt.y)
                > Theme.paddingMedium) {
            bar.counts = true
            bar.grow()
        }
    }

    function release() {
        // Quick, and hardly moved or still on what it pressed: tap.
        if (bar.opening && hold.running
                && (!bar.counts || bar.lit === bar.cellAt(bar.pressedAt))) {
            tap.stop()
            hold.stop()
            bar.held = false
            bar.open = true
            bar.grown = false
            return
        }
        var name = bar.lit
        bar.close()
        if (name.length > 0) {
            bar.picked(name)
        }
    }

    // Longer than a tap: grows.
    Timer {
        id: tap
        objectName: "tapTimer"
        interval: 150
        onTriggered: bar.grow()
    }
    // Grown by then, name readable: letting go picks.
    Timer {
        id: hold
        objectName: "holdTimer"
        interval: 300
        onTriggered: bar.counts = true
    }

    // Page dimmed, tap on it closes, as Silica menus.
    Rectangle {
        anchors.fill: parent
        visible: bar.shown > 0
        opacity: bar.shown * Theme.opacityHigh
        color: Theme.highlightDimmerColor
    }
    MouseArea {
        objectName: "attachDismiss"
        anchors.fill: parent
        enabled: bar.open
        onClicked: bar.close()
    }

    Rectangle {
        objectName: "attachGround"
        // Tall row, of a long draft: covers it all.
        y: bar.row.y + (Math.min(bar.row.y, bar.crest) - bar.row.y) * bar.rise
        width: bar.width
        height: bar.height - y
        visible: bar.shown > 0
        opacity: bar.shown
        // Opaque: messages behind would show through the name. Light ambience: Silica's dimmer is
        // too near highlightColor to read name on.
        color: Theme.colorScheme === Theme.DarkOnLight ? Theme.overlayBackgroundColor
                                                       : Theme.highlightDimmerColor

        Rectangle {
            anchors.fill: parent
            color: Theme.rgba(Theme.highlightBackgroundColor, Theme.highlightBackgroundOpacity)
        }
    }

    Item {
        anchors.fill: parent
        visible: bar.shown > 0
        opacity: bar.shown

        Label {
            objectName: "attachName"
            x: Theme.horizontalPageMargin
            y: bar.foot - 2 * bar.line * bar.rise
            width: bar.width - 2 * x
            height: bar.line
            opacity: bar.rise
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            fontSizeMode: Text.HorizontalFit
            minimumPixelSize: Theme.fontSizeExtraSmall
            color: Theme.highlightColor
            text: {
                var lit = bar.cells.filter(function(cell) { return cell.name === bar.lit })
                return lit.length > 0 ? lit[0].label : ""
            }
        }

        Repeater {
            model: bar.cells

            Item {
                id: place
                objectName: "attach-" + modelData.name
                readonly property bool lit: bar.lit === modelData.name
                readonly property color ink: place.lit ? Theme.highlightColor : Theme.primaryColor
                x: modelData.x
                y: bar.foot - bar.line * bar.rise
                width: modelData.width
                height: bar.line

                Rectangle {
                    objectName: "cellMark"
                    width: place.width
                    height: bar.height - place.y
                    visible: place.lit
                    color: Theme.rgba(Theme.highlightBackgroundColor,
                                      Theme.highlightBackgroundOpacity)
                }
                Image {
                    objectName: "cellIcon"
                    anchors.centerIn: parent
                    width: Theme.iconSizeMedium
                    height: width
                    sourceSize.width: width
                    sourceSize.height: height
                    visible: modelData.name !== "app"
                    source: visible ? Icons.source(modelData.icon, place.ink) : ""
                }
                // Drawn, not named: see AppMark.
                AppMark {
                    objectName: "cellAppMark"
                    anchors.centerIn: parent
                    visible: modelData.name === "app"
                    size: Theme.iconSizeSmall
                    color: place.ink
                }
            }
        }
    }

    AttachFinger {
        objectName: "barFinger"
        y: bar.row.y
        width: bar.width
        height: bar.height - y
        enabled: bar.open
        bar: bar
    }
}
