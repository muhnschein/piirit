import QtQuick 2.0
import Sailfish.Silica 1.0
import "../components"
import "../js/Emoji.js" as Emoji
import Piirit 1.0

/*
 * One conversation. Own ChatMessages: another open one can't reset its model.
 */
Page {
    id: page

    property int accountId
    property int chatId
    property string chatName
    /// Chat's own page: tap for this chat comes back to it (ChatListPage.openedChat).
    readonly property bool holdsChat: true
    /// Search-found message to open at. 0: newest.
    property int findMessageId: 0

    ChatMessages {
        id: messages
        objectName: "messages"
        account_id: page.accountId
        // Visible messages decide read.
        reading_history: !page.readerIsLooking
        in_front: page.inFront
        // Reader setting: strip tracking params from links.
        clean_links: Settings.cleanLinks === true
        // Outgoing media quality: video shrunk to this before send.
        media_quality: Settings.mediaQuality === 1 ? 1 : 0
        // Bar file, weighed against core's recommended size. None while editing.
        pending_file: page.editing ? "" : page.attachmentPath
        onError: {
            page.errorMessage = message
            page.editWaiting = false
            // Send refused (other errors leave it running): file stays on bar, not retried; voice
            // message discarded, else lingers on phone.
            if (!messages.sending) {
                if (page.sendCarries === "bar") {
                    page.sendWhenReady = false
                }
                page.dropVoice()
                var file = page.sendFile
                var text = page.sendText
                page.endSend()
                // Unsent words again, under an edit too.
                if (text.length > 0) {
                    messages.save_draft(page.editing ? page.stashedDraft : textField.text)
                }
                // Taken off bar meanwhile: nothing else knows of it.
                if (file !== page.attachmentPath) {
                    captures.discard(file)
                }
            }
        }
        // Sending means read: go to sent message.
        onSent: {
            // Only what this send took goes; typed or put on bar meanwhile stays.
            var carries = page.sendCarries
            var text = page.sendText
            var file = page.sendFile
            page.endSend()
            if (carries === "field") {
                page.dropSentText(text)
            }
            if (carries !== "") {
                // Core copied capture; library file stays.
                captures.discard(file)
                if (page.attachmentPath === file) {
                    page.attachmentPath = ""
                }
            }
            // Reply goes once model dropped its quote (send took it); begun mid-send on no-quote
            // send: stays.
            if (messages.quoted_message_id === 0) {
                page.replyBody = ""
                page.replyAuthor = ""
            }
            page.dropVoice()
            page.sendWhenReady = false
            listView.jumpToNewest()
        }
        // `sendWhenReady` waits on these.
        onAttachment_limit_changed: sharedSend.restart()
        onPreparing_changed: sharedSend.restart()
        onLoaded_changed: sharedSend.restart()
        // Edit is not a send: field restored after.
        onEdited: page.finishEdit(message_id)
        onGiven_back: {
            page.commitWord()
            var words = page.unsentWords()
            var rest = page.unsent(words, page.sendText)
            // Text a send has out stays first: only from there `onSent` takes it off.
            page.setUnsent(page.joined(rest !== words ? page.sendText : "",
                                       page.joined(text, rest)))
            page.storeDraft()
        }
        onDraft_more: {
            page.commitWord()
            var old = page.plain(text)
            var typed = !page.editing && textField.text.trim().length > 0
            var cursor = textField.cursorPosition
            var late = old
            if (page.unsentWords().trim().length === 0) {
                late = page.attachmentPath.length === 0 ? ""
                       : page.attachmentPath === page.leftFile ? page.besideCaption(old) : old
            }
            if (late.length > 0) {
                late = page.joined(page.lateDraft, late)
                // Changed twice: time starts anew.
                page.lateDraft = ""
                page.lateDraft = late
            }
            page.setUnsent(page.joined(page.unsentWords(), old))
            if (typed) {
                // Typing goes on where it was, not after the old words.
                textField.cursorPosition = cursor
            }
            page.storeDraft()
        }
        onArrived: listView.noteArrivals(count)
        // Shared text goes after what waits here unsent.
        onDraft_read: page.takeSharedText()
    }

    // Handed over as page is built, not on Active: one page of fifty, usually
    // prefetched, no long Qt-thread build. In `Component.onCompleted`: after
    // `reading_history` bound, else default `false` marks chat read early.
    /// Share that opened chat: file for bar, text for field (qml/share/ShareTarget.qml,
    /// ChatListPage.capture).
    property string sharedFile: ""
    property string sharedText: ""
    /// Said of a group just made: who, or that its picture, core refused.
    property string madeWithout: ""
    /// Shared file sent without send button (camera quick action "send at
    /// once"). Read at creation.
    property bool sendShared: false

    Component.onCompleted: {
        messages.chat_id = page.chatId
        // Shared file needs the bar, and goes on its own: what was left waits.
        if (page.sharedFile.length > 0) {
            page.attach(page.sharedFile)
            page.sendWhenReady = page.sendShared
        } else {
            page.takeLeft()
        }
    }

    /// Captures a share pushed off bar, back once it is free, last first: they are nowhere else.
    property var filesBelow: []
    onAttachmentPathChanged: {
        if (page.attachmentPath.length === 0 && page.filesBelow.length > 0) {
            var below = page.filesBelow
            var next = below.pop()
            page.filesBelow = below
            page.attachmentPath = next
        }
    }

    /// Share onto what is here: file on bar, text after unsent words (under an edit: those kept
    /// for after it).
    function addShared(file, text) {
        var held = page.attachmentPath
        if (file.length > 0 && held !== file && held !== page.sendFile
                && captures.holds(held)) {
            page.filesBelow = page.filesBelow.concat(held)
            page.sendWhenReady = false
            page.attachmentPath = file
        } else {
            page.attach(file)
        }
        if (text.length === 0) {
            return
        }
        page.commitWord()
        var seen = page.seenWords()
        var late = seen === page.unsentWords() ? "" : page.lateDraft
        page.setUnsent(page.joined(page.joined(seen, page.plain(text)), late))
    }

    /// Old draft put below words, or a file, about to be sent; not seen yet. Send leaves it.
    property string lateDraft: ""
    Timer {
        objectName: "lateDraftSeen"
        interval: 2000
        // From when it is all in sight, or alone what send takes; not under a finger already on it.
        running: page.lateDraft.length > 0 && page.inFront && !page.editing && textField.visible
                 && !attachBar.open
                 && !sendButton.pressed && (textField.implicitHeight <= textField.height
                                            || (page.attachmentPath.length === 0
                                                && page.seenWords().trim().length === 0))
        onTriggered: page.lateDraft = ""
    }

    /// As field gives text back: else `lateDraft` is not found in it.
    function plain(text) {
        return text.replace(/\r\n?|\u2028|\u2029/g, "\n").replace(/\u00a0/g, " ")
    }

    /// `unsentWords` without `lateDraft`; whole once words touch it.
    function seenWords() {
        var text = page.unsentWords()
        var late = page.lateDraft
        if (late.length > 0 && text === late) {
            return ""
        }
        return late.length > 0 && text.slice(-late.length - 1) === "\n" + late
               ? text.slice(0, -late.length - 1) : text
    }

    function takeSharedText() {
        if (page.sharedText.length > 0) {
            page.addShared("", page.sharedText)
            page.sharedText = ""
        }
    }

    /// Words not sent yet: field's, under an edit those kept for after it.
    function unsentWords() {
        return page.editing ? page.stashedDraft : textField.text
    }

    function setUnsent(text) {
        if (page.editing) {
            page.stashedDraft = text
            messages.save_draft(text)
        } else {
            page.fillField(text)
        }
    }

    function joined(first, then) {
        return first.trim().length === 0 ? then : then.trim().length === 0 ? first
                                                                          : first + "\n" + then
    }

    /// Shared file sent once size limit known, shrink done (else full size),
    /// rows in (else lands on replaced rows, missing till reopen). Cleared once
    /// sent, refused or taken over (other file, shrink stopped, reply/edit, send).
    property bool sendWhenReady: false
    /// What send under way took from page, for `onSent`: "field" (text, bar file), "bar" (shared
    /// file alone), "" (voice, location: neither).
    property string sendCarries: ""
    /// Field text and bar file that send took: field, bar stay usable meanwhile.
    property string sendText: ""
    property string sendFile: ""
    /// Message that send answers; 0 none.
    property int sendQuoted: 0

    // Noted before call: refusal's error, raised inside it, sees what was tried. No send began
    // (model's checks, video shrink started): nothing noted.
    function startSend(carries, send) {
        if (messages.sending) {
            return
        }
        page.sendCarries = carries
        page.sendText = carries === "field" ? page.seenWords() : ""
        page.sendFile = carries !== "" ? page.attachmentPath : ""
        page.sendQuoted = messages.quoted_message_id
        send()
        if (!messages.sending) {
            page.endSend()
        }
    }

    function endSend() {
        page.sendCarries = ""
        page.sendText = ""
        page.sendFile = ""
        page.sendQuoted = 0
    }

    // What stays of `now` once `text` went: words typed after it, else all of it ("Ok" sent,
    // "Okay" typed: kept).
    function unsent(now, text) {
        var after = now.substring(text.length)
        if (now === text) {
            return ""
        } else if (text.length > 0 && now.indexOf(text) === 0
                   && (/\s$/.test(text) || /^\s/.test(after))) {
            return after.replace(/^\s+/, "")
        }
        return now
    }

    // Draft stored now: else chat list shows sent message as draft.
    function dropSentText(text) {
        // Edit begun meanwhile: field is edit's, sent text waits under it.
        if (page.editing) {
            page.stashedDraft = page.unsent(page.stashedDraft, text)
            messages.save_draft(page.stashedDraft)
            return
        }
        page.commitWord()
        var rest = page.unsent(textField.text, text)
        if (rest !== textField.text) {
            page.fillField(rest)
        }
        page.storeDraft()
    }

    // One event turn after model moved: mid-change it can't take send.
    // File alone: field text is draft, not caption. Reply/edit begun: file waits.
    Timer {
        id: sharedSend
        interval: 0
        onTriggered: {
            if (!page.sendWhenReady || !messages.loaded || messages.preparing
                    || messages.sending || page.attachmentPath.length === 0) {
                return
            }
            if (page.editing || messages.quoted_message_id !== 0) {
                page.sendWhenReady = false
                return
            }
            page.errorMessage = ""
            page.startSend("bar", function () { messages.send_file("", page.attachmentPath) })
        }
    }

    /// Window's list of this profile, null none. Told when chat comes on screen and page goes:
    /// openers going around list (new chat, QR, share, quote) leave it unknown, arrivals notify.
    function windowList() {
        return typeof appWindow !== "undefined" && appWindow.chatList !== null
               && appWindow.chatList.accountId === page.accountId ? appWindow.chatList : null
    }

    // Swiped away, a running recording would be lost: × or send first, while they are there.
    readonly property bool pausesQuickActions: voiceBar.recording && inputRow.offered
    backNavigation: !page.pausesQuickActions
    readonly property bool needsQuiet: voiceBar.recording

    // List place held while away, restored to pixel.
    onStatusChanged: {
        var list = page.windowList()
        if (list && (page.status === PageStatus.Activating || page.status === PageStatus.Active)) {
            list.chatOnScreen(page.chatId)
        }
        if (page.status === PageStatus.Deactivating) {
            listView.rememberPlace()
            // Now: debounce may not have fired.
            page.commitWord()
            page.takeSharedText()
            page.storeDraft()
            // Else open on return.
            attachBar.close()
            // Deletes asked for go now, same reason as draft.
            listView.flushDeletes()
        } else if (page.status === PageStatus.Active) {
            listView.restorePlace()
            // Chat opened over this one may have added some.
            stickers.reload()
            if (page.newestWanted) {
                page.showNewest()
            }
            // Asked while away (media page): lands over restored place.
            page.revealIfAsked()
            page.attachInfo()
        }
    }

    /// Go to one message: search result, or media page's ask on return
    /// (ChatMediaPage.showInChat). Off screen: kept, lands over restored place.
    function showMessage(messageId) {
        page.findMessageId = messageId
        if (page.status === PageStatus.Active) {
            page.revealIfAsked()
        }
    }

    /// Go to newest message (notification tapped). Off screen: kept, as `showMessage`.
    property bool newestWanted: false
    function showNewest() {
        page.newestWanted = page.status !== PageStatus.Active
        if (!page.newestWanted) {
            listView.jumpToNewest()
        }
    }

    //: Shown when a reply's quoted message was tapped but is no longer there.
    readonly property string quoteMissingText: qsTr("Original message not found")

    /// Short notice, by itself gone.
    function say(message) {
        notice.text = message
        notice.show()
    }

    /// Ask model where message is, once rows in; answer in `onRevealed`.
    function revealIfAsked() {
        if (page.findMessageId !== 0 && messages.loaded) {
            messages.reveal(page.findMessageId)
        }
    }

    function storeDraft() {
        draftDebounce.stop()
        // Text a send has out is no draft: page may be gone by its answer (refused: model puts it
        // back). `sendText` is "" otherwise.
        messages.save_draft(page.unsent(page.unsentWords(), page.sendText))
    }

    // Not per keystroke: one core call per character.
    Timer {
        id: draftDebounce
        interval: 1000
        onTriggered: page.storeDraft()
    }

    /// Own message being edited; 0 none. Field mode: its text, bar says so, no
    /// "+", send sends change (as deltachat-android/ios).
    property int editingMessageId: 0
    /// Text as sent, for bar.
    property string editingBody: ""
    /// Unsent draft before edit, restored on send or cancel (reference clients
    /// discard it; deliberate).
    property string stashedDraft: ""
    readonly property bool editing: page.editingMessageId !== 0

    /// Word being typed is in keyboard, not in `text`: lost with a field change.
    function commitWord() {
        if (textField.activeFocus) {
            Qt.inputMethod.commit()
        }
    }

    /// `fillField` at work: new text is not typed.
    property bool filling: false

    /// Field takes text; typing goes on after it (new text alone leaves cursor before it).
    function fillField(text) {
        page.filling = true
        textField.text = text
        page.filling = false
        textField.cursorPosition = textField.text.length
    }

    function beginEdit(messageId, body) {
        page.commitWord()
        // Second Edit keeps first stash: field holds first message's text.
        if (!page.editing) {
            page.stashedDraft = textField.text
        }
        page.forgetSubmittedEdit()
        page.editingMessageId = messageId
        page.editingBody = body
        page.fillField(body)
        textField.forceActiveFocus()
    }

    function cancelEdit() {
        page.commitWord()
        page.forgetSubmittedEdit()
        page.editingMessageId = 0
        page.editingBody = ""
        page.fillField(page.stashedDraft)
        page.stashedDraft = ""
    }

    /// Edit core has out, of the edit in field: its message (0 none) and field as submitted.
    property int submittedEdit: 0
    property string submittedText: ""
    /// No second submit till answer. Any error ends it: refusal isn't told apart.
    property bool editWaiting: false

    function forgetSubmittedEdit() {
        page.submittedEdit = 0
        page.submittedText = ""
        page.editWaiting = false
    }

    /// Edit reached core: field as on cancel. Not if that edit was cancelled or left for another;
    /// changed since: goes on.
    function finishEdit(messageId) {
        if (messageId !== page.submittedEdit) {
            return
        }
        page.commitWord()
        if (textField.text === page.submittedText) {
            page.cancelEdit()
            return
        }
        page.editingBody = page.submittedText
        page.forgetSubmittedEdit()
    }

    // Search result: waits for model, not page. `reveal` steps back until
    // found message is loaded.
    Connections {
        target: messages
        onLoaded_changed: {
            if (messages.loaded && page.findMessageId !== 0) {
                messages.reveal(page.findMessageId)
            }
        }
        onRevealed: {
            if (row >= 0) {
                listView.foundMessageId = message_id
                // Held: page arriving, rows measuring; jump lands where measuring got.
                listView.holdAt(row)
                foundFlash.restart()
            }
            // Once: later reload mustn't pull reader back.
            page.findMessageId = 0
        }
        // Message playing was deleted, here or by its sender.
        onRows_changed: {
            var sounds = listView.sounds
            if (sounds && sounds.owner === listView && messages.row_of(sounds.messageId) < 0) {
                sounds.stop()
            }
        }
        // Page at a time; asks again on finish until nothing left.
        onHydrating_changed: if (!messages.hydrating) listView.askForRows()
        onQuote_missing: page.say(page.quoteMissingText)
        // Answer after reader left: not pushed over another page.
        onQuote_elsewhere: {
            if (page.status !== PageStatus.Active) {
                return
            }
            pageStack.push(Qt.resolvedUrl("ConversationPage.qml"), {
                accountId: page.accountId,
                chatId: chat_id,
                chatName: chat_name,
                findMessageId: message_id
            })
        }
    }

    InviteFollower {
        id: invites
        accountId: page.accountId
        chatId: page.chatId
        stack: pageStack
        ready: page.status === PageStatus.Active
        onFailed: page.errorMessage = message
    }

    // Flash, then gone.
    Timer {
        id: foundFlash
        interval: 4000
        onTriggered: listView.foundMessageId = 0
    }

    // Seen only if app in front, page on screen, view at newest, no drag (else
    // read receipt lies). `following`: `stickToBottom` stale during drag.
    /// Headless tests set it (can't change `Qt.application.state`).
    property bool inFront: Qt.application.state === Qt.ApplicationActive
                           && page.status === PageStatus.Active
    readonly property bool readerIsLooking: page.inFront && listView.following

    property string errorMessage: ""
    // Core going away is handled: no restart banner.
    readonly property string coreStatusMessage:
        core.status === "reconnecting"
        ? qsTr("Lost the connection to the Delta Chat core. Reconnecting…")
        : core.status === "stopped"
          ? qsTr("Lost the connection to the Delta Chat core. Restart Piirit.")
          : ""

    // Qt 5.6 handler syntax; see WelcomePage.qml.
    Connections {
        target: core
        // Model ignores other accounts'/chats' events.
        onCore_event: {
            messages.handle_event(context_id, kind, payload_json)
            pins.handle_event(context_id, kind, payload_json)
        }
        // Before core is up: nothing to load.
        onStatus_changed: {
            if (core.status === "ready") {
                messages.reload()
                pins.reload()
                stickers.reload()
            }
        }
        onCore_error: page.errorMessage = message
    }

    // Reply target for bar; id lives on model.
    property string replyBody: ""
    property string replyAuthor: ""

    function cancelReply() {
        messages.quoted_message_id = 0
        page.replyBody = ""
        page.replyAuthor = ""
    }

    // File next send carries, one per message (ChatMessages.send_file).
    property string attachmentPath: ""
    readonly property string attachmentName: page.displayName(page.attachmentPath)

    // Decoded as shim decodes sent path (picker URLs escape spaces, plain paths don't).
    // Undecodable escape: literal '%' in name.
    function displayName(path) {
        var name = path.substring(path.lastIndexOf('/') + 1)
        if (path.indexOf("file://") !== 0) {
            return name
        }
        try {
            return decodeURIComponent(name)
        } catch (error) {
            return name
        }
    }

    // Pickers report back, not send: file cancellable, caption can follow.
    function attach(path) {
        if (path && path.length > 0) {
            // Capture replaced before send goes nowhere.
            page.discardUnlessSending(page.attachmentPath)
            page.attachmentPath = path
            // Only shared file goes on its own.
            page.sendWhenReady = false
        }
    }

    // Photos and voice messages made here; page discards after.
    Captures {
        id: captures
        objectName: "captures"
    }

    // Cancel discards capture, leaves picked file.
    function dropAttachment() {
        page.discardUnlessSending(page.attachmentPath)
        page.attachmentPath = ""
    }

    // File a send has out stays till core answered: `onSent`, `onError` remove it.
    function discardUnlessSending(path) {
        if (path !== page.sendFile) {
            captures.discard(path)
        }
    }

    /// Voice message on way to core until answered; not via bar, so kept here.
    property string pendingVoice: ""

    function dropVoice() {
        captures.discard(page.pendingVoice)
        page.pendingVoice = ""
    }

    /// Reply and bar file outlive page in window, till chat is opened again or app closed (words:
    /// core's draft). What a send has out goes with it.
    function leaveRest() {
        if (typeof appWindow === "undefined") {
            return
        }
        var left = page.filesBelow.map(function (file) {
            return { file: file, caption: "", quoted: 0, body: "", author: "" }
        })
        var file = page.attachmentPath !== page.sendFile ? page.attachmentPath : ""
        var quoted = messages.quoted_message_id !== page.sendQuoted ? messages.quoted_message_id : 0
        // Left before draft came: caption is in there still.
        var caption = file === page.leftFile && page.unsentWords().trim().length === 0
                      ? page.leftCaption : page.unsent(page.seenWords(), page.sendText)
        if (file.length > 0 || quoted !== 0) {
            left.push({
                file: file,
                caption: caption,
                quoted: quoted,
                body: quoted !== 0 ? page.replyBody : "",
                author: quoted !== 0 ? page.replyAuthor : ""
            })
        }
        if (left.length > 0) {
            // Opened by a share, page did not take what waits here: kept for a later opening.
            var key = page.accountId + "/" + page.chatId
            appWindow.leftInChats[key] = (appWindow.leftInChats[key] || []).concat(left)
        }
    }

    /// File `takeLeft` put on bar, and what of chat's draft is its caption.
    property string leftFile: ""
    property string leftCaption: ""

    /// Rest of `draft`: below caption, all of it if changed since.
    function besideCaption(draft) {
        var caption = page.leftCaption
        if (caption.trim() === draft.trim()) {
            return ""
        }
        return caption.trim().length > 0 && draft.indexOf(caption + "\n") === 0
               ? draft.slice(caption.length + 1) : draft
    }

    function takeLeft() {
        var key = page.accountId + "/" + page.chatId
        var kept = typeof appWindow !== "undefined" ? appWindow.leftInChats[key] : undefined
        if (!kept || kept.length === 0) {
            return
        }
        var left = kept.pop()
        page.leftFile = left.file
        page.leftCaption = left.caption
        page.attachmentPath = left.file
        messages.quoted_message_id = left.quoted
        page.replyBody = left.body
        page.replyAuthor = left.author
        // Draft not at core yet came before file.
        if (left.file.length > 0) {
            page.lateDraft = page.besideCaption(page.unsentWords())
        }
    }

    // Unanswered voice message: discarded (nothing else knows of it), unless a send is in flight
    // (sweep in capture.rs handles that). Recoded video is model's to remove.
    Component.onDestruction: {
        if (!messages.sending) {
            page.dropVoice()
        }
        page.leaveRest()
        var list = page.windowList()
        if (list) {
            list.chatGone(page.chatId)
        }
    }

    // By URL like ChatPickerPage: only pickers name `Sailfish.Pickers`, only
    // capture page and scanner Camera; missing type costs one button.
    function pickWith(pageName) {
        var picker = pageStack.push(Qt.resolvedUrl(pageName))
        // Null when page failed to load: connecting would throw.
        if (picker) {
            picker.picked.connect(page.attach)
        }
    }

    HeaderBand {
        lastBottom: topRow.y + topRow.height
    }

    PinnedMessages {
        id: pins
        objectName: "pinned"
        account_id: page.accountId
        chat_id: page.chatId
    }

    /// Pin or unpin for everyone, asked first; "Saved messages" has nobody to ask for (as
    /// reference clients).
    function askPin(messageId, pinning) {
        if (messages.is_self_talk) {
            messages.pin_message(messageId, pinning)
            return
        }
        var dialog = pageStack.push(Qt.resolvedUrl("PinMessageDialog.qml"),
                                    { pinning: pinning })
        if (dialog) {
            dialog.accepted.connect(function() {
                messages.pin_message(messageId, pinning)
            })
        }
    }

    // Outside list (would scroll off). Not PageHeader: can't show other end's
    // chosen name as plain text.
    ConversationHeader {
        id: conversationHeader
        objectName: "conversationHeader"
        portrait: page.orientation === Orientation.Portrait
        title: page.chatName
        // Member count. None for one-to-one ("2") or before chat shape arrives
        // ("0 members" flicker). Request says so first.
        subtitle: messages.is_contact_request
                  ? page.requestSubtitle
                  : page.memberSubtitle
        // White once info page attached, as navigable PageHeader.
        interactive: page.canNavigateForward
        // Name goes swipe's way.
        onClicked: page.openInfo()
    }

    // Followed channel: core names its owner and reader only, no count to show.
    readonly property string memberSubtitle: messages.is_channel_reader
                                             //: Under the name of a channel the reader follows.
                                             ? qsTr("Channel")
                                             : messages.is_group && messages.member_count > 0
                                             //: Under a group's name, over its messages. %n is how many
                                             //: people are in the group.
                                             ? qsTr("%n member(s)", "", messages.member_count)
                                             : ""
    //: Under the name of a chat that is an unanswered contact request.
    readonly property string requestSubtitle: page.memberSubtitle.length > 0
                                              ? qsTr("Contact request") + " · " + page.memberSubtitle
                                              : qsTr("Contact request")

    /// Turn request down, asked first. One-to-one: block sender. Group: delete here (reference
    /// clients; whole group not blocked).
    function declineRequest() {
        var dialog = messages.is_group
                ? pageStack.push(Qt.resolvedUrl("DeleteGroupRequestDialog.qml"), {
                                     groupName: page.chatName
                                 })
                : pageStack.push(Qt.resolvedUrl("BlockContactDialog.qml"), {
                                     contactName: page.chatName,
                                     blocking: true
                                 })
        if (dialog) {
            dialog.accepted.connect(function() {
                if (messages.is_group) {
                    messages.delete_chat()
                } else {
                    messages.block_chat()
                }
            })
        }
    }

    // Blocked or deleted: nothing left here. Confirm pop may still run; Silica drops stack
    // ops mid-transition: finish it (as GroupPage's leave).
    Connections {
        target: messages
        onClosed: {
            if (pageStack.completeAnimation) {
                pageStack.completeAnimation()
            }
            // `pop(page)` goes down to `page`: no-op with it on top.
            pageStack.pop(pageStack.previousPage(page))
        }
    }

    /// Call this chat, or bring existing call to front. One call at a time (as
    /// reference clients).
    function placeCall(video) {
        if (typeof appWindow === "undefined") {
            return
        }
        if (!appWindow.placeCall(page.accountId, page.chatId, video === true)) {
            appWindow.showCall()
        }
    }

    /// Call row tapped: ringing call answered (may have rung unheard); else
    /// called back as made (video: camera on). As reference clients.
    function callFromRow(messageId, outgoing, callState, hasVideo) {
        if (typeof appWindow === "undefined") {
            return
        }
        if (!outgoing && callState === "Alerting") {
            appWindow.pickUpCall(page.accountId, page.chatId, messageId)
            return
        }
        if (messages.can_call) {
            page.placeCall(hasVideo)
        }
    }

    // Group or contact info, right; waits for chat kind. Attached (indicator,
    // swipe reach it); reattached each return, a pushed page takes it along.
    function attachInfo() {
        if (!messages.loaded || page.status !== PageStatus.Active) {
            return
        }
        if (pageStack.nextPage(page)) {
            return
        }
        pageStack.pushAttached(
            Qt.resolvedUrl(messages.is_group ? "GroupPage.qml" : "ContactPage.qml"), {
                accountId: page.accountId,
                chatId: page.chatId,
                chatName: page.chatName
            })
    }

    function openInfo() {
        if (pageStack.nextPage(page)) {
            pageStack.navigateForward()
        }
    }

    Connections {
        target: messages
        onLoaded_changed: page.attachInfo()
        // Name from list until core says; later renames via model.
        onChat_name_changed: {
            if (messages.chat_name.length > 0) {
                page.chatName = messages.chat_name
            }
        }
    }

    // Under name, over messages (would scroll off inside list). Pinned message and location
    // sharing share one row: list keeps the room.
    Item {
        id: topRow
        objectName: "topRow"
        anchors.top: conversationHeader.bottom
        width: parent.width
        height: Math.max(pinnedBar.height, sharingBar.height)

        PinnedBar {
            id: pinnedBar
            objectName: "pinnedBar"
            width: parent.width - (sharingBar.shown ? sharingBar.width : 0)
            count: pins.count
            position: pins.position
            text: pins.text
            // Lit as search hit, older rows filled on the way (`showMessage`); next tap: next
            // older.
            onClicked: {
                page.showMessage(pins.message_id)
                pins.show_next()
            }
        }

        SharingBar {
            id: sharingBar
            objectName: "sharingBar"
            compact: pinnedBar.shown
            rowWidth: parent.width
            sharing: messages.sharing_location
            until: messages.sharing_until
            stalled: typeof appWindow !== "undefined" && appWindow.locationStalled === true
            // Dialog has the stop.
            onClicked: page.pickLocation()
        }
    }

    ConversationList {
        loaded: messages.loaded
        id: listView
        objectName: "messageList"
        anchors {
            top: topRow.bottom
            left: parent.left
            right: parent.right
            bottom: banner.top
        }
        model: messages.rows
        channel: messages.is_channel
        // Model count: changes on arrival, not on view.
        messageCount: messages.count
        // Which rows are on screen, for model to fill.
        onHydrateRequested: messages.hydrate(first, last)
        // Saved copies are other people's words.
        showSender: messages.is_group || messages.is_self_talk
        // Last-read place, from core on open.
        unreadFrom: messages.unread_from
        markdownMode: Settings.markdownMode
        // Off: `.xdc` is a file. `=== true`: dconf undefined before read.
        appsEnabled: Settings.webxdcEnabled === true
        locationsEnabled: Settings.locationStreamingEnabled === true
        selfTalk: messages.is_self_talk
        accountId: page.accountId
        // What core takes an edit in: see model.
        canEdit: messages.can_send
        canPin: messages.can_send
        canDeleteForEveryone: messages.can_send
        canSend: messages.can_send
        canReact: messages.can_send || messages.is_channel_reader
        onPinRequested: page.askPin(messageId, pinned)
        placeholderText: qsTr("No messages yet")

        // Reaching newest marks what is there read. Out of sight (hold ran out): `reading_history`
        // does on return.
        onArrivedAtNewest: {
            if (Qt.application.state === Qt.ApplicationActive && page.status === PageStatus.Active) {
                messages.mark_seen_all()
            }
        }
        onReplyRequested: {
            messages.quoted_message_id = messageId
            page.replyBody = body
            page.replyAuthor = author
        }
        onEditRequested: page.beginEdit(messageId, body)
        onCopyRequested: {
            Clipboard.text = body
            page.say(qsTr("Copied to clipboard"))
        }
        onOpenRequested: page.openAttachment(fileUrl, fileName, viewType,
                                             previewWidth, messageId)
        onSaveRequested: attachmentSaver.keep(fileUrl, fileName)
        onStickerRequested: stickers.add(fileUrl)
        onFullTextRequested: pageStack.push(Qt.resolvedUrl("MessagePage.qml"), {
            accountId: page.accountId,
            chatId: page.chatId,
            messageId: messageId,
            senderName: author,
            markdownMode: Settings.markdownMode
        })
        onInviteRequested: {
            page.errorMessage = ""
            invites.ask(link)
        }
        onCardRequested: {
            page.errorMessage = ""
            invites.askCard(path, name)
        }
        onAppRequested: page.openApp(messageId)
        onCallRequested: page.callFromRow(messageId, outgoing, callState, hasVideo)
        onDownloadRequested: messages.download_full(messageId)
        // On/off is model's call (knows what reader sent); core takes whole list.
        onReactionRequested: messages.react(messageId, emoji)
        onReactionsRequested: pageStack.push(Qt.resolvedUrl("ReactionsPage.qml"), {
            accountId: page.accountId,
            messageId: messageId,
            channel: messages.is_channel
        })
        // Other emoji: page; id captured now (row may go).
        onReactionPickerRequested: {
            var reactingTo = messageId
            var mine = current
            var picker = pageStack.push(
                Qt.resolvedUrl("ReactionPickerPage.qml"),
                { current: mine, recent: Settings.recentReactions })
            if (picker) {
                picker.picked.connect(function(emoji) {
                    messages.react(reactingTo, emoji)
                    // Own reaction not offered again.
                    if (emoji !== mine) {
                        Settings.recentReactions = Emoji.remember(
                            Settings.recentReactions, emoji)
                    }
                })
            }
        }
        // Delete kind (this account or everybody) picked on menu's page.
        onDeleteRequested: {
            if (forEveryone) {
                messages.delete_message_for_all(messageId)
            } else {
                messages.delete_message(messageId)
            }
        }
        // Page pushes dialog; nothing deleted until accepted and wait done
        // (back edge deletes nothing).
        onDeleteChoiceRequested: {
            // Taken now: row may be gone by callback (as Forward).
            var doomed = messageId
            var chooser = pageStack.push(
                Qt.resolvedUrl("DeleteMessageDialog.qml"),
                { canDeleteForEveryone: canDeleteForEveryone })
            if (chooser) {
                chooser.picked.connect(function(forEveryone) {
                    listView.confirmDelete(doomed, forEveryone)
                })
            }
        }
        onResendRequested: messages.resend_message(messageId)
        // Original lit here as search hit (older rows fill as view gets there); another chat's
        // opens over this one, Back returns; gone: said so. As reference clients.
        onQuoteRequested: messages.show_quoted(quotedId)
        onLocationRequested: map.show(page.chatId, senderId, messageId)
        onSaveMessageRequested: messages.save_message(messageId)
        onUnsaveMessageRequested: messages.unsave_message(messageId)
        // Found as a quote's original is: other chat opens over this one; gone: said so.
        onOriginalRequested: messages.show_quoted(originalId)
        onInfoRequested: pageStack.push(Qt.resolvedUrl("MessageInfoPage.qml"), {
            accountId: page.accountId,
            messageId: messageId,
            channel: messages.is_channel
        })
        onForwardRequested: {
            // Message id captured here for picker's report.
            var travelling = messageId
            var picker = pageStack.push(
                Qt.resolvedUrl("ChatPickerPage.qml"),
                { accountId: page.accountId })
            if (picker) {
                picker.chatPicked.connect(function(chatId) {
                    messages.forward_to(travelling, chatId)
                })
            }
        }
    }

    // Only when scrolled from newest with arrivals below.
    JumpButton {
        id: jumpButton
        objectName: "jumpButton"
        visible: !listView.stickToBottom && listView.missedCount > 0
        count: listView.missedCount
        anchors {
            right: parent.right
            rightMargin: Theme.horizontalPageMargin
            bottom: banner.top
            bottomMargin: Theme.paddingMedium
        }
        onClicked: listView.jumpToNewest()
    }

    // Message landed above ones already read, out of sight.
    JumpButton {
        id: lateButton
        objectName: "lateButton"
        up: true
        visible: messages.late_from > 0
                 && messages.row_of(messages.late_from) < listView.firstShown
        anchors {
            right: jumpButton.right
            bottom: jumpButton.visible ? jumpButton.top : jumpButton.bottom
            bottomMargin: jumpButton.visible ? Theme.paddingMedium : 0
        }
        onClicked: {
            // As `jumpToNewest`: tap doesn't stop a flick.
            listView.cancelFlick()
            listView.held = false
            listView.holdAt(messages.row_of(messages.late_from))
        }
    }

    // Between list and field (translucent would show messages).
    Banner {
        id: banner
        objectName: "errorBanner"
        anchors {
            left: parent.left
            right: parent.right
            bottom: replyBar.top
        }
        // Core state outranks earlier failure: read now, don't wait for change.
        text: page.coreStatusMessage.length > 0 ? page.coreStatusMessage
              : page.errorMessage.length > 0 ? page.errorMessage : page.madeWithout
        // Reconnect ends when status says; stopped never does. `madeWithout` stays till tapped.
        timeout: page.coreStatusMessage.length > 0 || page.errorMessage.length === 0 ? 0 : 8
        onDismissed: {
            if (page.errorMessage.length > 0) {
                page.errorMessage = ""
            } else if (page.coreStatusMessage.length === 0) {
                page.madeWithout = ""
            }
        }
    }

    // Reply or edit bar, one for both (edit isn't a send); reply returns after.
    ReplyBar {
        id: replyBar
        objectName: "replyBar"
        anchors {
            left: parent.left
            right: parent.right
            bottom: attachmentBar.top
        }
        editing: page.editing
        author: page.editing ? "" : page.replyAuthor
        body: page.editing ? page.editingBody : page.replyBody
        onCancelled: {
            if (page.editing) {
                page.cancelEdit()
            } else {
                page.cancelReply()
            }
        }
    }

    // Directly above field: part of message being sent.
    AttachmentBar {
        id: attachmentBar
        objectName: "attachmentBar"
        anchors {
            left: parent.left
            right: parent.right
            bottom: inputRow.top
            bottomMargin: attachBar.push
        }
        // Hidden while editing (no file); file still here after.
        filePath: page.editing ? "" : page.attachmentPath
        fileName: page.attachmentName
        appsEnabled: Settings.webxdcEnabled === true
        // Video shrinks as picked; button stops shrink, keeps file; again drops it.
        preparing: messages.preparing
        progress: messages.preparing_progress
        // How much smaller.
        originalBytes: page.editing ? 0 : messages.original_bytes
        bytes: messages.attachment_bytes
        tooLarge: messages.attachment_large
        limitBytes: messages.attachment_limit
        onCancelled: page.dropAttachment()
        onOpenRequested: {
            if (viewType.length > 0) {
                page.openAttachment(attachmentSaver.urlOf(path), page.attachmentName,
                                    viewType, 0, 0)
            } else {
                // Reader's own file: no copy, unlike a received one.
                attachmentSaver.handOn(path)
            }
        }
        // Stopped video goes as is, even if set to send at once.
        onStopped: {
            page.sendWhenReady = false
            messages.cancel_preparing()
        }
    }

    // What happened where page has no state (clipboard).
    // Drawn over window: lifted above field, bars, error text, jump button.
    Notice {
        id: notice
        objectName: "notice"
        duration: Notice.Short
        verticalOffset: (jumpButton.visible ? jumpButton.y : banner.y) - page.height
    }

    /// File on bar still shrinking: holds send. Not while editing.
    readonly property bool videoPreparing: messages.preparing && !page.editing

    /// What send sends (`lateDraft` alone: once seen). Editing: text only.
    readonly property bool hasSomethingToSend:
        (page.editing ? textField.text : page.seenWords()).trim().length > 0
        // Word still being typed: send commits it.
        || textField.inputMethodComposing
        || (!page.editing && page.attachmentPath.length > 0)

    // Unanswered contact request: answer in field's place (can't send till accepted).
    RequestBar {
        id: requestBar
        objectName: "requestBar"
        anchors {
            left: parent.left
            right: parent.right
            bottom: parent.bottom
        }
        shown: messages.is_contact_request
        isGroup: messages.is_group
        chatName: page.chatName
        onAcceptClicked: messages.accept_chat()
        onDeclineClicked: page.declineRequest()
    }

    // Tap off input row takes keyboard down, as stock Messages. Tap still reaches what is there.
    InverseMouseArea {
        objectName: "keyboardDismiss"
        anchors.fill: inputRow
        enabled: textField.activeFocus && !attachBar.open
        onClickedOutside: textField.focus = false
    }

    // Before row: its ground lies under it.
    AttachBar {
        id: attachBar
        objectName: "attachBar"
        anchors.fill: parent
        base: requestBar.y - inputRow.anchors.bottomMargin - inputRow.foldedHeight
        rowTop: inputRow.y
        space: base - topRow.y - topRow.height
               - banner.height - replyBar.height - attachmentBar.height
        voiceAvailable: voiceBar.available
        appsAvailable: Settings.webxdcEnabled === true
        locationAvailable: Settings.locationStreamingEnabled === true
        // One send at a time: none to pick while one is out, or starts by itself meanwhile.
        stickersAvailable: stickers.count > 0 && !messages.sending && !page.sendWhenReady
        onPicked: {
            // Else keyboard comes back over what was picked.
            textField.focus = false
            page.startAttaching(name)
        }
    }

    Row {
        id: inputRow
        objectName: "inputRow"
        // Not `visible` in sizes: false under another page too.
        visible: offered
        anchors {
            left: parent.left
            right: parent.right
            // Field's own left inset; else send button hugs edge.
            rightMargin: Theme.horizontalPageMargin
            bottom: requestBar.top
            // Off screen edge: TextArea has no room under text, recording less.
            bottomMargin: inputRow.offered ? Theme.paddingLarge : 0
        }
        spacing: Theme.paddingSmall

        /// Field offered: not request (bar instead), not channel reader (only owner posts), not
        /// chat core sends nothing to (left group, keyless).
        readonly property bool offered: !messages.is_contact_request
                                        && !messages.is_channel_reader && !messages.read_only

        // Field plus lifted buttons: Row ignores child anchors. Hidden: none.
        height: !inputRow.offered ? 0
                : Math.max(fieldWindow.visible ? fieldWindow.height : 0,
                           voiceBar.visible ? voiceBar.height : 0,
                           sendButton.height + inputRow.buttonLift)
        /// With draft folded to its last line, under attach bar.
        readonly property real foldedHeight: !inputRow.offered ? 0
                : Math.max(fieldWindow.visible ? fieldWindow.lastLine : 0,
                           voiceBar.visible ? voiceBar.height : 0,
                           sendButton.height + inputRow.buttonLift)

        /// Buttons' lift over field. None: Silica field keeps descender room;
        /// padding lift made them float.
        readonly property real buttonLift: 0

        // Recording, in field's place.
        VoiceBar {
            id: voiceBar
            objectName: "voiceBar"
            width: parent.width - sendButton.width
            anchors.verticalCenter: sendButton.verticalCenter
            // Stops at core's recommended size (over an hour of speech), at
            // media-quality bit rate.
            limitBytes: messages.attachment_limit
            mediaQuality: Settings.mediaQuality === 1 ? 1 : 0
            callBusy: typeof appWindow !== "undefined" && appWindow.callBusy === true
            onRecorded: {
                page.errorMessage = ""
                page.pendingVoice = path
                page.startSend("", function () { messages.send_voice(path) })
            }
            onRefused: appWindow.sayNoSound()
            onFailed: page.errorMessage = message
        }

        // Both hidden while recording (Row lays out visible only). Multi-line:
        // return inserts newline; send is the button.
        // Long draft folds to its last line under attach bar; field itself keeps size and place.
        Item {
            id: fieldWindow
            objectName: "fieldWindow"
            readonly property bool scrolls: textField.implicitHeight > textField.height
            /// Room under text in Silica's field, less once it scrolls.
            readonly property real underText:
                Theme.paddingSmall + (scrolls ? Theme.paddingSmall : Theme.paddingMedium)
            readonly property real lastLine:
                Math.min(textField.height, oneLine.implicitHeight + underText)
            visible: !voiceBar.recording
            // Visible buttons only; "+" hides on edit.
            width: parent.width - (attachButton.visible ? attachButton.width : 0)
                   - sendButton.width
            height: textField.height - (textField.height - lastLine) * attachBar.shown
            // Row bottom: Row lays from top, field would rise with buttons.
            anchors.bottom: parent.bottom
            clip: attachBar.shown > 0

            Label {
                id: oneLine
                visible: false
                font: textField.font
                text: " "
            }

            // Scrolled field may show other lines at its foot: draft's end instead, laid out as in
            // it. Swapped at once: faded, both would show.
            Label {
                objectName: "draftEnd"
                visible: fieldWindow.scrolls && attachBar.shown > 0
                opacity: textField.opacity
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * x - Theme.paddingSmall
                anchors { bottom: parent.bottom; bottomMargin: fieldWindow.underText }
                font: textField.font
                color: textField.activeFocus ? Theme.highlightColor : Theme.primaryColor
                wrapMode: Text.Wrap
                textFormat: Text.PlainText
                text: visible ? textField.text : ""
            }

            TextArea {
                id: textField
                objectName: "messageField"
                width: parent.width
                anchors.bottom: parent.bottom
                opacity: 1 - (1 - Theme.opacityHigh) * attachBar.shown
                // `draftEnd` stands for its text; underline stays.
                color: Theme.rgba(activeFocus ? Theme.highlightColor : Theme.primaryColor,
                                  fieldWindow.scrolls && attachBar.shown > 0 ? 0 : 1)
                // Its place is not in the folded line.
                cursorColor: attachBar.shown > 0 ? "transparent" : Theme.primaryColor
                //: Message field placeholder. Also the prompt for the caption
                //: on a message that is carrying a file.
                placeholderText: page.attachmentPath.length > 0
                                 ? qsTr("Caption") : qsTr("Message")
                // Label as placeholder.
                labelVisible: false
                // Keyboard stays up over a tap on send; `keyboardDismiss` for the rest.
                focusOutBehavior: FocusBehavior.KeepFocus
                // Grows to a third of screen, then scrolls.
                height: Math.min(implicitHeight, page.height / 3)
                // Kept in core across restarts; chat list shows it.
                onTextChanged: {
                    draftDebounce.restart()
                    // Typing goes on: show it.
                    if (attachBar.open && !page.filling) {
                        attachBar.close()
                    }
                }
                onInputMethodComposingChanged: if (inputMethodComposing) attachBar.close()
            }
        }

        // Buttons at row bottom, beside draft's last line.
        IconButton {
            id: attachButton
            objectName: "attachButton"
            // Not while editing.
            visible: !voiceBar.recording && !page.editing
            anchors.bottom: parent.bottom
            anchors.bottomMargin: inputRow.buttonLift
            icon.source: "image://theme/icon-m-add"
            // Closes while open.
            icon.rotation: 45 * attachBar.shown
            highlighted: attachFinger.pressed
            // Nothing to send to, or editing began.
            onVisibleChanged: if (!visible) attachBar.close()

            AttachFinger {
                id: attachFinger
                objectName: "attachFinger"
                anchors.fill: parent
                bar: attachBar
                // Word being typed first: its next letter closes bar, as it starts a new one.
                onPressed: page.commitWord()
            }
        }

        IconButton {
            id: sendButton
            objectName: "sendButton"
            anchors.bottom: parent.bottom
            anchors.bottomMargin: inputRow.buttonLift
            // As when disabled; that one is already.
            opacity: enabled ? 1 - (1 - Theme.opacityLow) * attachBar.shown : 1
            // Hidden, not greyed, while sending (keeps row shape). Editing: tick.
            icon.source: messages.sending ? ""
                         : page.editing ? "image://theme/icon-m-accept"
                                        : "image://theme/icon-m-send"
            // File alone is a message; blank is not. Recording: stops and sends.
            // No double send (large video copy lets second tap through).
            // Shrinking video: waits for ready + reader, unless `sendWhenReady`.
            enabled: !messages.sending && !page.editWaiting
                     && (!page.videoPreparing || voiceBar.recording)
                     && (page.hasSomethingToSend || voiceBar.recording)
            onClicked: page.sendCurrentText()

            BusyIndicator {
                objectName: "sendBusy"
                anchors.centerIn: parent
                size: BusyIndicatorSize.Small
                running: messages.sending
            }
        }
    }

    // Over row: slide may start there too; tap only closes.
    AttachFinger {
        objectName: "barFinger"
        y: attachBar.block
        width: parent.width
        height: parent.height - y
        enabled: attachBar.open
        bar: attachBar
    }

    function startAttaching(name) {
        if (name === "sticker") {
            page.pickSticker()
        } else if (name === "app") {
            // `.xdc` sent as file; core makes it an app.
            page.pickApp()
        } else if (name === "contact") {
            page.pickContact()
        } else if (name === "location") {
            page.pickLocation()
        } else if (name === "camera") {
            page.pickWith("CapturePage.qml")
        } else if (name === "library") {
            page.pickWith("AttachLibraryPage.qml")
        } else if (name === "voice") {
            voiceBar.start()
        }
    }

    // Pictures and videos shown here (system handover failed to play them), swiped through
    // chat's whole gallery. Stickers aren't in it: alone. Rest handed on ("cannot show" page is
    // worse). Copy is on row menu.
    function openAttachment(fileUrl, fileName, viewType, previewWidth, messageId) {
        if (viewType === "Image" || viewType === "Gif" || viewType === "Video") {
            pageStack.push(Qt.resolvedUrl("GalleryPage.qml"), {
                accountId: page.accountId,
                // File not sent yet: shown alone, chat's others not read.
                chatId: messageId > 0 ? page.chatId : 0,
                messageId: messageId > 0 ? messageId : 0,
                fileUrl: fileUrl,
                fileName: fileName,
                viewType: viewType,
                // Row's drawn width, if from a row.
                previewWidth: previewWidth > 0 ? previewWidth : 0
            })
        } else if (viewType === "Sticker") {
            pageStack.push(Qt.resolvedUrl("PicturePage.qml"), {
                fileUrl: fileUrl,
                fileName: fileName,
                viewType: viewType,
                previewWidth: previewWidth > 0 ? previewWidth : 0,
                stickers: stickers
            })
        } else {
            attachmentSaver.open(fileUrl, fileName)
        }
    }

    // Copy to Piirit's Downloads folder; no setting (tuuli has none). See
    // AttachmentSaver.
    AttachmentSaver {
        id: attachmentSaver
        objectName: "attachmentSaver"
        onSaved: page.say(attachmentSaver.savedText)
        onError: page.errorMessage = message
    }

    // Place once, or live for a while; dialog says which on accept.
    function pickLocation() {
        var dialog = pageStack.push(Qt.resolvedUrl("LocationShareDialog.qml"),
                                    { sharing: messages.sharing_location })
        if (dialog) {
            dialog.locationPicked.connect(function (latitude, longitude) {
                page.errorMessage = ""
                page.startSend("", function () { messages.send_location(latitude, longitude) })
            })
            dialog.sharingPicked.connect(function (seconds) {
                messages.share_location(seconds)
            })
        }
    }

    // Chat's map, on row's point or its sender.
    MapOpener {
        id: map
        objectName: "map"
        account_id: page.accountId
        chatName: page.chatName
        onError: page.errorMessage = message
    }

    // App store reports saved file. By URL (`Sailfish.WebView`): missing type
    // costs this button. Apps-on checked by attach bar/row.
    function pickApp() {
        core.prepare_web_engine()
        var store = pageStack.push(Qt.resolvedUrl("WebxdcStorePage.qml"),
                                   { accountId: page.accountId })
        if (store) {
            store.picked.connect(page.attach)
        }
    }

    // Contact's vCard lands on bar like any picked file.
    function pickContact() {
        var picker = pageStack.push(Qt.resolvedUrl("AttachContactPage.qml"),
                                    { accountId: page.accountId })
        if (picker) {
            picker.picked.connect(page.attach)
        }
    }

    StickerCollection {
        id: stickers
        objectName: "stickers"
        account_id: page.accountId
        //: Said once a sticker is in the reader's collection.
        onAdded: page.say(qsTr("Saved"))
        onError: page.errorMessage = message
    }

    function pickSticker() {
        var picker = pageStack.push(Qt.resolvedUrl("StickersPage.qml"), { stickers: stickers })
        if (picker) {
            picker.picked.connect(function (path) {
                page.errorMessage = ""
                page.startSend("", function () { messages.send_sticker(path) })
                // After place is restored: sent one in sight.
                page.showNewest()
            })
        }
    }

    // Webxdc app. Pushed by URL (`Sailfish.WebView`) with message, not file:
    // core knows app files by message.
    function openApp(messageId) {
        core.prepare_web_engine()
        pageStack.push(Qt.resolvedUrl("WebxdcPage.qml"), {
            accountId: page.accountId,
            messageId: messageId
        })
    }

    function sendCurrentText() {
        // Model and button refuse too; third check: double send can't be undone.
        if (messages.sending) {
            return
        }
        // Recording under way: that is sent.
        if (voiceBar.recording) {
            voiceBar.send()
            return
        }
        // Shrinking video: button and keyboard wait.
        if (page.videoPreparing) {
            return
        }
        page.commitWord()
        // Editing: change to core, field restored after; no reply or file.
        if (page.editing) {
            var changed = textField.text.trim()
            if (changed.length > 0 && !page.editWaiting) {
                page.errorMessage = ""
                page.submittedEdit = page.editingMessageId
                page.submittedText = textField.text
                page.editWaiting = true
                messages.edit_message(page.editingMessageId, changed)
            }
            return
        }
        // Bars cleared in `onSent`, else lost on failed send. Blank: no message.
        var text = page.seenWords().trim()
        // Reader sends it, with whatever they typed.
        page.sendWhenReady = false
        if (page.attachmentPath.length > 0) {
            page.errorMessage = ""
            page.startSend("field", function () { messages.send_file(text, page.attachmentPath) })
        } else if (text.length > 0) {
            page.errorMessage = ""
            page.startSend("field", function () { messages.send(text) })
        }
    }
}
