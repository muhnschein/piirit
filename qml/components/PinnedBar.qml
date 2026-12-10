import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Emoji.js" as Emoji

/*
 * Pinned message over chat, one at a time, as reference clients: tap goes to it (page's job),
 * then bar shows next older. Own file so it loads and tests alone (see SharingBar).
 */
BackgroundItem {
    id: root

    /// Pinned messages in chat; 0 hides bar.
    property int count: 0
    /// Shown one's place, 1 oldest.
    property int position: 0
    /// Shown message, core's one-line summary.
    property string text: ""

    // Own flag: `visible` goes false under another page (MessageDelegate).
    readonly property bool shown: root.count > 0
    /// Text colour; pin and summary's emoji grey toward it, as chat list previews.
    readonly property color ink: root.highlighted ? Theme.highlightColor : Theme.primaryColor
    /// Summary with emoji pictures; "" for as written.
    readonly property string emojiText: Emoji.inText(root.text, false, Theme.fontSizeSmall, root.ink)

    visible: root.shown
    height: root.shown ? Theme.itemSizeExtraSmall : 0

    Label {
        id: pin
        objectName: "pinnedMark"
        x: Theme.horizontalPageMargin
        anchors.verticalCenter: parent.verticalCenter
        font.pixelSize: Theme.fontSizeSmall
        textFormat: Text.StyledText
        text: Emoji.inText("📌", false, Theme.fontSizeSmall, root.ink)
    }

    Label {
        id: summary
        objectName: "pinnedLabel"
        x: pin.x + pin.width + Theme.paddingMedium
        anchors.verticalCenter: parent.verticalCenter
        width: (place.visible ? place.x - Theme.paddingMedium
                              : root.width - Theme.horizontalPageMargin) - x
        maximumLineCount: 1
        truncationMode: TruncationMode.Fade
        font.pixelSize: Theme.fontSizeSmall
        color: root.ink
        // Sender's words: plain unless pictures need markup (Emoji.inText escapes rest).
        textFormat: root.emojiText.length > 0 ? Text.StyledText : Text.PlainText
        text: root.emojiText.length > 0 ? root.emojiText : root.text
    }

    // Which of several, as reference clients' dots.
    Label {
        id: place
        objectName: "pinnedPlace"
        visible: root.count > 1
        x: root.width - Theme.horizontalPageMargin - width
        anchors.verticalCenter: parent.verticalCenter
        font.pixelSize: Theme.fontSizeExtraSmall
        color: root.highlighted ? Theme.secondaryHighlightColor : Theme.secondaryColor
        textFormat: Text.PlainText
        text: root.position + "/" + root.count
    }
}
