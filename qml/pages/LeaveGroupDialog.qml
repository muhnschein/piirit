import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Leave confirm, group or followed channel. Own page: way back needs a member or
 * the invite, countdown easy to miss. Group page handles `accepted`.
 */
Dialog {
    id: dialog

    /// Group to leave.
    property string groupName
    /// Followed channel: its invite lets reader back in, no member needed.
    property bool channel: false

    Column {
        width: parent.width
        spacing: Theme.paddingLarge

        DialogHeader {
            title: dialog.channel ? qsTr("Leave channel") : qsTr("Leave group")
            acceptText: qsTr("Leave")
            cancelText: qsTr("Cancel")
        }

        Label {
            objectName: "leaveText"
            x: Theme.horizontalPageMargin
            width: parent.width - 2 * Theme.horizontalPageMargin
            wrapMode: Text.Wrap
            color: Theme.highlightColor
            // Name: whatever members chose.
            textFormat: Text.PlainText
            text: (dialog.channel
                   //: %1 is the channel's name.
                   ? qsTr("Leave %1? You need its invite to join again.")
                   //: %1 is the group's name.
                   : qsTr("Leave %1? Only a member can add you back.")).arg(dialog.groupName)
        }
    }
}
