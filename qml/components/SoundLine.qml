import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Small print of a `SoundAttachment`: not-heard mark, length, then Transcribe (voice) or file
 * name (sound file).
 */
Item {
    id: root

    /// The `SoundAttachment`.
    property Item sound: null

    readonly property bool unheard: root.sound !== null && root.sound.unheard
    readonly property string actionText: root.sound !== null ? root.sound.actionText : ""

    height: lengthLabel.implicitHeight

    Rectangle {
        id: dot
        objectName: "unheardDot"
        anchors.verticalCenter: lengthLabel.verticalCenter
        visible: root.unheard
        width: root.unheard ? Theme.paddingSmall * 1.5 : 0
        height: width
        radius: width / 2
        color: Theme.highlightColor
    }

    Label {
        id: lengthLabel
        objectName: "audioTime"
        x: root.unheard ? dot.width + Theme.paddingSmall : 0
        font.pixelSize: Theme.fontSizeExtraSmall
        color: root.unheard ? Theme.highlightColor : Theme.secondaryColor
        textFormat: Text.PlainText
        text: root.sound !== null ? root.sound.lengthText : ""
    }

    Label {
        id: aside
        objectName: "soundAside"
        x: lengthLabel.text.length > 0 ? lengthLabel.x + lengthLabel.width + Theme.paddingMedium
                                       : lengthLabel.x
        width: Math.max(0, Math.min(aside.implicitWidth, root.width - aside.x))
        // At no width Label neither fades nor clips.
        visible: aside.width > 0
        truncationMode: TruncationMode.Fade
        font.pixelSize: Theme.fontSizeExtraSmall
        color: root.actionText.length === 0 ? Theme.secondaryColor
               : actionArea.pressed ? Theme.secondaryHighlightColor : Theme.highlightColor
        // File's name is the sender's.
        textFormat: Text.PlainText
        text: root.actionText.length > 0 ? root.actionText
              : root.sound !== null ? root.sound.title : ""

        MouseArea {
            id: actionArea
            objectName: "soundAction"
            // Small word, finger-sized target; above it another word may stand.
            anchors.fill: parent
            anchors.margins: -Theme.paddingMedium
            anchors.topMargin: -Theme.paddingSmall
            enabled: root.actionText.length > 0
            onClicked: root.sound.act()
            onPressAndHold: root.sound.menuRequested()
        }
    }
}
