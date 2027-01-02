import QtQuick 2.0
import Sailfish.Silica 1.0
import "."
import "../js/Media.js" as Media
// Not `Format`: Silica's, which knows phone's 12/24-hour setting.
import "../js/Format.js" as AppFormat
import "../js/Calls.js" as Calls
import "../js/Code.js" as Code
import "../js/Emoji.js" as Emoji
import "../js/Icons.js" as Icons
import "../js/Links.js" as Links

/*
 * One message: loads and measures alone, no page.
 *
 * Sender's strings pinned PlainText (default goes rich: remote images on draw). Exceptions,
 * StyledText never RichText (nothing loads): Markdown body is shim's rendering (markdown.rs),
 * message chars escaped, only shim's tags; emoji body or quote escaped, only added tag an
 * <img> of shipped picture (Emoji.js).
 *
 * Bindings, not Column: positioners size in polish pass, never run headless.
 */
Item {
    id: root

    /// Attachment open: URL, not path (preview encodes). `previewWidth`: picture width here, so
    /// full view decodes same.
    signal openRequested(url fileUrl, string fileName, string viewType,
                         real previewWidth)
    /// Read message on own page.
    signal fullTextRequested()
    /// Invite link tapped; page asks, follows.
    signal inviteRequested(string link)
    /// Contact card tapped; page asks, opens chat.
    signal cardRequested()
    /// Fetch rest of header-only message.
    signal downloadRequested()
    /// Webxdc app tapped; page runs it.
    signal appRequested()
    /// Reaction chip tapped: model decides add or remove.
    signal reactionRequested(string emoji)
    /// Chip held: who reacted.
    signal reactionsRequested()
    /// Call tapped: page decides ring or call back.
    signal callRequested()
    /// Long press on a control: row menu.
    signal menuRequested()
    /// Quote tapped: page goes to quoted message.
    signal quoteRequested()
    /// Location tapped: page shows map.
    signal locationRequested()

    /// One surface: tap opens, long press menu. Attachments and links take no tap of own: Text
    /// with a link handler keeps the press on a link, so holding it opened no menu.
    function tapped(x, y) {
        var link = root.linkAt(x, y)
        if (link.length > 0) {
            root.followLink(link)
            return
        }
        if (root.isCall) {
            root.callRequested()
            return
        }
        // Null for no file: nothing to open.
        var preview = attachment.item
        if (preview && preview.isApp) {
            // Apps run here; system opens nothing for .xdc.
            root.appRequested()
        } else if (preview && preview.isCard) {
            root.cardRequested()
        } else if (preview && preview.openable) {
            root.openRequested(preview.fileUrl, root.fileName, preview.openAs,
                               preview.pictureWidth)
        } else if (root.showsLocation) {
            root.locationRequested()
        } else if (root.canDownload) {
            root.downloadRequested()
        }
    }

    /// Link of body at point of this item; "" none.
    function linkAt(x, y) {
        // Core notice: label laid out unseen, name in it may hold a URL.
        if (root.isInfo || !messageLabel.shown || !root.bodyStyled) {
            return ""
        }
        var at = root.mapToItem(messageLabel, x, y)
        return messageLabel.linkAt(at.x, at.y)
    }

    /// Labelled link shows its address first (OpenLinkDialog).
    function followLink(link) {
        var asks = link.indexOf("piirit-ask:") === 0
        var address = asks ? link.substring("piirit-ask:".length) : link
        if (Links.isInvite(address)) {
            root.inviteRequested(address)
        } else if (asks) {
            pageStack.push(Qt.resolvedUrl("../pages/OpenLinkDialog.qml"), { url: address })
        } else {
            Qt.openUrlExternally(link)
        }
    }

    property string messageText: ""
    /// Shim's reactions JSON: {emoji, count, self}, most frequent first.
    property string reactions: ""
    /// Parsed once per change, not per chip.
    readonly property var reactionList: root.reactions.length > 0
                                        ? JSON.parse(root.reactions) : []
    /// Shim StyledText rendering; empty: as written.
    property string styledText: ""
    /// 0 draws Markdown; else as written.
    property int markdownMode: 1
    /// Sender edited: footer says so.
    property bool isEdited: false
    /// Saved, or a copy in Saved Messages: bookmark in footer, as reference clients.
    property bool isSaved: false
    /// downloadState: Done, Available, InProgress, Failure, Undecipherable. Not Done, not empty:
    /// header only.
    property string downloadState: ""
    property bool isOutgoing: false
    property bool isInfo: false
    property bool isForwarded: false
    /// Pinned for everyone: footer marks it.
    property bool isPinned: false
    /// Search led here: flash.
    property bool isFound: false
    // DC_STATE_*: 20 pending, 24 failed, 26 delivered, 28 read.
    property int deliveryState: 0
    // Unix seconds.
    property double sentAt: 0
    /// Heading above isn't day it was sent: footer has date too.
    property bool sentOtherDay: false
    property string senderName: ""
    property string senderColor: ""
    // Groups and Saved Messages name speaker.
    property bool showSender: false
    property string quoteText: ""
    property string quoteAuthor: ""
    /// Quoted voice message: its done transcript shows in place of core's words.
    property bool quoteIsVoice: false
    property int quoteMessageId: 0
    property string filePath: ""
    property string fileName: ""
    property string fileMime: ""
    // Real: QML has no 64-bit int.
    property real fileBytes: 0
    /// Sound ms; 0 if core silent.
    property int durationMs: 0
    // Text, Image, Gif, Sticker, Audio, Voice, Video, File, Call, Webxdc, Vcard.
    property string viewType: "Text"
    property int imageWidth: 0
    property int imageHeight: 0
    /// Not seen before; see AttachmentPreview.
    property bool isNew: false
    /// `hasHtml`: text partial; rest is HTML part only core fetches.
    property bool hasHtml: false
    // Shared contact, parsed by core.
    property string vcardName: ""
    property string vcardAddr: ""
    property string vcardColor: ""
    // Webxdc app, read out by core.
    property string webxdcName: ""
    property string webxdcDocument: ""
    property string webxdcSummary: ""
    property string webxdcIcon: ""
    /// Webxdc on. Attachment decides app or file; `tapped` asks it: one answer.
    property bool appsEnabled: false
    /// List dragged/flicked; see AttachmentPreview.
    property bool scrolling: false
    /// Core call state (Alerting, Active, Completed, Missed, Declined, Canceled). Empty/unknown:
    /// core's sentence.
    property string callState: ""
    property bool callHasVideo: false
    /// Seconds, completed call.
    property int callDuration: 0
    /// Carries a point (`hasLocation`).
    property bool hasLocation: false
    /// Core's notice that sender shares location live.
    property bool startsLocation: false
    /// Location on (setting); off, rows open no map.
    property bool locationsEnabled: false
    /// Tap shows a map.
    readonly property bool showsLocation: root.locationsEnabled
                                          && (root.hasLocation || root.startsLocation)
    /// Body just point's osm.org link (location.rs `osm_link`): row stands for it, body hidden.
    /// Location off: link only way to place.
    readonly property bool linkOnly: root.showsLocation && root.hasLocation
        && /^https:\/\/www\.openstreetmap\.org\/\?mlat=\S*$/.test(root.messageText.trim())
    /// Body drawn.
    readonly property bool showsText: root.messageText.length > 0 && !root.linkOnly
    /// Profile and message, for voice transcript.
    property int accountId: 0
    property int messageId: 0
    /// App-wide `Transcriber`; see AttachmentPreview.
    property QtObject transcriber: null
    /// See AttachmentPreview.
    property QtObject sounds: null
    property Item soundOwner: null
    property Component transcriptMaker: null
    /// Voice message's `Transcript`, or null (row menu reads it).
    readonly property QtObject transcript: attachment.item ? attachment.item.transcript : null

    /// Row is a call.
    readonly property bool isCall: root.viewType === "Call"
                                   && root.callState.length > 0
    /// Call headline, sub-line; see Calls.js.
    readonly property string callTitle: root.isCall
                                        ? Calls.title(root.callState, root.callHasVideo) : ""
    readonly property string callDetail: Calls.detail(root.callState, root.callDuration,
                                                      root.isOutgoing)
    /// Missed, declined, canceled: "bad" colour.
    readonly property bool callFailed: Calls.failed(root.callState)

    property bool hasFile: filePath.length > 0
    // Sticker: picture, no bubble.
    readonly property bool isSticker: root.viewType === "Sticker" && root.hasFile
    /// Sticker that draws: moving WebP, damaged file don't.
    readonly property bool stickerDrawn: root.isSticker && attachment.item !== null
                                         && !attachment.item.pictureFailed

    /// Shim's rendering, if any. Raw text as StyledText is what pinning prevents.
    readonly property bool drawsStyled: root.markdownMode === 0
                                        && root.styledText.length > 0
    /// Body per setting.
    readonly property string shownText: root.drawsStyled
                                        ? Code.coloured(root.styledText,
                                                        Theme.secondaryHighlightColor)
                                        : root.messageText

    /// Few emoji, nothing else: drawn big, own layout (Emoji.js `bigLayout`). Not a file's
    /// caption.
    readonly property bool bigEmoji: !root.hasFile && Emoji.onlyEmoji(root.messageText)
    /// Big emoji's edge, px.
    readonly property real bigEdge: Math.round(Theme.fontSizeMedium * Emoji.bigScale)
    /// Big emoji's pictures and extent; empty when not big.
    readonly property var bigPictures: root.bigEmoji
        ? Emoji.bigLayout(root.messageText, root.bigEdge, root.maxWidth)
        : ({ pictures: [], width: 0, height: 0 })
    /// Body with emoji pictures (EmojiGlyph), or "" for as written.
    readonly property string emojiBody: !root.isCall && !root.bigEmoji
                                        ? Emoji.inText(root.shownText, root.drawsStyled,
                                                       messageLabel.font.pixelSize)
                                        : ""
    /// Body as drawn, and whether StyledText.
    readonly property string bodyText: root.bigEmoji ? ""
                                       : root.emojiBody.length > 0
                                       ? root.emojiBody : root.shownText
    readonly property bool bodyStyled: root.drawsStyled || root.emojiBody.length > 0
    /// Header only, fetching, or failed: tappable.
    readonly property bool heldBack: root.downloadState.length > 0
                                     && root.downloadState !== "Done"
    /// Download states offering rest.
    readonly property bool canDownload: root.downloadState === "Available"
                                        || root.downloadState === "Failure"

    /// Offer text here: bubble sizes from it.
    //: Opens the whole message on a page of its own.
    readonly property string fullText: qsTr("View full message")

    /// Offer width; 0 when absent.
    readonly property real actionsWidth: root.showsFull
                                         ? fullMetric.implicitWidth : 0

    /// Footer: pinned, edited, time, progress. Built once.
    readonly property string footerText: (root.isPinned ? "📌 " : "")
                                         + (root.isEdited ? qsTr("Edited") + " · " : "")
                                         + (root.sentOtherDay
                                            ? Qt.formatDate(new Date(root.sentAt * 1000),
                                                            Qt.DefaultLocaleShortDate) + " " : "")
                                         + Format.formatDate(new Date(root.sentAt * 1000),
                                                             Formatter.TimeValue)
                                         + (root.isOutgoing
                                            ? " " + AppFormat.stateMark(root.deliveryState) : "")

    /// Body lines before page takes over (a paragraph). Not lifted in place: open body made row
    /// taller than view, unscrollable.
    property int collapsedLines: 12
    /// Not captionless pictures. Held-back message has its whole caption (core 2.73).
    readonly property bool hasBody: root.showsText && !root.isCall
    /// Core cut message: rest in HTML part, off phone. `hasHtml` alone too broad: core sets it
    /// for most mail (HTML alternative/only, stripped quote, forward). Only real cut ends in
    /// core's `[...]` marker: rest missing, not a second rendering.
    readonly property bool wasCut: root.hasHtml
                                   && root.messageText.slice(-5) === "[...]"
    /// Offer page: anything not shown whole, every cut message.
    readonly property bool showsFull: root.hasBody
                                      && (root.wasCut || messageLabel.truncated)

    /// Kind (or name, brackets and all) and size of held-back file, which core puts at text's end
    /// ("[Video – 3.00 MiB]"), when that end is cut off here.
    readonly property string heldNote: {
        var note = root.heldBack && messageLabel.truncated
                   ? /\[((?:[^\[\]\n]|\[[^\[\]\n]*\])+)\]$/.exec(root.messageText) : null
        return note ? note[1] : ""
    }

    /// Bookmark's side, a footer line high.
    readonly property real savedMarkSize: Theme.fontSizeExtraSmall
    /// Room bookmark takes beside footer text; 0 unsaved.
    readonly property real savedMarkWidth: root.isSaved
                                           ? root.savedMarkSize + Theme.paddingSmall : 0

    // Bubble as wide as content, measured off unconstrained copies (real label would loop).
    property real maxWidth: root.width * 0.78 - 2 * Theme.paddingMedium
    /// Width all but offer wants; body wraps here. Wrapping at offer-widened width loops (fits,
    /// offer goes, bubble narrows, no fit); QML drops a binding, width then rides arrival order.
    /// Offer never reaches this; bubble's is this widened for it.
    property real bodyWidth: Math.min(
        root.maxWidth,
        Math.max(textMetric.implicitWidth,
                 root.bigPictures.width,
                 attachmentMetric.implicitWidth,
                 root.isCall ? callRow.wantedWidth : 0,
                 locationRow.shown ? locationRow.wantedWidth : 0,
                 reactionRow.wantedWidth,
                 footerMetric.implicitWidth + root.savedMarkWidth,
                 root.attachmentFillsBubble ? root.maxWidth : 0,
                 // As AttachmentPreview's `stickerSide`.
                 root.isSticker ? 2 * Theme.itemSizeExtraLarge : 0,
                 Theme.itemSizeSmall))
    /// Attachment fills bubble: preview's `wantsFullWidth`, computed here (preview null while
    /// loading; asking it decoded a picture twice). Keep in step; qml_bubble_width.rs checks.
    readonly property bool attachmentFillsBubble: root.hasFile
        && (root.viewType === "Image"
            || root.viewType === "Gif" || root.viewType === "Video"
            || root.viewType === "Audio" || root.viewType === "Voice"
            || root.viewType === "Vcard"
            || (Media.previewKind(root.fileMime) !== ""
                && root.fileMime.indexOf("openxmlformats") === -1)
            || (root.viewType === "Webxdc" && root.appsEnabled
                && root.webxdcName.length > 0))
    /// Bubble width: content, widened to hold offer.
    property real contentWidth: Math.min(root.maxWidth,
                                         Math.max(root.bodyWidth,
                                                  root.actionsWidth))

    // Chips hang below bubble; row makes room, else they overlap next message.
    height: (root.isInfo ? infoLabel.height : bubble.height)
            + (reactionRow.shown ? reactionRow.height - root.chipOverlap : 0)
            + 2 * Theme.paddingSmall

    /// How far chips reach up bottom edge: hung on it, no more (footer time in that corner).
    readonly property real chipOverlap: Theme.paddingMedium - Theme.paddingSmall / 2

    // Next part right below last present; gap only when both present.
    function below(previous, mine) {
        return previous.y + previous.height
               + (mine && previous.height > 0 ? Theme.paddingSmall : 0)
    }

    Text {
        id: textMetric
        visible: false
        font: messageLabel.font
        // Measured as drawn: bold wider.
        textFormat: root.bodyStyled ? Text.StyledText : Text.PlainText
        // Text not drawn (call, hidden link): doesn't size bubble.
        text: root.isCall || !root.showsText ? "" : root.bodyText
        // Body lines unwrapped, as many as label shows: widest sets body width, even past bubble.
        maximumLineCount: root.collapsedLines
    }

    Text {
        id: attachmentMetric
        visible: false
        font.pixelSize: Theme.fontSizeMedium
        textFormat: Text.PlainText
        // Asked of preview, not its label.
        text: attachment.item ? attachment.item.genericText : ""
    }

    // Offer measured unconstrained, else width loops through bubble.
    Text {
        id: fullMetric
        objectName: "fullMetric"
        visible: false
        font.pixelSize: Theme.fontSizeSmall
        textFormat: Text.PlainText
        text: root.showsFull ? root.fullText : ""
    }

    // Footer likewise: "Edited" can widen one-word bubble.
    Text {
        id: footerMetric
        visible: false
        font.pixelSize: Theme.fontSizeExtraSmall
        textFormat: Text.PlainText
        text: root.footerText
    }

    // Chip counts end to end, for strip width (emoji square each).
    Text {
        id: reactionMetric
        visible: false
        font.pixelSize: Theme.fontSizeSmall
        textFormat: Text.PlainText
        text: {
            var parts = []
            for (var i = 0; i < root.reactionList.length; i++) {
                parts.push(root.chipCount(root.reactionList[i]))
            }
            return parts.join("")
        }
    }

    // One chip-font line: chip height; emoji a line high, picture or text.
    Text {
        id: chipLineMetric
        visible: false
        font.pixelSize: Theme.fontSizeSmall
        textFormat: Text.PlainText
        text: "0"
    }

    /// Count only for more than one: "👍", not "👍 1".
    function chipCount(reaction) {
        return reaction.count > 1 ? "" + reaction.count : ""
    }

    // Core notice, not typed: centred, unadorned.
    Label {
        id: infoLabel
        objectName: "infoLabel"
        // Optional parts size by own reason, never `visible` (false for whole covered page:
        // measuring rows collapsed while away). See qml_hidden_rows.rs.
        readonly property bool shown: root.isInfo
        visible: infoLabel.shown
        height: infoLabel.shown ? implicitHeight : 0
        anchors.centerIn: parent
        width: parent.width - 2 * Theme.horizontalPageMargin
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        font.pixelSize: Theme.fontSizeExtraSmall
        // Live sharing's notice opens map: lit as tappable.
        color: root.showsLocation && root.startsLocation ? Theme.highlightColor
                                                         : Theme.secondaryColor
        textFormat: Text.PlainText
        // Hidden text is laid out too: body wrapped twice per message.
        text: infoLabel.shown ? root.messageText : ""
    }

    Rectangle {
        id: bubble
        objectName: "bubble"
        readonly property bool shown: !root.isInfo
        visible: bubble.shown
        x: root.isOutgoing
           ? root.width - width - Theme.horizontalPageMargin
           : Theme.horizontalPageMargin
        width: root.contentWidth + 2 * Theme.paddingMedium
        height: bubble.shown ? footerLabel.y + footerLabel.height + Theme.paddingMedium : 0
        radius: Theme.paddingMedium
        // Found message lit, not outlined: border would resize, move rows.
        color: root.isFound
               ? Theme.rgba(Theme.highlightColor, 0.5)
               // Sticker on conversation, no bubble.
               : root.isSticker ? "transparent"
               : root.isOutgoing ? Theme.rgba(Theme.highlightBackgroundColor, 0.25)
                                 : Theme.rgba(Theme.secondaryColor, 0.12)
        Behavior on color { ColorAnimation { duration: 400 } }

        Label {
            id: senderLabel
            objectName: "senderLabel"
            readonly property bool shown: root.showSender && !root.isOutgoing
                                          && root.senderName.length > 0
            visible: senderLabel.shown
            height: senderLabel.shown ? implicitHeight : 0
            x: Theme.paddingMedium
            y: Theme.paddingMedium
            width: root.contentWidth
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeExtraSmall
            color: root.senderColor.length > 0 ? root.senderColor : Theme.highlightColor
            // Emoji as Twemoji, as body's.
            readonly property string pictured: senderLabel.shown
                                               ? Emoji.inText(root.senderName, false,
                                                              font.pixelSize,
                                                              "", Emoji.nameSaturation)
                                               : ""
            textFormat: senderLabel.pictured.length > 0 ? Text.StyledText : Text.PlainText
            text: !senderLabel.shown ? ""
                  : senderLabel.pictured.length > 0 ? senderLabel.pictured : root.senderName
        }

        // Marked as reference client, above quote (covers whole message). Not remote text: no
        // pinning, but kept out of messageText.
        Label {
            id: forwardedLabel
            objectName: "forwardedLabel"
            readonly property bool shown: root.isForwarded
            visible: forwardedLabel.shown
            height: forwardedLabel.shown ? implicitHeight : 0
            x: Theme.paddingMedium
            y: root.below(senderLabel, forwardedLabel.shown)
            width: root.contentWidth
            wrapMode: Text.Wrap
            font.pixelSize: Theme.fontSizeExtraSmall
            font.italic: true
            color: Theme.secondaryColor
            textFormat: Text.PlainText
            text: forwardedLabel.shown ? qsTr("Forwarded") : ""
        }

        // Quote, bar down left. Own tap: goes to original, not message's own (file, call).
        // Made only for a quote, as call and offer below: most rows have none.
        Loader {
            id: quoteRow
            objectName: "quoteRow"
            readonly property bool shown: root.quoteText.length > 0
            active: quoteRow.shown
            visible: quoteRow.shown
            x: Theme.paddingMedium
            y: root.below(forwardedLabel, quoteRow.shown)
            width: root.contentWidth
            // Explicit: Loader keeps last item's height after unloading it.
            height: quoteRow.shown && quoteRow.item ? quoteRow.item.implicitHeight : 0

            sourceComponent: Item {
                id: quoteItem
                implicitHeight: quoteLabel.y + quoteLabel.height

                readonly property bool transcribes: root.quoteIsVoice && root.quoteMessageId > 0
                                                    && root.transcriber !== null
                                                    && root.transcriber.enabled === true
                property QtObject transcript: null
                // 3 = `Transcript` done.
                readonly property string said: quoteItem.transcript !== null
                                               && quoteItem.transcript.state === 3
                                               && quoteItem.transcript.text.length > 0
                                               ? "🎤 " + quoteItem.transcript.text
                                               : root.quoteText
                readonly property string pictured: Emoji.inText(quoteItem.said, false,
                                                                Theme.fontSizeExtraSmall)

                // As AttachmentPreview's: made once, retargeted, dropped when off.
                function placeTranscript() {
                    if (!quoteItem.transcribes) {
                        if (quoteItem.transcript !== null) {
                            quoteItem.transcript.destroy()
                            quoteItem.transcript = null
                        }
                    } else if (quoteItem.transcript !== null) {
                        quoteItem.transcript.account_id = root.accountId
                        quoteItem.transcript.message_id = root.quoteMessageId
                    } else {
                        var maker = root.transcriptMaker !== null
                                    ? root.transcriptMaker
                                    : Qt.createComponent(Qt.resolvedUrl("MessageTranscript.qml"))
                        quoteItem.transcript = maker.createObject(quoteItem, {
                            account_id: root.accountId,
                            message_id: root.quoteMessageId
                        })
                    }
                }
                onTranscribesChanged: quoteItem.placeTranscript()
                Connections {
                    target: root
                    onQuoteMessageIdChanged: quoteItem.placeTranscript()
                    onAccountIdChanged: quoteItem.placeTranscript()
                }
                Component.onCompleted: quoteItem.placeTranscript()

                // Press lit as Silica's: own area takes press from row, row's highlight stays off.
                Rectangle {
                    anchors.fill: parent
                    visible: quoteArea.pressed
                    color: Theme.rgba(Theme.highlightBackgroundColor,
                                      Theme.highlightBackgroundOpacity)
                }

                MouseArea {
                    id: quoteArea
                    objectName: "quoteArea"
                    anchors.fill: parent
                    onClicked: root.quoteRequested()
                    onPressAndHold: root.menuRequested()
                }

                Rectangle {
                    width: 2
                    height: parent.height
                    color: Theme.highlightColor
                }

                Label {
                    id: quoteAuthorLabel
                    objectName: "quoteAuthor"
                    x: 2 + Theme.paddingSmall
                    width: parent.width - 2 - Theme.paddingSmall
                    truncationMode: TruncationMode.Fade
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: Theme.highlightColor
                    readonly property string pictured: Emoji.inText(root.quoteAuthor, false,
                                                                    font.pixelSize,
                                                                    "", Emoji.nameSaturation)
                    textFormat: quoteAuthorLabel.pictured.length > 0 ? Text.StyledText
                                                                     : Text.PlainText
                    text: quoteAuthorLabel.pictured.length > 0 ? quoteAuthorLabel.pictured
                                                               : root.quoteAuthor
                }

                Label {
                    id: quoteLabel
                    objectName: "quoteLabel"
                    x: quoteAuthorLabel.x
                    y: quoteAuthorLabel.height
                    width: quoteAuthorLabel.width
                    maximumLineCount: 2
                    wrapMode: Text.Wrap
                    // Elided only without pictures: see body.
                    truncationMode: quoteItem.pictured.length > 0 ? TruncationMode.None
                                                                  : TruncationMode.Elide
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: Theme.secondaryColor
                    // Plain unless emoji: see top.
                    textFormat: quoteItem.pictured.length > 0 ? Text.StyledText : Text.PlainText
                    text: quoteItem.pictured.length > 0 ? quoteItem.pictured : quoteItem.said
                }
            }
        }

        // Any attachment kind, one component knows them. Reports, never acts. Built only with file:
        // text rows skip renderers.
        Loader {
            id: attachment
            x: Theme.paddingMedium
            y: root.below(quoteRow, height > 0)
            active: root.hasFile
            sourceComponent: AttachmentPreview {
                objectName: "attachment"
                contentWidth: root.contentWidth
                filePath: root.filePath
                fileName: root.fileName
                fileMime: root.fileMime
                fileBytes: root.fileBytes
                durationMs: root.durationMs
                viewType: root.viewType
                imageWidth: root.imageWidth
                imageHeight: root.imageHeight
                isNew: root.isNew
                vcardName: root.vcardName
                vcardAddr: root.vcardAddr
                vcardColor: root.vcardColor
                webxdcName: root.webxdcName
                webxdcDocument: root.webxdcDocument
                webxdcSummary: root.webxdcSummary
                webxdcIcon: root.webxdcIcon
                appsEnabled: root.appsEnabled
                scrolling: root.scrolling
                accountId: root.accountId
                messageId: root.messageId
                transcriber: root.transcriber
                sounds: root.sounds
                soundOwner: root.soundOwner
                transcriptMaker: root.transcriptMaker
                isOutgoing: root.isOutgoing
                sentAt: root.sentAt
                // Long press on own control: row menu.
                onMenuRequested: root.menuRequested()
            }
        }

        // Call: kind, outcome, length, instead of text.
        Loader {
            id: callRow
            objectName: "callRow"
            readonly property bool shown: root.isCall
            /// Icon, gap, wider of two lines.
            readonly property real wantedWidth: callRow.item ? callRow.item.wantedWidth : 0
            active: callRow.shown
            visible: callRow.shown
            x: Theme.paddingMedium
            y: root.below(attachment, callRow.shown)
            width: root.contentWidth
            height: callRow.shown && callRow.item ? callRow.item.implicitHeight : 0

            sourceComponent: Item {
                id: callBox
                readonly property real wantedWidth:
                    callIcon.width + Theme.paddingMedium
                    + Math.max(callTitleMetric.implicitWidth, callDetailMetric.implicitWidth)
                implicitHeight: Math.max(callIcon.height,
                                         callTitleLabel.height + callDetailLabel.height)

                Text {
                    id: callTitleMetric
                    objectName: "callTitleMetric"
                    visible: false
                    font.pixelSize: Theme.fontSizeMedium
                    textFormat: Text.PlainText
                    text: root.callTitle
                }

                Text {
                    id: callDetailMetric
                    objectName: "callDetailMetric"
                    visible: false
                    font.pixelSize: Theme.fontSizeExtraSmall
                    textFormat: Text.PlainText
                    text: root.callDetail
                }

                Image {
                    id: callIcon
                    objectName: "callIcon"
                    width: Theme.iconSizeMedium
                    height: Theme.iconSizeMedium
                    anchors.verticalCenter: parent.verticalCenter
                    // Theme icons take colour after `?`.
                    source: (root.callHasVideo ? "image://theme/icon-m-video?"
                                               : "image://theme/icon-m-call?")
                            + (root.callFailed ? Theme.errorColor : Theme.highlightColor)
                }

                Label {
                    id: callTitleLabel
                    objectName: "callTitle"
                    x: callIcon.width + Theme.paddingMedium
                    y: callDetailLabel.height > 0
                       ? Math.floor((callBox.height - height - callDetailLabel.height) / 2)
                       : Math.floor((callBox.height - height) / 2)
                    width: callBox.width - x
                    truncationMode: TruncationMode.Fade
                    color: root.callFailed ? Theme.errorColor : Theme.primaryColor
                    textFormat: Text.PlainText
                    text: root.callTitle
                }

                Label {
                    id: callDetailLabel
                    objectName: "callDetail"
                    x: callTitleLabel.x
                    y: callTitleLabel.y + callTitleLabel.height
                    width: callTitleLabel.width
                    height: root.callDetail.length > 0 ? implicitHeight : 0
                    truncationMode: TruncationMode.Fade
                    font.pixelSize: Theme.fontSizeExtraSmall
                    color: Theme.secondaryColor
                    textFormat: Text.PlainText
                    text: root.callDetail
                }
            }
        }

        // Pin and word: whole row opens map. No picture of the map (fetch would tell
        // OpenStreetMap where reader's chats are).
        Item {
            id: locationRow
            objectName: "locationRow"
            readonly property bool shown: root.showsLocation && !root.isInfo
            readonly property real wantedWidth: locationIcon.width + Theme.paddingSmall
                                                + locationMetric.implicitWidth
            visible: locationRow.shown
            x: Theme.paddingMedium
            y: root.below(callRow.shown ? callRow : attachment, locationRow.shown)
            width: root.contentWidth
            height: locationRow.shown ? Math.max(locationIcon.height, locationLabel.height) : 0

            Text {
                id: locationMetric
                visible: false
                font.pixelSize: Theme.fontSizeMedium
                textFormat: Text.PlainText
                text: locationLabel.text
            }

            Image {
                id: locationIcon
                width: Theme.iconSizeSmall
                height: Theme.iconSizeSmall
                anchors.verticalCenter: parent.verticalCenter
                source: "image://theme/icon-m-location?" + Theme.highlightColor
            }

            Label {
                id: locationLabel
                objectName: "locationLabel"
                x: locationIcon.width + Theme.paddingSmall
                anchors.verticalCenter: parent.verticalCenter
                width: locationRow.width - x
                truncationMode: TruncationMode.Fade
                color: Theme.highlightColor
                textFormat: Text.PlainText
                //: In a message that carries a place; tapping it shows the place on a map.
                text: qsTr("Location")
            }
        }

        Label {
            id: messageLabel
            objectName: "messageLabel"
            readonly property bool shown: root.showsText && !root.isCall
            visible: messageLabel.shown
            height: !messageLabel.shown ? 0
                    : root.bigEmoji ? root.bigPictures.height : implicitHeight
            x: Theme.paddingMedium
            // Under location, call, else attachment; rows below chain from here.
            y: root.below(locationRow.shown ? locationRow
                          : callRow.shown ? callRow : attachment, messageLabel.shown)
            // Body width, not bubble's: differ only when offer widened it.
            width: root.bodyWidth
            wrapMode: Text.Wrap
            // Long body cut to a few lines; rest on page (row taller than view can't be scrolled
            // past). Line cap, not text cut: slicing a rendering could leave tag open.
            maximumLineCount: root.collapsedLines
            // Cut, not elided, with pictures: Qt lays elided last line out on its own, puts there
            // every picture whose place in whole text falls inside that line's length (one at
            // start drew over last line, its gap left on first). Offer below says it's cut.
            truncationMode: root.emojiBody.length > 0 ? TruncationMode.None
                                                      : TruncationMode.Elide
            color: Theme.primaryColor
            linkColor: Theme.highlightColor
            // Plain unless shim rendered: see top.
            textFormat: root.bodyStyled ? Text.StyledText : Text.PlainText
            text: root.bodyText

            // Big emoji in place of text.
            Repeater {
                model: root.bigPictures.pictures
                Image {
                    objectName: "bigEmoji"
                    x: modelData.x
                    y: modelData.y
                    width: root.bigEdge
                    height: root.bigEdge
                    sourceSize.width: root.bigEdge
                    sourceSize.height: root.bigEdge
                    // Not asynchronous: five at most; would pop in as rows scroll in.
                    smooth: true
                    source: Emoji.artBase + modelData.picture + ".svg"
                }
            }
        }

        // Body not fitting: two-word tap in download offer's colour.
        Loader {
            id: bodyActions
            objectName: "bodyActions"
            readonly property bool shown: root.showsFull
            active: bodyActions.shown
            visible: bodyActions.shown
            x: Theme.paddingMedium
            y: root.below(messageLabel, bodyActions.shown)
            width: root.contentWidth
            height: bodyActions.shown && bodyActions.item ? bodyActions.item.implicitHeight : 0

            sourceComponent: Item {
                implicitHeight: fullLabel.implicitHeight + Theme.paddingSmall

                Label {
                    id: fullLabel
                    objectName: "fullButton"
                    // Row's far end. Placed, not anchored.
                    x: parent.width - width
                    font.pixelSize: Theme.fontSizeSmall
                    color: Theme.highlightColor
                    textFormat: Text.PlainText
                    text: root.fullText

                    MouseArea {
                        anchors.fill: parent
                        onClicked: root.fullTextRequested()
                        onPressAndHold: root.menuRequested()
                    }
                }
            }
        }

        // Held by download limit: header here; rest asked for.
        Label {
            id: downloadLabel
            objectName: "downloadButton"
            readonly property bool shown: root.heldBack
            visible: downloadLabel.shown
            height: downloadLabel.shown ? implicitHeight + Theme.paddingSmall : 0
            x: Theme.paddingMedium
            y: root.below(bodyActions, downloadLabel.shown)
            width: root.contentWidth
            wrapMode: Text.Wrap
            font.pixelSize: Theme.fontSizeSmall
            color: Theme.highlightColor
            // Translated literals, by core's state.
            textFormat: Text.PlainText
            text: !downloadLabel.shown ? ""
                  : root.downloadState === "InProgress"
                  ? qsTr("Downloading…")
                  : root.downloadState === "Failure"
                    ? qsTr("⬇ Download failed, tap to try again")
                    : root.downloadState === "Undecipherable"
                      ? qsTr("Cannot be decrypted")
                      //: Fetches a message the auto-download limit held back.
                      : qsTr("⬇ Download") + (root.heldNote.length > 0
                                              ? " · " + root.heldNote : "")

            MouseArea {
                anchors.fill: parent
                enabled: root.canDownload
                onClicked: root.downloadRequested()
                onPressAndHold: root.menuRequested()
            }
        }

        // Time; own: progress. "Edited": changed later.
        Label {
            id: footerLabel
            objectName: "footerLabel"
            x: Theme.paddingMedium
            y: root.below(downloadLabel, true)
            width: root.contentWidth
            horizontalAlignment: Text.AlignRight
            font.pixelSize: Theme.fontSizeExtraSmall
            color: Theme.secondaryColor
            textFormat: Text.PlainText
            text: root.footerText
        }

        // Sound's length and Transcribe, left of the time.
        Loader {
            id: soundLine
            objectName: "soundLine"
            active: attachment.item !== null && attachment.item.sound !== null
            x: footerLabel.x
            y: footerLabel.y
            width: root.contentWidth - footerLabel.contentWidth - root.savedMarkWidth
                   - Theme.paddingMedium
            sourceComponent: SoundLine { sound: attachment.item ? attachment.item.sound : null }
        }

        // Before footer text, which is right-aligned in bubble.
        Image {
            objectName: "savedMark"
            visible: root.isSaved
            x: footerLabel.x + footerLabel.width - footerLabel.contentWidth
               - root.savedMarkWidth
            y: footerLabel.y + (footerLabel.height - height) / 2
            width: root.savedMarkSize
            height: root.savedMarkSize
            sourceSize.width: width
            sourceSize.height: height
            source: root.isSaved ? Icons.source(Qt.resolvedUrl("../art/menu/bookmark-on.svg"),
                                                Theme.secondaryColor) : ""
        }
    }

    // Chip per emoji, ours lit, off bubble's inside corner, mostly below edge so time stays
    // readable. Hand-laid: each reads widths before it. One clipped line: last of many can hide.
    Item {
        id: reactionRow
        objectName: "reactionRow"
        readonly property bool shown: !root.isInfo && root.reactionList.length > 0
        visible: reactionRow.shown
        // Inside bubble padding, corner nearest screen middle.
        x: root.isOutgoing ? bubble.x + Theme.paddingMedium
                           : bubble.x + bubble.width - width - Theme.paddingMedium
        y: bubble.height - root.chipOverlap
        // Never wider than bubble.
        width: Math.min(wantedWidth, root.contentWidth)
        // Chip-font line plus chip padding.
        height: reactionRow.shown ? chipLineMetric.height + 2 * Theme.paddingSmall : 0
        clip: true

        /// Emoji size on chip: a text line.
        readonly property real glyphSize: chipLineMetric.height

        /// Chip room in row: emoji, counts, gaps, padding.
        readonly property real wantedWidth: {
            var n = root.reactionList.length
            if (n === 0) {
                return 0
            }
            var counted = 0
            for (var i = 0; i < n; i++) {
                if (root.chipCount(root.reactionList[i]).length > 0) {
                    counted++
                }
            }
            return n * reactionRow.glyphSize + reactionMetric.implicitWidth
                   + counted * Theme.paddingSmall
                   + n * 2 * Theme.paddingMedium
                   + (n - 1) * Theme.paddingSmall
        }

        Repeater {
            id: reactionRepeater
            objectName: "reactionRepeater"
            model: root.reactionList

            Rectangle {
                objectName: "reactionChip"
                /// Reader's own reaction.
                readonly property bool mine: modelData.self === true
                /// Emoji, for tap to name.
                readonly property string emoji: modelData.emoji
                // After chips before it: repeater builds in order.
                x: {
                    var at = 0
                    for (var i = 0; i < index; i++) {
                        var earlier = reactionRepeater.itemAt(i)
                        if (earlier) {
                            at += earlier.width + Theme.paddingSmall
                        }
                    }
                    return at
                }
                width: chipEmoji.width
                       + (chipCountLabel.text.length > 0
                          ? Theme.paddingSmall + chipCountLabel.implicitWidth : 0)
                       + 2 * Theme.paddingMedium
                height: reactionRow.height
                radius: height / 2
                // Nearly solid: chip straddles bubble edge; translucent changes colour mid-way.
                color: mine ? Theme.rgba(Theme.highlightBackgroundColor, 0.9)
                            : Theme.rgba(Theme.highlightDimmerColor, 0.9)

                // Picture where shipped (Sailfish draws few emoji). Peer text unchecked; EmojiGlyph
                // draws non-emoji plain.
                EmojiGlyph {
                    id: chipEmoji
                    objectName: "chipEmoji"
                    x: Theme.paddingMedium
                    anchors.verticalCenter: parent.verticalCenter
                    size: reactionRow.glyphSize
                    emoji: modelData.emoji
                }

                Label {
                    id: chipCountLabel
                    objectName: "chipCount"
                    x: chipEmoji.x + chipEmoji.width + Theme.paddingSmall
                    anchors.verticalCenter: parent.verticalCenter
                    font.pixelSize: Theme.fontSizeSmall
                    color: Theme.primaryColor
                    textFormat: Text.PlainText
                    text: root.chipCount(modelData)
                }

                MouseArea {
                    anchors.fill: parent
                    onClicked: root.reactionRequested(emoji)
                    onPressAndHold: root.reactionsRequested()
                }
            }
        }
    }
}
