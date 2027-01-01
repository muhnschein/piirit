import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Emoji.js" as Emoji
import "."

/*
 * Call under way, call page not up: line over every page. Tap: back to call. Mic and speaker
 * here; no hang-up (too near). Over: says so, tap takes it away.
 */
Rectangle {
    id: root

    /// Window's call and its sound (CallCenter.qml).
    property QtObject call: null
    property QtObject audio: null
    /// Time or state.
    property string status: ""
    /// Call over: words only.
    property bool over: false
    /// Notch, whichever side it is on.
    property real topInset: 0
    property real leftInset: 0
    property real rightInset: 0

    signal clicked()

    readonly property color ink: Theme.overlayBackgroundColor

    height: root.topInset + Theme.itemSizeExtraSmall
    color: Theme.highlightColor

    MouseArea {
        id: tap
        objectName: "callLineTap"
        anchors.fill: parent
        onClicked: root.clicked()
    }

    Rectangle {
        anchors.fill: parent
        visible: tap.pressed
        color: Theme.rgba(root.ink, 0.2)
    }

    Item {
        anchors {
            fill: parent
            topMargin: root.topInset
            leftMargin: root.leftInset + Theme.horizontalPageMargin
            rightMargin: root.rightInset + Theme.paddingMedium
        }

        HighlightImage {
            id: mark
            anchors.verticalCenter: parent.verticalCenter
            width: Theme.iconSizeSmall
            height: Theme.iconSizeSmall
            source: "image://theme/icon-m-call"
            color: root.ink
        }

        Label {
            id: words
            objectName: "callLineStatus"
            anchors {
                left: mark.right
                leftMargin: Theme.paddingMedium
                verticalCenter: parent.verticalCenter
            }
            // "Reconnecting…" is long in some languages.
            width: Math.min(implicitWidth, (bars.x - x) * 0.7)
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeSmall
            color: root.ink
            textFormat: Text.PlainText
            text: root.status.length > 0 ? root.status + " · " : ""
        }

        // Own label: time never fades away.
        Label {
            objectName: "callLineName"
            anchors {
                left: words.right
                right: bars.left
                rightMargin: Theme.paddingMedium
                verticalCenter: parent.verticalCenter
            }
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeSmall
            color: root.ink
            readonly property string plain: root.call ? root.call.peer_name : ""
            readonly property string pictured: Emoji.inText(plain, false, font.pixelSize, "",
                                                            Emoji.nameSaturation)
            textFormat: pictured.length > 0 ? Text.StyledText : Text.PlainText
            text: pictured.length > 0 ? pictured : plain
        }

        SignalBars {
            id: bars
            objectName: "callLineBars"
            anchors {
                right: buttons.left
                rightMargin: Theme.paddingSmall
                verticalCenter: parent.verticalCenter
            }
            visible: !root.over && root.call !== null && root.call.weak
            width: visible ? implicitWidth : 0
            weak: true
            color: root.ink
        }

        Row {
            id: buttons
            anchors {
                right: parent.right
                verticalCenter: parent.verticalCenter
            }
            visible: !root.over
            width: visible ? implicitWidth : 0

            LineButton {
                objectName: "callLineMute"
                ink: root.ink
                iconName: "icon-m-mic-mute"
                on: root.call !== null && root.call.muted
                enabled: root.call !== null && !root.call.microphone_unavailable
                onClicked: root.call.mute(!root.call.muted)
            }

            LineButton {
                objectName: "callLineSpeaker"
                visible: root.audio !== null
                ink: root.ink
                iconName: "icon-m-speaker"
                on: root.audio !== null && root.audio.speaker
                enabled: root.audio !== null && root.audio.switchable && !root.audio.switching
                onClicked: root.audio.choose(!root.audio.speaker)
            }
        }
    }
}
