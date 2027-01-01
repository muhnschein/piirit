import QtQuick 2.0
import Sailfish.Silica 1.0
import "../components"

/*
 * Invite or contact card from a message: who or what it leads to, followed on accept
 * (InviteFollower). Words as Delta Chat asks.
 */
Dialog {
    id: dialog

    /// ContactList that follows it.
    property var contacts
    property string link
    /// Contact card's path, in place of `link`.
    property string card
    /// `invite_checked`'s.
    property string kind
    property string name

    onAccepted: dialog.card.length > 0 ? dialog.contacts.open_card(dialog.card)
                                       : dialog.contacts.join_by_invite(dialog.link)

    Column {
        width: parent.width
        spacing: Theme.paddingLarge

        // No title: question says it. Silica's own words for buttons.
        DialogHeader {}

        NameLabel {
            objectName: "inviteQuestion"
            x: Theme.horizontalPageMargin
            width: parent.width - 2 * Theme.horizontalPageMargin
            wrapMode: Text.Wrap
            color: Theme.highlightColor
            name: (dialog.kind === "group"
                   //: %1 is the group's name.
                   ? qsTr("Do you want to join the group \"%1\"?")
                   : dialog.kind === "channel"
                   //: %1 is the channel's name.
                   ? qsTr("Do you want to join the channel \"%1\"?")
                   //: %1 is a contact's name.
                   : qsTr("Chat with %1?")).arg(dialog.name)
        }
    }
}
