import QtQuick 2.0
import Sailfish.Silica 1.0
import "../components"
import Piirit 1.0

/*
 * Attach a contact: pick one, core writes its vCard, page reports the file
 * and leaves. Looks as NewChatPage. Own page, by URL, as other pickers.
 */
Page {
    id: page

    property int accountId
    property string errorMessage: ""

    /// Absolute path of contact's vCard file (a capture: chat discards once sent).
    signal picked(string path)

    // Empty before core answers: unknown, not none. See NewChatPage.
    property bool contactsLoaded: false
    /// Empty list is a search's. With rows, not with field: placeholder fades out over them.
    property bool searched: false

    // Not bound to field: round trip per keystroke, only last answer used.
    Timer {
        id: searchDebounce
        interval: 250
        // Trimmed: core finds nobody for a name with a space after it.
        onTriggered: contacts.query = searchField.text.trim()
    }

    ContactList {
        id: contacts
        objectName: "contacts"
        account_id: page.accountId
        onError: page.errorMessage = message
        onRows_changed: {
            page.contactsLoaded = true
            if (contacts.count === 0) {
                page.searched = contacts.query.length > 0
            }
        }
    }

    ContactCard {
        id: card
        objectName: "card"
        account_id: page.accountId
        onReady: {
            page.picked(path)
            pageStack.pop()
        }
        onError: page.errorMessage = message
    }

    Connections {
        target: core
        // Model made before core up: nothing to load.
        onStatus_changed: {
            if (core.status === "ready") {
                contacts.reload()
            }
        }
    }

    // Search outside list: see NewChatPage.
    SilicaFlickable {
        anchors.fill: parent
        contentWidth: width
        contentHeight: height

        Column {
            id: heading
            anchors {
                top: parent.top
                left: parent.left
                right: parent.right
            }

            PageHeader {
                //: Over the list of contacts, when picking the one to send
                //: to a chat as a contact card.
                title: qsTr("Contact")
            }

            SearchField {
                id: searchField
                objectName: "searchField"
                width: parent.width
                placeholderText: qsTr("Search")
                onTextChanged: searchDebounce.restart()
            }

            Banner {
                objectName: "errorBanner"
                width: parent.width
                text: page.errorMessage
                onDismissed: page.errorMessage = ""
            }
        }

        SilicaListView {
            anchors {
                top: heading.bottom
                left: parent.left
                right: parent.right
                bottom: parent.bottom
            }
            clip: true
            model: contacts.rows

            // No context menu: picking is the only action.
            delegate: ListItem {
                objectName: "contactRow"
                contentHeight: body.height

                ContactRow {
                    id: body
                    width: parent.width
                    displayName: model.display_name
                    ownColor: model.color
                    picturePath: model.avatar_path
                    match: contacts.query
                }

                onClicked: card.make(model.contact_id)
            }

            ViewPlaceholder {
                objectName: "contactsPlaceholder"
                enabled: page.contactsLoaded && contacts.count === 0
                text: page.searched ? qsTr("Nobody matches") : qsTr("No contacts yet")
            }
        }
    }
}
