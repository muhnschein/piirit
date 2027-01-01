import QtQuick 2.0
import Sailfish.Silica 1.0
import "../components"
import Piirit 1.0

/*
 * Who reacted to message: held reaction in chat opens it. Chips as on message, tap adds or
 * removes own. Tap on person as on members page (MemberOpener).
 */
Page {
    id: page

    property int accountId
    property int messageId
    /// Chat's ChatMessages: sends own reaction.
    property QtObject messages
    property string errorMessage: ""

    /// Counts only, as reference clients: a joined channel's reader isn't told who.
    readonly property bool channel: page.messages.is_channel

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

    // Own reaction refused.
    Connections {
        target: page.messages
        onError: page.errorMessage = message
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

        // Chips come in with the answer: see EncryptionPage.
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

            Flow {
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                spacing: Theme.paddingMedium

                Repeater {
                    model: reactions.chips.length > 0 ? JSON.parse(reactions.chips) : []

                    // Coloured as on the message.
                    Rectangle {
                        id: chip
                        objectName: "reactionChip"
                        readonly property bool mine: modelData.self === true
                        readonly property string emoji: modelData.emoji
                        width: chipCount.x + chipCount.width + Theme.paddingLarge
                        height: chipCount.height + 2 * Theme.paddingMedium
                        radius: height / 2
                        color: chip.mine ? Theme.rgba(Theme.highlightBackgroundColor, 0.9)
                                         : Theme.rgba(Theme.highlightDimmerColor, 0.9)
                        opacity: chipTap.pressed ? Theme.opacityHigh : 1

                        EmojiGlyph {
                            id: chipEmoji
                            x: Theme.paddingLarge
                            anchors.verticalCenter: parent.verticalCenter
                            size: Theme.fontSizeLarge
                            emoji: chip.emoji
                        }

                        Label {
                            id: chipCount
                            objectName: "chipCount"
                            x: chipEmoji.x + chipEmoji.width + Theme.paddingSmall
                            anchors.verticalCenter: parent.verticalCenter
                            color: Theme.primaryColor
                            text: modelData.count
                        }

                        MouseArea {
                            id: chipTap
                            anchors.fill: parent
                            // As chat's `canReact`.
                            enabled: page.messages.can_send || page.messages.is_channel_reader
                            onClicked: page.messages.react(page.messageId, chip.emoji)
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
