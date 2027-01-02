import QtQuick 2.0
import Sailfish.Silica 1.0
import "../components"
import "../js/Errors.js" as Errors
import Piirit 1.0

/*
 * Facts about one message, from its menu: sent, received, what went wrong, who read it and when
 * (own messages; core hears of no others). Tap on person as on members page (MemberOpener).
 */
Page {
    id: page

    property int accountId
    property int messageId
    /// Readers not shown, as reference clients.
    property bool channel: false
    property string errorMessage: ""

    /// Day and time as phone's language has them; same day as `besides`: time alone.
    function when(seconds, besides) {
        var at = new Date(seconds * 1000)
        var time = Format.formatDate(at, Formatter.TimeValue)
        if (besides === undefined) {
            return Format.formatDate(at, Formatter.DateMedium) + ", " + time
        }
        return at.toDateString() === new Date(besides * 1000).toDateString()
                ? time : Format.formatDate(at, Formatter.DateMediumWithoutYear) + ", " + time
    }

    MessageInfo {
        id: info
        objectName: "info"
        channel: page.channel
        account_id: page.accountId
        message_id: page.messageId
        onError: page.errorMessage = message
    }

    Connections {
        target: core
        onCore_event: info.handle_event(context_id, kind, payload_json)
        onStatus_changed: {
            if (core.status === "ready") {
                info.reload()
            }
        }
    }

    // Opener's `chat_with` only; no chat of its own.
    ChatInfo {
        id: contacts
        account_id: page.accountId
        onError: page.errorMessage = message
    }

    MemberOpener {
        id: memberOpener
        chatInfo: contacts
        accountId: page.accountId
    }

    SilicaListView {
        id: list
        objectName: "readerList"
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
            bottom: errorBanner.top
        }
        // Else rows show through error text.
        clip: errorBanner.visible
        model: info.readers

        /// Reader scrolled: header changes leave place alone.
        property bool moved: false
        onMovementStarted: list.moved = true

        // Lines come in with the answer: see EncryptionPage.
        Timer {
            id: toTop
            interval: 0
            onTriggered: list.positionViewAtBeginning()
        }

        header: Column {
            width: list.width
            onHeightChanged: {
                if (!list.moved) {
                    toTop.restart()
                }
            }

            PageHeader {
                //: Heading of the page with a message's times and who read it.
                title: qsTr("Message info")
            }

            DetailItem {
                objectName: "sentItem"
                visible: info.loaded
                //: On the page about a message, beside date and time. Delta Chat's
                //: "message_detail_sent_desktop".
                label: qsTr("Sent")
                value: info.loaded ? page.when(info.sent) : ""
            }

            DetailItem {
                objectName: "receivedItem"
                visible: info.received > 0
                //: On the page about a message, beside date and time. Delta Chat's
                //: "message_detail_received_desktop".
                label: qsTr("Received")
                value: visible ? page.when(info.received) : ""
            }

            Item {
                width: 1
                height: Theme.paddingMedium
            }

            Label {
                objectName: "failure"
                visible: info.failure.length > 0
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.Wrap
                color: Theme.errorColor
                textFormat: Text.PlainText
                text: Errors.words(info.failure)
            }

            SectionHeader {
                objectName: "readBy"
                visible: info.reader_count > 0
                //: Over the people who read a message. %n is how many they are.
                //: Delta Chat's "read_by".
                text: qsTr("Read by %n", "", info.reader_count)
            }
        }

        delegate: MemberRow {
            id: reader
            objectName: "reader" + model.contact_id
            width: list.width
            contactId: model.contact_id
            displayName: model.display_name
            ownColor: model.color
            picturePath: model.avatar_path
            opener: memberOpener
            trailingSpace: readAt.width + Theme.paddingMedium

            Label {
                id: readAt
                objectName: "readAt"
                x: reader.width - width - Theme.horizontalPageMargin
                // Row's own height grows with its menu.
                y: (reader.contentHeight - height) / 2
                font.pixelSize: Theme.fontSizeExtraSmall
                color: reader.highlighted ? Theme.secondaryHighlightColor : Theme.secondaryColor
                textFormat: Text.PlainText
                text: page.when(model.read_at, info.sent)
            }
        }

        VerticalScrollDecorator {}
    }

    Banner {
        id: errorBanner
        objectName: "errorBanner"
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        text: page.errorMessage
        timeout: 8
        onDismissed: page.errorMessage = ""
    }
}
