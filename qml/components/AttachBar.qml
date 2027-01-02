import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Icons.js" as Icons

/*
 * "+" menu: one row of icons unfolds over message row, as message menu (MessageBar.qml).
 * Tap on "+" leaves it open for a tap. Slide: grown, name above icons, room for finger below;
 * let go picks. Fills page, drawn under message row; page makes room (`push`), lays a finger
 * area over `block`, does what was picked.
 */
Item {
    id: bar

    /// Top of message row, its draft folded to a line.
    property real base
    /// Same, as draft folds: icons ride on it.
    property real rowTop
    /// Height free over it: chat's.
    property real space
    property bool stickersAvailable: false
    property bool appsAvailable: false
    property bool locationAvailable: false
    property bool voiceAvailable: false

    /// sticker, app, contact, location, camera, library, voice.
    signal picked(string name)

    property bool open: false
    /// Name and room for finger shown, while finger is on it.
    property bool grown: false
    /// Animated, 0 to 1.
    property real shown: bar.open ? 1 : 0
    Behavior on shown { NumberAnimation { duration: 150; easing.type: Easing.OutQuad } }
    property real rise: bar.grown ? 1 : 0
    Behavior on rise { NumberAnimation { duration: 200; easing.type: Easing.OutQuad } }

    /// Room for finger under icons: dropped where no short message would stay in view.
    readonly property bool roomy:
        bar.space - 3 * Theme.itemSizeSmall >= Theme.itemSizeExtraSmall
    /// Lower where not even two fit; then over what is above chat's foot.
    readonly property real line: bar.roomy ? Theme.itemSizeSmall
        : Math.min(Theme.itemSizeSmall, Math.max(Theme.iconSizeMedium, bar.space / 2))
    /// Rows added when grown.
    readonly property int more: bar.roomy ? 2 : 1
    readonly property real size: bar.line * (bar.shown + bar.more * bar.rise)
    /// How far chat moves up.
    readonly property real push: Math.max(0, Math.min(bar.size, bar.space))
    /// Top of coloured block, message row included, once unfolded.
    readonly property real block: bar.base - bar.line * (bar.grown ? 1 + bar.more : 1)

    readonly property var offered: ({
        sticker: bar.stickersAvailable, app: bar.appsAvailable,
        location: bar.locationAvailable, voice: bar.voiceAvailable
    })
    /// As bar opened: a send that ends meanwhile would move icons under finger.
    property var kept: ({})
    // Before a press: new cells mean new items, too slow under a finger.
    onOfferedChanged: if (!bar.open) bar.kept = bar.offered

    /// `{ name, icon, label }`, most used nearest thumb.
    readonly property var cells: {
        var offered = bar.kept
        return [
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
    }
    readonly property real cell: bar.width / bar.cells.length

    /// Finger on "+" or block since press; its place, and where it was pressed.
    property bool held: false
    property point finger
    property point pressedAt
    /// At press: bar already open; finger on an icon.
    property bool wasOpen: false
    property bool onIcons: false
    /// Cell under finger counts: on icons, or slid. Else a tap.
    property bool counts: false

    /// Cell under finger, "" none: off block, or a tap.
    readonly property string lit: bar.held && bar.open && bar.counts ? bar.cellAt(bar.finger) : ""

    /// Anywhere on block, message row too: only sideways matters.
    function cellAt(at) {
        if (at.y < bar.block || at.y >= bar.height + bar.line / 2) {
            return ""
        }
        var n = Math.floor(at.x / bar.cell)
        return bar.cells[Math.max(0, Math.min(n, bar.cells.length - 1))].name
    }

    function lift() {
        tap.stop()
        off.stop()
        bar.held = false
    }

    function close() {
        bar.lift()
        bar.open = false
        bar.grown = false
    }

    function press(at) {
        bar.lift()
        bar.finger = bar.pressedAt = at
        bar.wasOpen = bar.open
        if (!bar.open && bar.kept !== bar.offered) {
            bar.kept = bar.offered
        }
        bar.onIcons = at.y < bar.base
        bar.counts = bar.onIcons
        bar.held = true
        tap.start()
    }

    function move(at) {
        bar.finger = at
        if (!bar.held) {
            return
        }
        var way = Math.abs(at.x - bar.pressedAt.x) + Math.abs(at.y - bar.pressedAt.y)
        // Half of "+": a thumb rolls that far in a tap, and icons' edges lie over it.
        if (!bar.counts && way > Theme.itemSizeSmall / 2) {
            bar.counts = true
            bar.open = true
            bar.grown = true
        }
        if (bar.lit !== "") {
            off.stop()
            // Taps on icons don't grow it.
            bar.grown = bar.grown || way > Theme.paddingMedium
        } else if (bar.grown) {
            off.start()
        }
    }

    function release() {
        // Closed under finger.
        if (!bar.held) {
            return
        }
        var name = bar.lit
        var tapped = !bar.counts
        bar.lift()
        if (tapped && bar.wasOpen || name !== "") {
            bar.close()
        } else {
            bar.open = true
            bar.grown = false
        }
        if (name !== "") {
            bar.picked(name)
        }
    }

    // Longer than a tap: unfolds under finger on "+", grows under one on an icon.
    Timer {
        id: tap
        objectName: "tapTimer"
        interval: 150
        onTriggered: {
            bar.open = true
            if (bar.onIcons) {
                bar.grown = true
            }
        }
    }
    // Finger off block: back to one row, not at once, as edge moves with it.
    Timer {
        id: off
        objectName: "offTimer"
        interval: 150
        onTriggered: bar.grown = false
    }

    // Tap on chat closes, as Silica menus.
    MouseArea {
        objectName: "attachDismiss"
        anchors.fill: parent
        enabled: bar.open
        onClicked: bar.close()
    }

    Rectangle {
        objectName: "attachGround"
        y: bar.rowTop - bar.size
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
        objectName: "attachRows"
        y: bar.rowTop - bar.size
        width: bar.width
        height: bar.size
        visible: bar.shown > 0
        opacity: bar.shown
        // Unfolds, folds.
        clip: true

        Label {
            objectName: "attachName"
            x: Theme.horizontalPageMargin
            y: bar.line * (bar.rise - 1)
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
                x: index * bar.cell
                y: bar.line * bar.rise
                width: bar.cell
                height: bar.line

                Rectangle {
                    objectName: "cellMark"
                    width: place.width
                    height: bar.size - place.y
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
}
