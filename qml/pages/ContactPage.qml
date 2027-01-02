import QtQuick 2.0
import Sailfish.Silica 1.0
import "../components"
import "../js/ChatStack.js" as ChatStack
import "../js/Icons.js" as Icons
import "../js/Media.js" as Media
import Piirit 1.0

/*
 * One-to-one chat's contact. Swipe left from conversation, as group page. Read
 * first: picture with facts beside it, their status, call buttons, rows to what
 * the chat holds and how it behaves. Edits and actions in pulley. No address:
 * core's contact words only.
 *
 * Same ChatInfo as group page; one member, the contact. Row read into
 * properties: reload after a change rebuilds nothing on screen.
 *
 * No chat with them yet (`chatId` 0, `personId` given; from MemberOpener): Send
 * message instead of calls, rows on the chat gone.
 */
Page {
    id: page

    property int accountId
    /// 0: no chat with them yet.
    property int chatId: 0
    readonly property bool hasChat: page.chatId > 0
    /// Whose page it is then.
    property int personId: 0
    /// Name shown until core answers.
    property string chatName
    property string errorMessage: ""

    ChatInfo {
        id: chat
        objectName: "chat"
        account_id: page.accountId
        chat_id: page.chatId
        contact_id: page.personId
        onError: page.errorMessage = message
        onClosed: page.leaveChat()
    }

    Connections {
        target: core
        // Name/picture changes arrive via contact; model reloads.
        onCore_event: {
            chat.handle_event(context_id, kind, payload_json)
            commonChats.handle_event(context_id, kind, payload_json)
        }
        onStatus_changed: {
            if (core.status === "ready") {
                chat.reload()
                commonChats.reload()
            }
        }
    }

    // Loaded on first show: most 1:1 chats are never opened. Contact before account: account
    // alone lists every chat. Ids up to 9 (self, devices) have none.
    ChatList {
        id: commonChats
        objectName: "commonChats"
        silent: true
        onError: page.errorMessage = message
    }

    function loadCommonChats() {
        var shown = page.status === PageStatus.Activating || page.status === PageStatus.Active
        if (shown && page.isPerson && commonChats.contact_id === 0) {
            commonChats.contact_id = page.contactId
            commonChats.account_id = page.accountId
        }
    }

    // Not onContactIdChanged: isPerson is still the old one there.
    onIsPersonChanged: page.loadCommonChats()
    onStatusChanged: page.loadCommonChats()

    /// The one member, lifted from row.
    property int contactId: 0
    /// Not self or devices (core's ids up to 9): it blocks, renames, shows keys of none of those.
    readonly property bool isPerson: page.contactId > 9
    /// Self, devices: chat's own icon.
    readonly property string shownPicture: page.contactId > 0 && !page.isPerson
                                           ? chat.avatar_path : page.avatarPath
    /// Given name, empty if none.
    property string givenName: ""
    /// Name they chose.
    property string ownName: ""
    /// Name shown: given, else theirs.
    property string displayName: ""
    property string contactColor: ""
    property string avatarPath: ""
    /// Their status line.
    property string statusLine: ""
    /// Not seen long, or never.
    property bool seenLongAgo: false

    // Chat gone (deleted, contact blocked): conversation below goes too. Confirm or
    // countdown may still run; Silica drops stack ops mid-transition: finish it.
    function leaveChat() {
        if (pageStack.completeAnimation) {
            pageStack.completeAnimation()
        }
        ChatStack.leave(pageStack, page)
    }

    function openMedia(kind) {
        if (kind === "map") {
            map.show(page.chatId, 0, 0)
        } else if (kind === "calls") {
            pageStack.push(Qt.resolvedUrl("CallsPage.qml"), {
                accountId: page.accountId,
                chatId: page.chatId,
                contactName: page.displayName
            })
        } else {
            pageStack.push(Qt.resolvedUrl("ChatMediaPage.qml"), {
                accountId: page.accountId,
                chatId: page.chatId,
                kind: kind,
                canDeleteForEveryone: chat.can_send
            })
        }
    }

    // Own chat right below: back to it, also from the all-chats page. Opened from group's Members
    // (MemberOpener): own chat opens like any other.
    function openChat(chatId, chatName) {
        var below = pageStack.previousPage(page)
        if (chatId === page.chatId && below && below.chatId === chatId) {
            if (pageStack.currentPage === page) {
                pageStack.navigateBack()
            } else {
                pageStack.pop(below)
            }
            return
        }
        // Via the list page: it tracks the open chat for notifications.
        if (typeof appWindow !== "undefined" && appWindow.chatList !== null
                && appWindow.chatList.accountId === page.accountId) {
            appWindow.chatList.openChatAbove(chatId, chatName)
            return
        }
        pageStack.push(Qt.resolvedUrl("ConversationPage.qml"), {
            accountId: page.accountId,
            chatId: chatId,
            chatName: chatName
        })
    }

    /// Call them, or bring existing call to front. One call at a time.
    function placeCall(video) {
        if (typeof appWindow === "undefined") {
            return
        }
        if (!appWindow.placeCall(page.accountId, page.chatId, video === true)) {
            appWindow.showCall()
        }
    }

    function showEncryption() {
        pageStack.push(Qt.resolvedUrl("EncryptionPage.qml"), {
            accountId: page.accountId,
            contactId: page.contactId,
            name: page.displayName
        })
    }

    function editName() {
        pageStack.push(Qt.resolvedUrl("EditNamePage.qml"), {
            chat: chat,
            contactId: page.contactId,
            givenName: page.givenName,
            ownName: page.ownName,
            displayName: page.displayName
        })
    }

    function confirmBlock() {
        var dialog = pageStack.push(Qt.resolvedUrl("BlockContactDialog.qml"), {
            contactName: page.displayName,
            blocking: true
        })
        if (dialog) {
            dialog.accepted.connect(function() {
                chat.block_contact(page.contactId)
            })
        }
    }

    // Silica's countdown, as chat list's delete; core's delete after it.
    RemorsePopup {
        id: deleteRemorse
        objectName: "deleteRemorse"
    }

    function deleteChat() {
        //: Silica's countdown over the contact page, before the chat with
        //: them and its messages are deleted from this device.
        deleteRemorse.execute(qsTr("Deleting chat"), function() { chat.delete_chat() })
    }

    ContactCard {
        id: card
        objectName: "card"
        account_id: page.accountId
        onReady: page.openShared(page.shareChatId, page.shareChatName, path)
        onError: page.errorMessage = message
    }

    /// Chat picked for Share; card is made after pick, so backing out leaves no file.
    property int shareChatId: 0
    property string shareChatName: ""

    /// Send this contact to a chat: vCard on its bar. Reader sends.
    function shareContact() {
        var picker = pageStack.push(Qt.resolvedUrl("ChatPickerPage.qml"), {
            accountId: page.accountId,
            closeOnPick: false,
            //: Over the list of chats, when picking the one to send a contact to.
            title: qsTr("Send to"),
            emptyText: qsTr("No chats yet")
        })
        if (!picker) {
            return
        }
        picker.chatPicked.connect(function (chatId, chatName) {
            page.shareChatId = chatId
            page.shareChatName = chatName
            card.make(page.contactId)
        })
    }

    // Via the list page: it tracks the open chat for notifications.
    function openShared(chatId, chatName, file) {
        if (typeof appWindow !== "undefined" && appWindow.chatList !== null
                && appWindow.chatList.accountId === page.accountId) {
            appWindow.chatList.openChatAbove(chatId, chatName, file)
            return
        }
        pageStack.replace(Qt.resolvedUrl("ConversationPage.qml"), {
            accountId: page.accountId,
            chatId: chatId,
            chatName: chatName,
            sharedFile: file
        })
    }

    MemberOpener {
        id: opener
        chatInfo: chat
        accountId: page.accountId
    }

    MapOpener {
        id: map
        objectName: "map"
        account_id: page.accountId
        chatName: page.chatName
        onError: page.errorMessage = message
    }

    // Picture, full size. None if no picture: initial disc is not one.
    function showPicture() {
        if (page.shownPicture.length === 0) {
            return
        }
        pageStack.push(Qt.resolvedUrl("PicturePage.qml"), {
            fileUrl: Media.fileUrl(page.shownPicture),
            fileName: ""
        })
    }

    // The contact's one row, read into page (Repeater is how QML reads rows).
    // Draws nothing: reload after save rebuilds nothing on screen.
    Repeater {
        model: chat.members

        delegate: Item {
            objectName: "contactDetails"
            width: 0
            height: 0

            Binding { target: page; property: "contactId"; value: model.contact_id }
            Binding { target: page; property: "givenName"; value: model.name }
            Binding { target: page; property: "ownName"; value: model.auth_name }
            Binding { target: page; property: "displayName"; value: model.display_name }
            Binding { target: page; property: "contactColor"; value: model.color }
            Binding { target: page; property: "avatarPath"; value: model.avatar_path }
            Binding { target: page; property: "statusLine"; value: model.status }
            Binding { target: page; property: "seenLongAgo"; value: model.seen_long_ago }
        }
    }

    SilicaFlickable {
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
            bottom: errorBanner.top
        }
        // Else rows show through error text.
        clip: errorBanner.visible
        contentHeight: column.pageHeight + Theme.paddingLarge

        // Delete and Block away from finger: undone only by hand.
        PullDownMenu {
            objectName: "contactMenu"
            visible: page.contactId > 0

            MenuItem {
                objectName: "encryptionInfo"
                visible: page.isPerson
                //: Pulley on a contact's or group's page: opens the page with
                //: the keys' fingerprints.
                text: qsTr("Show encryption info")
                onClicked: page.showEncryption()
            }
            MenuItem {
                objectName: "deleteChat"
                visible: page.hasChat
                //: Pulley on a contact's page: deletes the chat with them from this device.
                text: qsTr("Delete chat")
                onClicked: page.deleteChat()
            }
            MenuItem {
                objectName: "blockContact"
                visible: page.isPerson && !chat.is_blocked
                text: qsTr("Block contact")
                onClicked: page.confirmBlock()
            }
            MenuItem {
                objectName: "shareContact"
                // Keyless card: no use.
                visible: page.isPerson && !chat.keyless
                //: Pulley on a contact's page: sends this contact to another chat.
                text: qsTr("Share")
                onClicked: page.shareContact()
            }
            MenuItem {
                objectName: "editName"
                visible: page.isPerson
                //: Pulley on a contact's page: opens the page to give them a nickname.
                text: qsTr("Edit name")
                onClicked: page.editName()
            }
        }

        HeaderBand {
            headerBottom: pageHeader.y + pageHeader.height
            pictureTop: identity.y + identity.pictureTop
            lastBottom: callButtons.visible ? callButtons.y + callButtons.height
                        : messageButton.visible ? messageButton.y + messageButton.height
                        : statusText.visible ? statusText.y + statusText.height
                        : identity.y + identity.height - identity.pictureTop
        }

        PageColumn {
            id: column
            width: parent.width
            spacing: Theme.paddingMedium

            PageHeader {
                id: pageHeader
                title: qsTr("Contact")
            }

            IdentityRow {
                id: identity
                initial: nameLabel.name
                ownColor: page.contactColor
                picturePath: page.shownPicture
                onPictureClicked: page.showPicture()

                NameLabel {
                    id: nameLabel
                    objectName: "nameLabel"
                    width: parent.width
                    wrapMode: Text.Wrap
                    font.pixelSize: Theme.fontSizeLarge
                    color: Theme.highlightColor
                    // Self is "Me" to core; its chat has the name reader knows.
                    name: page.contactId > 0 && !page.isPerson ? chat.name
                          : page.displayName.length > 0 ? page.displayName : page.chatName
                }

                // Their own name, under the one given here; only when it differs.
                NameLabel {
                    objectName: "ownNameLabel"
                    visible: page.isPerson
                             && page.givenName.length > 0 && page.ownName.length > 0
                             && page.givenName !== page.ownName
                    width: parent.width
                    wrapMode: Text.Wrap
                    font.pixelSize: Theme.fontSizeSmall
                    color: Theme.secondaryHighlightColor
                    //: Under a nickname on a contact's page. %1 is the name
                    //: the contact chose for themselves.
                    name: qsTr("Calls themselves %1").arg(page.ownName)
                }

                // Tap: keys to compare.
                Label {
                    objectName: "encryptionLabel"
                    // Keyless: pulley's info says so in core's words.
                    visible: page.isPerson && chat.loaded && !chat.keyless
                    width: parent.width
                    wrapMode: Text.Wrap
                    font.pixelSize: Theme.fontSizeSmall
                    color: encryptionTap.pressed ? Theme.highlightColor
                                                 : Theme.secondaryHighlightColor
                    textFormat: Text.PlainText
                    text: qsTr("End-to-end encrypted")

                    MouseArea {
                        id: encryptionTap
                        objectName: "encryptionTap"
                        anchors.fill: parent
                        onClicked: page.showEncryption()
                    }
                }

                // Core asks: long-unseen contact may not read soon. Delta Chat's words, for
                // translations.
                Label {
                    objectName: "seenLabel"
                    visible: page.seenLongAgo
                    width: parent.width
                    wrapMode: Text.Wrap
                    font.pixelSize: Theme.fontSizeSmall
                    color: Theme.secondaryHighlightColor
                    //: Under a contact's name: the core has not seen them for
                    //: a long time, or never.
                    text: qsTr("Seen a long time ago")
                }
            }

            // Their own words about themselves, full width: can run long.
            ClampedText {
                id: statusText
                objectName: "statusLabel"
                visible: page.statusLine.length > 0
                color: Theme.primaryColor
                text: page.statusLine
            }

            // Two buttons, one width each. Bindings, not Row: polish never runs headless.
            Item {
                id: callButtons
                objectName: "callButtons"
                visible: chat.can_call
                width: parent.width
                height: visible ? callButton.height : 0

                CallButton {
                    id: callButton
                    objectName: "callButton"
                    x: Theme.horizontalPageMargin
                    width: (parent.width - 2 * Theme.horizontalPageMargin - Theme.paddingLarge) / 2
                    iconName: "icon-m-call"
                    inkShift: Theme.dp(2)
                    //: Button on a contact's page: starts a voice call.
                    label: qsTr("Call")
                    onClicked: page.placeCall(false)
                }
                CallButton {
                    objectName: "videoCallButton"
                    x: callButton.x + callButton.width + Theme.paddingLarge
                    width: callButton.width
                    iconName: Icons.videoCall
                    inkShift: Theme.dp(2)
                    //: Button on a contact's page: starts a call with camera on.
                    label: qsTr("Video call")
                    onClicked: page.placeCall(true)
                }
            }

            // Makes the chat, opens it.
            Button {
                id: messageButton
                objectName: "messageButton"
                // Blocked: core would show the chat again, them still blocked. Keyless: chat takes
                // nothing.
                visible: !page.hasChat && page.isPerson && !chat.keyless && !chat.is_blocked
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                //: Button on the page of a contact there is no chat with yet:
                //: makes the chat and opens it. Delta Chat's "Send Message".
                text: qsTr("Send message")
                onClicked: opener.sendMessage(page.contactId, nameLabel.name)
            }

            // More air between band's edge and first heading. Not 0 high: Column skips it.
            Item {
                objectName: "bandGap"
                width: 1
                height: Theme.paddingSmall
            }

            SectionHeader {
                visible: page.hasChat
                //: Over the rows to a chat's pictures, files, apps, calls and map.
                text: qsTr("In this chat")
            }

            // `=== true`: dconf gives undefined before read.
            DoorGrid {
                objectName: "doors"
                visible: page.hasChat
                kinds: Media.doors(Settings.webxdcEnabled === true, chat.can_call,
                                   Settings.locationStreamingEnabled === true)
                onOpened: page.openMedia(kind)
            }

            SectionHeader {
                visible: page.hasChat
                //: Over a chat's notifications and disappearing messages.
                text: qsTr("Settings")
            }

            ChatNotifications {
                objectName: "notifications"
                visible: page.hasChat
                width: parent.width
                accountId: page.accountId
                chatId: page.chatId
                chat: chat
                muted: chat.is_muted
                onPicked: chat.set_mute_duration(seconds)
            }

            DisappearingMessages {
                objectName: "disappearing"
                visible: page.hasChat
                seconds: chat.ephemeral_timer
                canChange: chat.can_send
                onChosen: chat.set_ephemeral_timer(seconds)
            }

            SectionHeader {
                objectName: "commonChatsHeader"
                visible: commonChats.count > 0
                //: Over the row to the chats a contact is in too. Delta
                //: Chat's "Chats in Common".
                text: qsTr("Chats in common")
            }

            // One row however many: three faces, count, first names; list behind it.
            BackgroundItem {
                id: commonRow
                objectName: "commonChatsRow"
                visible: commonChats.count > 0
                width: parent.width
                height: Theme.itemSizeMedium
                onClicked: pageStack.push(Qt.resolvedUrl("CommonChatsPage.qml"), {
                    chats: commonChats,
                    contactPage: page
                })

                /// First chats' names, ", "-joined; "…" when more. Counts from `faces`: runs while
                /// model inserts, `commonChats.count` then reads a borrowed model.
                readonly property string names: {
                    var shown = []
                    for (var i = 0; i < faces.count && i < 3; i++) {
                        var face = faces.itemAt(i)
                        if (face) {
                            shown.push(face.chatName)
                        }
                    }
                    return shown.join(", ") + (faces.count > 3 ? ", …" : "")
                }
                readonly property real faceSize: Theme.itemSizeExtraSmall
                readonly property int faceCount: Math.min(3, faces.count)

                Repeater {
                    id: faces
                    model: commonChats.rows

                    Avatar {
                        property string chatName: model.name
                        visible: index < 3
                        // Later faces under earlier ones, a third showing.
                        z: 3 - index
                        x: Theme.horizontalPageMargin + index * commonRow.faceSize * 2 / 3
                        anchors.verticalCenter: parent.verticalCenter
                        width: commonRow.faceSize
                        initial: model.name
                        ownColor: model.color
                        // Hidden ones load nothing.
                        picturePath: index < 3 ? model.avatar_path : ""
                    }
                }

                Label {
                    id: commonCount
                    objectName: "commonChatsCount"
                    x: Theme.horizontalPageMargin + commonRow.faceSize
                       + (commonRow.faceCount - 1) * commonRow.faceSize * 2 / 3
                       + Theme.paddingLarge
                    width: parent.width - x - Theme.horizontalPageMargin
                    y: (parent.height - height - commonNames.height) / 2
                    truncationMode: TruncationMode.Fade
                    color: commonRow.highlighted ? Theme.highlightColor : Theme.primaryColor
                    //: Row on a contact's page; %n is how many chats they are in too.
                    text: qsTr("%n chat(s)", "", commonChats.count)
                }

                NameLabel {
                    id: commonNames
                    objectName: "commonChatsNames"
                    x: commonCount.x
                    y: commonCount.y + commonCount.height
                    width: commonCount.width
                    truncationMode: TruncationMode.Fade
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: commonRow.highlighted ? Theme.secondaryHighlightColor
                                                 : Theme.secondaryColor
                    name: commonRow.names
                }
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
