import QtQuick 2.0
import Sailfish.Silica 1.0
import Piirit 1.0

/*
 * Invite link tapped in a message. Core reads it, reader is asked with its name, whatever the
 * link's label: joining tells inviter who reader is. Chat opens over owner: Back returns to
 * message.
 */
QtObject {
    id: root

    property int accountId
    /// Chat on owner, not opened again by its own invite; 0 none.
    property int chatId: 0
    /// Owner's stack, owner on screen: see PendingNavigation.
    property var stack: null
    property bool ready: true

    /// Core's message, or what link is instead.
    signal failed(string message)

    function ask(link) {
        // Second tap while core reads first.
        if (root._link.length > 0) {
            return
        }
        root._link = link
        // Now, not bound: setting it reads the contact list.
        root._contacts.account_id = root.accountId
        root._contacts.check_invite(link)
    }

    /// Link core is reading, or "".
    property string _link: ""
    /// Chat's name, as asked with.
    property string _name: ""

    property ContactList _contacts: ContactList {
        onInvite_checked: {
            root._name = name
            root._navigation.push(Qt.resolvedUrl("../pages/InviteDialog.qml"), {
                contacts: root._contacts,
                link: root._link,
                kind: kind,
                name: name
            })
            root._link = ""
        }
        onOwn_invite: {
            root._link = ""
            root.failed(qsTr("This is your own invite link."))
        }
        onError: {
            root._link = ""
            root.failed(message)
        }
        onChat_ready: {
            if (chat_id !== root.chatId) {
                root._navigation.push(Qt.resolvedUrl("../pages/ConversationPage.qml"), {
                    accountId: root.accountId,
                    chatId: chat_id,
                    chatName: root._name
                })
            }
        }
    }

    property PendingNavigation _navigation: PendingNavigation {
        stack: root.stack
        ready: root.ready
    }
}
