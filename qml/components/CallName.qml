import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Emoji.js" as Emoji

/* Someone's own name for themselves, one line; emoji as Twemoji (Emoji.js). */
Label {
    id: root

    property string plain: ""
    readonly property string pictured: Emoji.inText(root.plain, false, font.pixelSize, "",
                                                    Emoji.nameSaturation)

    truncationMode: TruncationMode.Fade
    textFormat: root.pictured.length > 0 ? Text.StyledText : Text.PlainText
    text: root.pictured.length > 0 ? root.pictured : root.plain
}
