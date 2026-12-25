import QtQuick 2.0
import Sailfish.Silica 1.0
import Piirit 1.0
import "../components"
import "../js/Code.js" as Code
import "../js/Emoji.js" as Emoji
import "../js/Links.js" as Links

/*
 * Whole message: bubble collapses long bodies, sender-cut ones hold only a start.
 * Full text from core (`full_text.rs`); Markdown per setting (MessageDelegate.qml).
 * "Select text" swaps label (formatting, links) for selectable field.
 */
Page {
    id: page

    /// Owning account.
    property int accountId: 0
    /// Chat below, not opened again by its own invite.
    property int chatId: 0
    /// Message to show.
    property int messageId: 0
    /// Author, under heading.
    property string senderName: ""
    /// 0 draws Markdown; else as written.
    property int markdownMode: 1

    /// Error, kept on screen: no unexplained blank page.
    property string errorMessage: ""

    /// Body is selectable field.
    property bool selecting: false

    allowedOrientations: Orientation.All

    FullText {
        id: whole
        objectName: "fullText"
        account_id: page.accountId
        message_id: page.messageId
        onError: page.errorMessage = message
    }

    InviteFollower {
        id: invites
        accountId: page.accountId
        chatId: page.chatId
        stack: pageStack
        ready: page.status === PageStatus.Active
        onFailed: page.errorMessage = message
    }

    /// Body from shim rendering; see MessageDelegate.
    readonly property bool drawsStyled: page.markdownMode === 0
                                        && whole.styled_text.length > 0
    /// Body as setting wants.
    readonly property string shownText: page.drawsStyled
                                        ? Code.coloured(whole.styled_text,
                                                        Theme.secondaryHighlightColor)
                                        : whole.text
    /// Same, emoji as pictures; "" if none.
    readonly property string emojiText: Emoji.inText(page.shownText, page.drawsStyled,
                                                     bodyLabel.font.pixelSize)

    /// Swap in selectable field, focused, all selected end-to-start (cursor at start, no scroll).
    function beginSelecting() {
        page.selecting = true
        selectableBody.forceActiveFocus()
        selectableBody.select(selectableBody.text.length, 0)
    }

    SilicaFlickable {
        id: flickable
        objectName: "messageFlickable"
        anchors {
            top: parent.top
            left: parent.left
            right: parent.right
            bottom: errorBanner.top
        }
        // Else rows show through error text.
        clip: errorBanner.visible
        contentHeight: column.height + Theme.paddingLarge

        PullDownMenu {
            MenuItem {
                objectName: "selectItem"
                // Field up: nothing to switch.
                visible: !page.selecting
                enabled: whole.text.length > 0
                //: Pull-down entry on the page showing one whole message:
                //: shows it as text that can be selected, and copied, a
                //: part at a time.
                text: qsTr("Select text")
                onClicked: page.beginSelecting()
            }
            MenuItem {
                objectName: "copyItem"
                enabled: whole.text.length > 0
                text: qsTr("Copy")
                onClicked: {
                    // As written, not rendered.
                    Clipboard.text = whole.text
                    notice.show()
                }
            }
        }

        VerticalScrollDecorator {}

        Column {
            id: column
            width: parent.width
            spacing: Theme.paddingMedium

            PageHeader {
                objectName: "messageHeader"
                //: Heading of the page showing one message on its own.
                title: qsTr("Message")
            }

            // Own label: header `description` draws markup (see ConversationHeader).
            Label {
                objectName: "senderLabel"
                visible: page.senderName.length > 0
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                truncationMode: TruncationMode.Fade
                font.pixelSize: Theme.fontSizeSmall
                color: Theme.secondaryHighlightColor
                // Emoji as Twemoji, as body's.
                readonly property string pictured: Emoji.inText(page.senderName, false,
                                                                font.pixelSize,
                                                                "", Emoji.nameSaturation)
                textFormat: pictured.length > 0 ? Text.StyledText : Text.PlainText
                text: pictured.length > 0 ? pictured : page.senderName
            }

            BusyIndicator {
                objectName: "loadingIndicator"
                anchors.horizontalCenter: parent.horizontalCenter
                size: BusyIndicatorSize.Medium
                running: whole.loading
                visible: running
            }

            Label {
                id: bodyLabel
                objectName: "bodyLabel"
                visible: page.shownText.length > 0 && !page.selecting
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.Wrap
                color: Theme.primaryColor
                linkColor: Theme.highlightColor
                // Plain unless shim rendered it or emoji.
                textFormat: page.drawsStyled || page.emojiText.length > 0
                            ? Text.StyledText : Text.PlainText
                text: page.emojiText.length > 0 ? page.emojiText : page.shownText
                // Labelled link shows its address first (OpenLinkDialog).
                onLinkActivated: {
                    var asks = link.indexOf("piirit-ask:") === 0
                    var address = asks ? link.substring("piirit-ask:".length) : link
                    if (Links.isInvite(address)) {
                        page.errorMessage = ""
                        invites.ask(address)
                    } else if (asks) {
                        pageStack.push(Qt.resolvedUrl("OpenLinkDialog.qml"), { url: address })
                    } else {
                        Qt.openUrlExternally(link)
                    }
                }
            }

            // As written, as Copy copies. focusOnClick lets read-only field focus.
            TextArea {
                id: selectableBody
                objectName: "selectableBody"
                visible: page.selecting
                width: parent.width
                readOnly: true
                focusOnClick: true
                labelVisible: false
                color: Theme.primaryColor
                // Empty until shown: hidden field still lays out.
                text: page.selecting ? whole.text : ""
                // Each selection copied as made.
                onSelectedTextChanged: {
                    if (selectableBody.selectedText.length > 0) {
                        Clipboard.text = selectableBody.selectedText
                        selectionCopied.restart()
                    }
                }
            }

            Label {
                objectName: "emptyLabel"
                visible: whole.loaded && page.shownText.length === 0
                         && page.errorMessage.length === 0
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.Wrap
                font.pixelSize: Theme.fontSizeSmall
                color: Theme.secondaryColor
                //: Shown on the full-message page for a message that
                //: turns out to have no words in it at all.
                text: qsTr("This message has no text")
            }
        }
    }

    // Selection handles report every step: said once they rest.
    Timer {
        id: selectionCopied
        objectName: "selectionCopied"
        interval: 400
        onTriggered: notice.show()
    }

    Notice {
        id: notice
        objectName: "notice"
        duration: Notice.Short
        // Drawn over window: clear of error text.
        verticalOffset: -errorBanner.height
        text: qsTr("Copied")
    }

    // Failure stays: a passing notice can't explain empty page.
    Banner {
        id: errorBanner
        objectName: "failure"
        labelObjectName: "errorLabel"
        tone: "error"
        timeout: 0
        text: page.errorMessage
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
    }
}
