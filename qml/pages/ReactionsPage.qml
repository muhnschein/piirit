import QtQuick 2.0
import Sailfish.Silica 1.0
import "../components"
import Piirit 1.0

/*
 * Who reacted to message: held reaction in chat opens it. Own reaction: in chat alone. Tap on
 * person as on members page (MemberOpener).
 */
Page {
    id: page

    property int accountId
    property int messageId
    /// Counts only, as reference clients: a joined channel's reader isn't told who.
    property bool channel: false
    property string errorMessage: ""

    MessageReactions {
        id: reactions
        objectName: "reactions"
        account_id: page.accountId
        message_id: page.messageId
        onError: page.errorMessage = message
    }

    Connections {
        target: core
        onCore_event: reactions.handle_event(context_id, kind, payload_json)
        onStatus_changed: {
            if (core.status === "ready") {
                reactions.reload()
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
        objectName: "reactorList"
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
            bottom: errorBanner.top
        }
        // Else rows show through error text.
        clip: errorBanner.visible
        model: page.channel ? null : reactions.people

        /// Reader scrolled: header changes leave place alone.
        property bool moved: false
        onMovementStarted: list.moved = true

        // Counts come in with the answer: see EncryptionPage.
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
                objectName: "reactionsHeader"
                //: Heading of the page that lists who reacted to a message. %n is
                //: how many reactions there are. Delta Chat's "n_reactions".
                title: reactions.loaded ? qsTr("%n reaction(s)", "", reactions.count) : ""
            }

            // Right-aligned as the heading; full width and more lines once one is too short.
            Flow {
                id: counts
                objectName: "reactionCounts"
                readonly property real room: parent.width - 2 * Theme.horizontalPageMargin
                readonly property real oneLine: {
                    var sum = 0
                    for (var i = 0; i < pairs.count; i++) {
                        var pair = pairs.itemAt(i)
                        sum += pair ? pair.width + counts.spacing : 0
                    }
                    return Math.max(0, sum - counts.spacing)
                }
                width: Math.min(counts.room, Math.ceil(counts.oneLine))
                x: parent.width - width - Theme.horizontalPageMargin
                spacing: Theme.paddingLarge

                Repeater {
                    id: pairs
                    model: reactions.chips.length > 0 ? JSON.parse(reactions.chips) : []

                    Item {
                        objectName: "reactionCount"
                        width: number.x + number.width
                        height: number.height

                        EmojiGlyph {
                            id: glyph
                            anchors.verticalCenter: parent.verticalCenter
                            size: number.font.pixelSize
                            emoji: modelData.emoji
                        }
                        Label {
                            id: number
                            x: glyph.width + Theme.paddingSmall
                            font.pixelSize: Theme.fontSizeSmall
                            color: Theme.secondaryColor
                            text: modelData.count
                        }
                    }
                }
            }

            Item {
                width: 1
                height: Theme.paddingLarge
            }

            Label {
                objectName: "countsOnly"
                visible: page.channel
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.Wrap
                color: Theme.secondaryHighlightColor
                //: On the page with a message's reactions, in a channel.
                text: qsTr("Channels do not show who reacted.")
            }
        }

        delegate: MemberRow {
            id: reactor
            objectName: "reactor" + model.contact_id
            width: list.width
            contactId: model.contact_id
            displayName: model.display_name
            ownColor: model.color
            picturePath: model.avatar_path
            isSelf: model.is_self
            opener: memberOpener
            trailingSpace: given.width + Theme.paddingMedium

            EmojiGlyph {
                id: given
                objectName: "reactorEmoji"
                x: reactor.width - width - Theme.horizontalPageMargin
                // Row's own height grows with its menu.
                y: (reactor.contentHeight - height) / 2
                size: Theme.fontSizeExtraLarge
                emoji: model.emoji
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
