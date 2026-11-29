import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Pin or unpin confirm, one dialog both ways: it changes every member's chat. Words from
 * deltachat-android (`pin_for_everyone`, `pin_for_everyone_ask`, `unpin_for_everyone`,
 * `unpin_for_everyone_ask`). Pusher handles `accepted`.
 */
Dialog {
    id: dialog

    /// Direction: pin or unpin.
    property bool pinning: true

    Column {
        width: parent.width
        spacing: Theme.paddingLarge

        // No title: question says it (DeleteMessageDialog).
        DialogHeader {
            objectName: "pinHeader"
            acceptText: dialog.pinning ? qsTr("Pin for everyone") : qsTr("Unpin for everyone")
            cancelText: qsTr("Cancel")
        }

        Label {
            objectName: "pinQuestion"
            x: Theme.horizontalPageMargin
            width: parent.width - 2 * Theme.horizontalPageMargin
            wrapMode: Text.Wrap
            color: Theme.highlightColor
            text: dialog.pinning ? qsTr("Pin message for everyone in the chat?")
                                 : qsTr("Unpin message for everyone in the chat?")
        }
    }
}
