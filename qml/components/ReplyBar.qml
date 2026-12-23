import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Emoji.js" as Emoji

/*
 * Reply/edit bar above field, drawn as bubble's quote (MessageDelegate): not taken for a file
 * going along. Own file so testable (ConversationPage won't load headless).
 */
Item {
    id: root

    property string author
    property string body
    /// Editing sent message: bar says so; cancel restores field.
    property bool editing: false
    signal cancelled()

    // Own flag: `visible` goes false under another page (MessageDelegate).
    readonly property bool shown: root.body.length > 0 || root.author.length > 0
    readonly property string heading: root.editing
                                      //: Above the message field while a sent message's text is
                                      //: being changed; the message's text is under it.
                                      ? qsTr("Editing message")
                                      //: Above the message field while answering a message; its
                                      //: text is under it. %1 is who wrote it.
                                      : qsTr("Replying to %1").arg(root.author)
    /// One line: message's own line breaks as spaces. Start only: all of a long one would be laid
    /// out.
    readonly property string quotedText: root.body.substring(0, 300).replace(/\s+/g, " ").trim()
    visible: root.shown
    // Measure cancel too: its icon is taller than a small quote.
    height: root.shown ? Math.max(quote.height, cancel.height) + 2 * Theme.paddingSmall : 0

    Item {
        id: quote
        x: Theme.horizontalPageMargin
        anchors.verticalCenter: parent.verticalCenter
        width: cancel.x - x
        height: heading.height + (quoted.visible ? quoted.height : 0)

        Rectangle {
            objectName: "replyLine"
            width: 2
            height: parent.height
            color: Theme.highlightColor
        }

        Label {
            id: heading
            objectName: "replyLabel"
            x: 2 + Theme.paddingSmall
            width: parent.width - x
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeExtraSmall
            color: Theme.highlightColor
            readonly property string pictured: Emoji.inText(root.heading, false, font.pixelSize,
                                                            "", Emoji.nameSaturation)
            textFormat: heading.pictured.length > 0 ? Text.StyledText : Text.PlainText
            text: heading.pictured.length > 0 ? heading.pictured : root.heading
        }

        Label {
            id: quoted
            objectName: "replyQuote"
            // Photo without a caption: no words.
            visible: root.quotedText.length > 0
            x: heading.x
            y: heading.height
            width: heading.width
            maximumLineCount: 1
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeExtraSmall
            color: Theme.secondaryColor
            // Emoji muted as chat list's.
            readonly property string pictured: Emoji.inText(root.quotedText, false,
                                                            font.pixelSize, Theme.secondaryColor)
            textFormat: quoted.pictured.length > 0 ? Text.StyledText : Text.PlainText
            text: quoted.pictured.length > 0 ? quoted.pictured : root.quotedText
        }
    }

    IconButton {
        id: cancel
        objectName: "cancelReplyButton"
        anchors {
            verticalCenter: parent.verticalCenter
            right: parent.right
            rightMargin: Theme.horizontalPageMargin
        }
        icon.source: "image://theme/icon-m-input-remove"
        icon.color: Theme.secondaryColor
        onClicked: root.cancelled()
    }
}
