import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Format.js" as AppFormat
import "../js/Speech.js" as Speech

/*
 * One chat's messages; own component as ConversationPage won't load headless.
 * Follows arrivals only at bottom, never pulling reader from history.
 */
SilicaListView {
    id: root

    // Groups show sender; one-to-one chats do not.
    property bool showSender: false

    /// Message under the "new messages" line; 0 none. Read from core on open,
    /// never moved (`ChatMessages.unread_from`).
    property int unreadFrom: 0
    property string placeholderText
    /// 0 Markdown, else as written; bound from setting.
    property int markdownMode: 1
    /// Own messages editable: chat writable. Row adds core's per-message check.
    property bool canEdit: false
    /// Messages pinnable: chat writable (as reference clients). Row adds core's
    /// per-message check.
    property bool canPin: false
    /// Own messages deletable for everyone: chat writable (core refuses unencrypted).
    property bool canDeleteForEveryone: false
    /// Chat takes messages: reply, send again offered.
    property bool canSend: false
    /// Reactions offered: chat takes messages, or joined channel (core takes readers' five).
    property bool canReact: false
    /// Webxdc apps on; off draws `.xdc` as file. Bound from setting.
    property bool appsEnabled: false
    /// Location on; off, location rows open no map. Bound from setting.
    property bool locationsEnabled: false
    /// Saved Messages: nothing saved from here; copies lead to originals.
    property bool selfTalk: false
    /// Chat's profile, for voice transcripts.
    property int accountId: 0
    /// App's `SoundPlayer`; null (tests, loaded alone): nothing plays.
    property QtObject sounds: typeof appWindow !== "undefined" ? appWindow.sounds : null
    Component.onDestruction: if (root.sounds) root.sounds.release(root)
    /// App-wide `Transcriber`; null (tests, loaded alone): no transcripts.
    property QtObject transcriber: typeof appWindow !== "undefined" ? appWindow.transcriber : null
    /// See AttachmentPreview.
    property Component transcriptMaker: null

    property bool stickToBottom: true

    /// View moved: rows want filling (model fills only rows looked at). Component knows no core.
    signal hydrateRequested(int first, int last)

    /// Topmost row on screen, as of last ask.
    property int firstShown: 0

    /// Fill on-screen rows. Walks view (`indexAt` misses gaps); debounced, else flicks ask
    /// per frame.
    function askForRows() {
        var first = -1
        var last = -1
        for (var y = 1; y < root.height; y += Theme.paddingLarge) {
            var index = root.indexAt(root.width / 2, root.contentY + y)
            if (index >= 0) {
                if (first < 0) {
                    first = index
                }
                last = index
            }
        }
        if (first >= 0) {
            root.firstShown = first
            root.hydrateRequested(first, last)
        }
    }

    // Short enough for one-step scroll-to-top, long enough to merge flick frames.
    Timer {
        id: fillRows
        interval: 60
        onTriggered: root.askForRows()
    }

    /// Ask for rows soon unless queued. Not restarted: per-frame restart never fires mid-flick.
    function askSoon() {
        if (!fillRows.running) {
            fillRows.start()
        }
    }

    // Bound by page: `count` lags layout.
    property int messageCount: 0
    // Arrivals since scroll-away, from model (`messageCount` moves on deletes too).
    property int missedCount: 0

    /// Messages from others just added.
    function noteArrivals(count) {
        if (!root.following) {
            root.missedCount += count
        }
    }

    // Raised only, so component loads without core.
    signal replyRequested(int messageId, string body, string author)
    /// Text travels: row may be gone by answer.
    signal editRequested(int messageId, string body)
    signal copyRequested(string body)
    /// Wait over: delete now, own devices or everyone's.
    signal deleteRequested(int messageId, bool forEveryone)
    /// Delete asked, kind unchosen (pages/DeleteMessageDialog.qml). Flag travels: row may go.
    signal deleteChoiceRequested(int messageId, bool canDeleteForEveryone)
    signal resendRequested(int messageId)
    signal forwardRequested(int messageId)
    /// Copy into Saved Messages.
    signal saveMessageRequested(int messageId)
    /// Delete the copy in Saved Messages.
    signal unsaveMessageRequested(int messageId)
    /// Saved copy's original, in its own chat.
    signal originalRequested(int originalId)
    /// Message's times, readers: page.
    signal infoRequested(int messageId)
    /// `pinned`: state asked for. For everyone in chat; page asks first.
    signal pinRequested(int messageId, bool pinned)
    /// Attachment tapped; page opens it. Message id: gallery swipes from it.
    signal openRequested(url fileUrl, string fileName, string viewType,
                         real previewWidth, int messageId)
    /// Page picks where; copy keeps sender's file name.
    signal saveRequested(url fileUrl, string fileName)
    /// Sticker for reader's collection.
    signal stickerRequested(url fileUrl)
    /// Author travels: row may be gone by build.
    signal fullTextRequested(int messageId, string author)
    /// Invite link tapped; page asks, follows.
    signal inviteRequested(string link)
    /// Contact card tapped; page asks, opens chat.
    signal cardRequested(string path, string name)
    /// Rest of a message held back by the download limit.
    signal downloadRequested(int messageId)
    /// Webxdc app tapped; page runs it.
    signal appRequested(int messageId)
    /// State lets page tell ringing from callback-able.
    signal callRequested(int messageId, bool outgoing, string callState, bool hasVideo)
    /// Model decides add or remove.
    signal reactionRequested(int messageId, string emoji)
    /// Who reacted: page.
    signal reactionsRequested(int messageId)
    /// Non-quick emoji: picker page. `current`: own reaction, "" none.
    signal reactionPickerRequested(int messageId, string current)
    /// Quote tapped. `quotedId` 0: core has no original (deleted, never here).
    signal quoteRequested(int quotedId)
    /// Row's location tapped: map on its point, or on sender.
    signal locationRequested(int messageId, int senderId)

    /// Delete wait, ms; tests lower it.
    property alias pendingDelay: doomedMessages.delay

    /// Send waiting deletes now; page calls on exit.
    function flushDeletes() {
        doomedMessages.flush()
    }

    /// Message waits to go? For tests.
    function pendingFor(messageId) {
        return doomedMessages.pending(messageId)
    }

    /// Kind picked: wait starts; row shows countdown off `doomed` (menu's row may be
    /// rebuilt under dialog).
    function confirmDelete(messageId, forEveryone) {
        doomedMessages.ask(messageId, forEveryone === true)
    }

    /// Messages in the undo window. Not Silica's `remorseAction`: it lives on the row,
    /// which deletes destroy (a run lost all but first). See PendingRemoval.
    PendingRemoval {
        id: doomedMessages
        // `tag` true: delete for everyone.
        onRemove: root.deleteRequested(id, tag === true)
    }

    /// Channel, own or joined.
    property bool channel: false

    /// "+" opens pages/ReactionPickerPage.qml. Tapping another's chip answers in kind.
    /// Channel: core's `ALLOWED_REACTIONS` (src/reaction/broadcast_reactions.rs), spelled
    /// exactly; it refuses any other ("Reaction not allowed"), so no "+".
    readonly property var quickReactions: root.channel
        ? ["👍", "👎", "❤️", "😂", "🙁"]
        : ["👍", "❤️", "😂", "😮", "😢", "🙏"]

    /// Back to newest message, following again.
    function jumpToNewest() {
        // Button over list: tap doesn't stop a flick; left running, `held` stays true, no scroll.
        root.cancelFlick()
        root.held = false
        // Else picture-return hold undoes jump.
        root.releaseRow()
        root.stickToBottom = true
        root.missedCount = 0
        toEnd.restart()
        // Last: tap misses an open menu, which would block jump.
        root.closeOpenMenu()
    }

    // Delegates overdraw unless clipped; below is translucent.
    clip: true

    // Deferred: new model filled but unmeasured; end known next pass.
    Timer {
        id: toEnd
        interval: 0
        // Rechecked: reader may scroll away meanwhile.
        onTriggered: {
            if (root.following && !root.menuOpen) {
                root.positionViewAtEnd()
                root.reachedEnd = true
            }
        }
    }

    // View resized (keyboard, bars, growing field): Flickable keeps its top, so newest would slide
    // under the edge. Same frame, so they move with what pushes them; again once measured.
    onHeightChanged: {
        if (root.following && !root.menuOpen) {
            if (root.reachedEnd) {
                root.positionViewAtEnd()
            }
            toEnd.restart()
        }
    }

    /// View ever put at newest; before, far view means chat still opening.
    property bool reachedEnd: false

    // Drag/flick in progress. Not `moving`: tests can't set it.
    property bool held: false

    // Off while held: in-view measuring grows `contentHeight`; following would haul back.
    readonly property bool following: root.stickToBottom && !root.held

    /// Row with open context menu, or null. Long press is no drag, so scroll logic is told;
    /// Silica scrolls to fit menu, so view left alone meanwhile. Typed Item: destroyed row clears.
    property Item openMenuRow: null
    readonly property bool menuOpen: root.openMenuRow !== null

    /// Releases held row, as a drag would.
    function menuOpened(row) {
        root.releaseRow()
        // Before menu's room counts as content below.
        root.followIfAtNewest()
        root.openMenuRow = row
        root.menuRowTop = row.y - root.contentY
    }
    /// Where row stood on screen before its menu opened.
    property real menuRowTop: 0

    // Room for a grown menu to push rows up in a chat too short to scroll, or at its end.
    bottomMargin: root.openMenuRow !== null && root.openMenuRow.menuStretched ? root.height : 0

    /// Close open menu. Cleared first: late close answers nothing.
    function closeOpenMenu() {
        var row = root.openMenuRow
        if (!row) {
            return
        }
        root.openMenuRow = null
        row.closeMenu()
    }

    /// Row's context menu closed.
    function menuClosed(row) {
        // Opening row only: second menu closes first, order unfixed.
        if (root.openMenuRow !== row) {
            return
        }
        root.openMenuRow = null
        // Row shrinks as menu folds; following view returns to end.
        if (root.following) {
            toEnd.restart()
        }
    }

    // Grabbing list releases held row.
    onMovementStarted: {
        root.held = true
        root.releaseRow()
    }

    // Arrival moves `count`, measuring `contentHeight`: separate steps.
    onMessageCountChanged: if (root.following && !root.menuOpen) toEnd.restart()
    onContentHeightChanged: {
        // Menu unfolding grows content; hold and follow wait for close.
        if (root.menuOpen) {
            root.askSoon()
            return
        }
        // Held row first: height change is what moves reader off it.
        if (root.pendingRow >= 0) {
            root.putBack()
        } else if (root.following) {
            toEnd.restart()
        }
        // Opening may not move contentY; ask for first screen anyway.
        root.askSoon()
    }

    // Prior contentY, to tell a move from content growth.
    property real lastContentY: 0

    onContentYChanged: {
        var movedUp = root.contentY < root.lastContentY
        root.lastContentY = root.contentY
        // Page away: any move is list losing place; restore before return.
        if (root.away) {
            if (!root.restoring) {
                awayRestore.start()
            }
            return
        }
        // Placeholders share a height, so scrolling never grows `contentHeight`: ask here.
        root.askSoon()
        // Untouched move up, far from newest: system scroll-to-top; stop following. Excluded:
        // drag/flick (`held`), own jump (`pendingRow`), chat opening (`reachedEnd`), Silica
        // menu-fit scroll. Only up: view moves down alone (picture decode, end clamp); treating
        // that as leaving showed a tall end picture from its top.
        if (movedUp && root.reachedEnd && root.stickToBottom && !root.held
                && !root.restoring && root.pendingRow < 0 && !root.nearBottom
                && !root.menuOpen) {
            root.stickToBottom = false
        }
        if (!root.stickToBottom && root.nearBottom) {
            atRest.restart()
        }
    }

    // View came to rest near newest, not by drag (Silica's quick-scroll arrow animates `contentY`).
    Timer {
        id: atRest
        interval: 100
        onTriggered: root.followIfAtNewest()
    }

    /// Reader is at newest, however they got there: follow, as after a drag.
    function followIfAtNewest() {
        if (root.nearBottom && !root.held && !root.away && !root.menuOpen
                && root.pendingRow < 0) {
            root.stickToBottom = true
            root.missedCount = 0
        }
    }

    /// Search-target message, flashed once; 0 none.
    property int foundMessageId: 0

    /// Centre row and stay. `stickToBottom` off first, else arrivals drag view back.
    function jumpToRow(index) {
        if (index < 0) {
            return
        }
        root.stickToBottom = false
        root.positionViewAtIndex(index, ListView.Center)
    }

    /// Hold view on row while rows settle: one `positionViewAtIndex` is right only at final
    /// heights, so reapplied on each content change until reader takes over.
    function holdAt(index) {
        root.hold(index, false, 0)
    }

    /// Hold row top `offset` below view top, not centred: centring jumped on swipe-back.
    function holdPlace(index, offset) {
        root.hold(index, true, offset)
    }

    function hold(index, placed, offset) {
        if (index < 0) {
            return
        }
        root.stickToBottom = false
        root.pendingRow = index
        root.pendingPlaced = placed
        root.pendingOffset = offset
        root.putBack()
        holdDeadline.restart()
    }

    /// Release held row: reader took over or view settled.
    function releaseRow() {
        holdDeadline.stop()
        root.away = false
        root.pendingRow = -1
    }

    /// Held row; -1 none.
    property int pendingRow: -1
    /// `pendingPlaced`: top `pendingOffset` below view top; else centre.
    property bool pendingPlaced: false
    property real pendingOffset: 0
    /// True in `putBack`, so own move doesn't retrigger.
    property bool restoring: false

    function putBack() {
        // Not under open menu: hold would drag it off screen.
        if (root.restoring || root.menuOpen || root.pendingRow < 0) {
            return
        }
        root.restoring = true
        if (root.pendingPlaced) {
            root.placeRow(root.pendingRow, root.pendingOffset)
        } else {
            // Row 0: nothing above to centre against.
            root.positionViewAtIndex(
                root.pendingRow,
                root.pendingRow === 0 ? ListView.Beginning : ListView.Center)
        }
        root.restoring = false
    }

    /// Put row `index` top `offset` below view top; no move if already there
    /// (`positionViewAtIndex` can't promise that).
    function placeRow(index, offset) {
        var item = root.itemOf(index)
        if (!item) {
            root.positionViewAtIndex(index, ListView.Beginning)
            item = root.itemOf(index)
        }
        if (item) {
            root.contentY = root.withinContent(item.y - offset)
        }
    }

    /// On-screen item of row `index`; walked as `askForRows`.
    function itemOf(index) {
        for (var y = 0; y < root.height; y += Theme.paddingLarge) {
            if (root.indexAt(root.width / 2, root.contentY + y) === index) {
                return root.itemAt(root.width / 2, root.contentY + y)
            }
        }
        return undefined
    }

    /// `y` clamped to content ends.
    function withinContent(y) {
        var top = root.originY
        var bottom = Math.max(top, root.contentHeight + root.originY - root.height)
        return Math.min(Math.max(y, top), bottom)
    }

    // Hold ends on takeover or this deadline; shorter ones expired between passes.
    Timer {
        id: holdDeadline
        interval: 6000
        onTriggered: {
            root.releaseRow()
            root.followIfAtNewest()
        }
    }

    /// Place before a page covers this: row + top offset, for pixel-exact return. Reload or
    /// removed row can still lose it.
    property int rememberedRow: -1
    property real rememberedOffset: 0
    property bool rememberedFollowing: false
    /// Page away: row held, no deadline.
    property bool away: false

    // Away restore after handler returns: `positionViewAtIndex` from inside `contentYChanged`
    // drops view's rows without building new ones (blank list, held row never found).
    Timer {
        id: awayRestore
        interval: 0
        onTriggered: {
            if (!root.away) {
                return
            }
            if (root.pendingRow >= 0) {
                root.putBack()
            } else if (root.stickToBottom) {
                root.restoring = true
                root.positionViewAtEnd()
                root.restoring = false
            }
        }
    }

    function rememberPlace() {
        root.rememberedFollowing = root.stickToBottom
        root.rememberedRow = -1
        root.rememberedOffset = 0
        // Moved by open menu, which puts back as it folds.
        if (root.menuOpen) {
            root.rememberedRow = root.indexAt(root.width / 2, root.openMenuRow.y)
            root.rememberedOffset = root.menuRowTop
        }
        // First row at/below mid-view; walked (one `indexAt` misses gaps).
        for (var y = root.height / 2; y < root.height && root.rememberedRow < 0;
             y += Theme.paddingLarge) {
            var index = root.indexAt(root.width / 2, root.contentY + y)
            if (index >= 0) {
                root.rememberedRow = index
                root.rememberedOffset =
                    root.itemAt(root.width / 2, root.contentY + y).y - root.contentY
                break
            }
        }
        // Hold armed now, not on return: lost place would paint top for a frame; armed, undone
        // while away.
        root.away = true
        if (root.rememberedRow >= 0 && !root.rememberedFollowing) {
            root.pendingRow = root.rememberedRow
            root.pendingPlaced = true
            root.pendingOffset = root.rememberedOffset
            holdDeadline.stop()
        }
    }

    function restorePlace() {
        // Away hold ends; deadline applies again.
        root.away = false
        if (root.rememberedFollowing) {
            // Kept at end while away; re-sending moved it a line short each return.
            root.releaseRow()
        } else if (root.rememberedRow >= 0) {
            // Held, not positioned: return relayouts, rows settle after.
            root.holdPlace(root.rememberedRow, root.rememberedOffset)
        } else {
            root.releaseRow()
        }
        root.rememberedRow = -1
    }

    // Not `atYEnd`: `contentHeight` grows as scroll stops. A line short counts.
    readonly property real bottomSlack: Theme.itemSizeLarge

    /// Near newest, or chat too short to scroll.
    readonly property bool nearBottom:
        root.contentHeight <= root.height
        || root.contentY + root.height
           >= root.contentHeight + root.originY - root.bottomSlack

    // Last step of a coarse animation: `contentYChanged` comes before this has its new value.
    onNearBottomChanged: if (root.nearBottom && !root.stickToBottom) atRest.restart()

    // Settle follow state on stop.
    onMovementEnded: {
        root.held = false
        root.stickToBottom = root.nearBottom
        if (root.nearBottom) {
            root.missedCount = 0
        }
    }

    // Reaching newest (scroll or button) counts as read.
    onStickToBottomChanged: if (root.stickToBottom) root.arrivedAtNewest()
    signal arrivedAtNewest()

    // Day number in viewer timezone. No `section.delegate`: sized from stale height, it overdrew
    // next message; heading lives in row (`dayHeading`).
    section.property: "day_number"

    delegate: ListItem {
        id: messageRow
        objectName: "messageRow"

        // Menu unfolding grows content and makes Silica scroll, which follow/hold watch for;
        // only the row knows.
        onMenuOpenChanged: {
            if (messageRow.menuOpen) {
                root.menuOpened(messageRow)
            } else {
                messageRow.menuStretched = false
                root.menuClosed(messageRow)
            }
        }

        property bool menuStretched: false

        // Built on first open; inline, its 30+ objects would cost every row each flick frame.
        menu: Component {
            ContextMenu {
                id: rowMenu
                // Bar lights finger's cell, not all of its row.
                highlightColor: "transparent"

                // Grown menu pushes rows above up, not finger's icons down: its foot stays
                // where it was on screen, or a menu's height below top. Closing puts row back.
                property real foot: 0
                property real foldedFrom: 0
                property real topAtFold: 0
                onActiveChanged: {
                    rowMenu.foldedFrom = rowMenu.height
                    rowMenu.topAtFold = messageRow.y - root.contentY
                }
                onHeightChanged: {
                    // Not once list jumps to its end over an open menu.
                    if (messageBar.stretched && root.openMenuRow === messageRow) {
                        var top = rowMenu.active
                            ? Math.max(rowMenu.foot - rowMenu.height, 0) - messageRow.contentHeight
                            : root.menuRowTop + (rowMenu.topAtFold - root.menuRowTop)
                              * rowMenu.height / rowMenu.foldedFrom
                        root.contentY = messageRow.y - top
                    }
                }

                MessageBar {
                    id: messageBar
                    objectName: "messageBar"
                    menu: rowMenu
                    onGrownChanged: {
                        if (messageBar.grown && rowMenu.height <= messageBar.line) {
                            rowMenu.foot = messageRow.y - root.contentY
                                           + messageRow.contentHeight + rowMenu.height
                        }
                    }
                    onStretchedChanged: {
                        messageRow.menuStretched = messageBar.stretched
                        // Else Silica scrolls list back at each step of growing. Written, not
                        // bound: stubs can't have attached properties.
                        if (messageBar.stretched && rowMenu.VerticalAutoScroll) {
                            rowMenu.VerticalAutoScroll.restorePosition = false
                        }
                    }

                    readonly property bool notice: model.is_info
                    readonly property bool failed: model.state === 24  // DC_STATE_OUT_FAILED
                    readonly property QtObject transcript: messageRow.transcript
                    /// 3 = `Transcript` done.
                    readonly property string heard: transcript !== null && transcript.state === 3
                                                    ? transcript.text : ""
                    /// Refused, or read in a language not selected.
                    readonly property bool readAgain: transcript !== null
                        && Speech.readAgainIn(transcript.state, transcript.language,
                                              root.transcriber.languages).length > 0

                    // Where core takes reactions; not on core notices.
                    reactions: root.canReact && !notice ? root.quickReactions : []
                    moreReactions: !root.channel

                    // Download, and Open for all but sound and contact: a tap on the message.
                    actions: {
                        var offered = []
                        function offer(name, icon, label, when) {
                            if (when) {
                                offered.push({ name: name, icon: icon, label: label })
                            }
                        }
                        // Core would forward or save a held-back file's name as plain text.
                        var whole = !notice && !messageRow.heldBack
                        var saved = (model.saved_message_id || 0) > 0
                        offer("resendItem", own("send-again"), qsTr("Send again"),
                              root.canSend && failed)
                        offer("originalItem", own("show-in-chat"),
                              //: Message menu in the "Saved Messages" chat: opens the
                              //: chat the message was saved from, at that message.
                              qsTr("Show in chat"),
                              root.selfTalk && (model.original_message_id || 0) > 0)
                        // Chat takes messages; not on core notices.
                        offer("replyItem", own("reply"), qsTr("Reply"), root.canSend && !notice)
                        offer("forwardItem", own("forward"), qsTr("Forward"), whole)
                        offer("stickerItem", own("sticker-add"),
                              //: Message menu, on a sticker: keeps it, for sending it later.
                              qsTr("Add to sticker collection"),
                              messageRow.sticker && whole)
                        // As deltachat-android: own text, not notice/call/truncated by sender core.
                        offer("editItem", own("edit"), qsTr("Edit"),
                              root.canEdit && model.is_outgoing && !notice
                              && model.text.length > 0 && !model.has_html
                              && model.view_type !== "Call")
                        // Captionless image copy emptied clipboard, claimed success.
                        offer("copyItem", own("copy"),
                              model.text.length > 0 ? qsTr("Copy")
                                  //: Copies the text a voice message was turned into.
                                  : qsTr("Copy transcript"),
                              model.text.length > 0 || heard.length > 0)
                        // Not done, not under way; failed tries again.
                        offer("transcribeItem", own("transcribe"),
                              //: Turns a voice message into text on the phone.
                              qsTr("Transcribe"),
                              transcript !== null
                              && (transcript.state === 0 || transcript.state === 6
                                  || (transcript.state === 1 && !transcript.manual) || readAgain))
                        // As reference clients: not core notices, not from Saved Messages.
                        offer("unsaveMessageItem", own("bookmark-on"),
                              //: Message menu, on a message that was saved before:
                              //: removes its copy from the "Saved Messages" chat.
                              qsTr("Unsave"), saved)
                        offer("saveMessageItem", own("bookmark"),
                              //: Message menu: copies the message into the "Saved Messages" chat.
                              qsTr("Save message"),
                              !saved && !root.selfTalk && whole)
                        offer("openItem", own("open"), qsTr("Open"),
                              model.file_path.length > 0
                              && (model.view_type === "Audio" || model.view_type === "Vcard"))
                        offer("saveItem", "icon-m-downloads", qsTr("Save to device"),
                              model.file_path.length > 0)
                        // As core: not notices, not failed sends.
                        offer(model.is_pinned ? "unpinItem" : "pinItem",
                              own(model.is_pinned ? "pin-on" : "pin"),
                              model.is_pinned ? qsTr("Unpin") : qsTr("Pin"),
                              root.canPin && !notice && !failed)
                        offer("infoItem", own("info"),
                              //: Message menu: opens a page with the message's times and
                              //: who read it.
                              qsTr("Message info"), true)
                        offer("deleteItem", "icon-m-delete", qsTr("Delete"), true)
                        return offered
                    }

                    onReacted: root.reactionRequested(model.message_id, emoji)
                    onOtherReactionAsked: root.reactionPickerRequested(model.message_id,
                                                                       model.my_reaction)
                    // Ids read now: row may be gone by chat pick or answer.
                    onActed: {
                        switch (name) {
                        case "resendItem":
                            root.resendRequested(model.message_id)
                            break
                        case "originalItem":
                            root.originalRequested(model.original_message_id)
                            break
                        case "replyItem":
                            // Voice: done transcript, as chat list previews it.
                            root.replyRequested(model.message_id,
                                                heard.length > 0 ? "🎤 " + heard : model.text,
                                                model.sender_name)
                            break
                        case "forwardItem":
                            root.forwardRequested(model.message_id)
                            break
                        case "editItem":
                            root.editRequested(model.message_id, model.text)
                            break
                        case "copyItem":
                            root.copyRequested([model.text, heard].filter(function(part) {
                                return part.length > 0
                            }).join("\n\n"))
                            break
                        case "transcribeItem":
                            if (readAgain) {
                                transcript.transcribe_selected()
                            } else {
                                transcript.transcribe(false)
                            }
                            break
                        case "saveMessageItem":
                            root.saveMessageRequested(model.message_id)
                            break
                        case "unsaveMessageItem":
                            root.unsaveMessageRequested(model.message_id)
                            break
                        case "openItem":
                            root.openRequested("file://" + model.file_path, model.file_name,
                                               model.view_type, 0, model.message_id)
                            break
                        case "saveItem":
                            root.saveRequested("file://" + model.file_path, model.file_name)
                            break
                        case "stickerItem":
                            root.stickerRequested("file://" + model.file_path)
                            break
                        case "pinItem":
                        case "unpinItem":
                            root.pinRequested(model.message_id, name === "pinItem")
                            break
                        case "infoItem":
                            root.infoRequested(model.message_id)
                            break
                        case "deleteItem":
                            // Kind asked in dialog: side-by-side items got mis-tapped.
                            root.deleteChoiceRequested(
                                model.message_id,
                                root.canDeleteForEveryone && model.is_outgoing && !notice)
                            break
                        }
                    }
                }
            }
        }
        // Content-sized (fixed overlapped wraps), day heading included. Unfetched: one line,
        // giving list a length.
        contentHeight: dayHeading.height + unreadLine.height
                       + (model.loaded ? body.height : Theme.itemSizeExtraSmall)

        /// Pending delete.
        readonly property bool doomed: doomedMessages.pending(model.message_id)

        /// File not here yet: core would forward or save its name and size as plain text.
        readonly property bool heldBack: (model.download_state || "Done") !== "Done"

        /// Sticker in sight; menu offers to keep it.
        readonly property bool sticker: body.item ? body.item.stickerDrawn : false

        /// Voice message's `Transcript` (bubble's), or null; menu reads it.
        readonly property QtObject transcript: body.item ? body.item.transcript : null

        /// Countdown up: answer and rebuild both raise it; second `execute` resets it.
        property bool countingDown: false

        // Wait may start under dialog or while scrolled away; row learns here.
        onDoomedChanged: {
            if (messageRow.doomed) {
                messageRow.raiseRemorse()
            } else {
                messageRow.countingDown = false
            }
        }

        /// Silica countdown over message; only draws and reports cancel (no-op callback):
        /// `doomedMessages` deletes. Needs `body`; later load raises it.
        function raiseRemorse() {
            if (messageRow.countingDown || !body.item) {
                return
            }
            messageRow.countingDown = true
            remorse.active = true
            //: What Silica's countdown says it is doing, over a
            //: message the reader has asked to delete.
            remorse.item.execute(
                body.item, qsTr("Deleting"), function() {},
                doomedMessages.countdownFor(model.message_id))
        }

        // Built on first delete: else a dozen items per row.
        Loader {
            id: remorse
            active: false
            sourceComponent: RemorseItem {
                objectName: "messageRemorse"
                onCanceled: doomedMessages.spare(model.message_id)
            }
        }

        // Rebuilt on scroll-back mid-wait: re-raise countdown.
        Component.onCompleted: {
            if (messageRow.doomed) {
                messageRow.raiseRemorse()
            }
        }

        // Row takes press: tap opens message, long press menu. Remorse takes taps while
        // pending; placeholder opens nothing. Menu takes no press while its height changes, row
        // under it does.
        onClicked: {
            if (body.item && !messageRow.menuOpen) {
                var at = messageRow.mapToItem(body.item, messageRow.mouseX, messageRow.mouseY)
                body.item.tapped(at.x, at.y)
            }
        }

        /// Date on each day's first row.
        Label {
            id: dayHeading
            objectName: "dayLabel"
            width: parent.width
            // On section change ("" before first counts). Day 0: core sent no day markers, no
            // heading (epoch worse). Attached on delegate root; outside a view undefined, so
            // false. Sized by this, not `visible` (see MessageDelegate).
            readonly property bool shown: messageRow.ListView.section !== "0"
                                          && messageRow.ListView.section
                                             !== messageRow.ListView.previousSection
            visible: dayHeading.shown
            height: dayHeading.shown ? implicitHeight + Theme.paddingMedium : 0
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            font.pixelSize: Theme.fontSizeExtraSmall
            color: Theme.secondaryColor
            // UTC date parts rebuilt as local; offset maths would bring back the DST error
            // model avoids.
            text: {
                if (!dayHeading.shown) {
                    return ""
                }
                var day = parseInt(messageRow.ListView.section, 10)
                if (isNaN(day)) {
                    return ""
                }
                var utc = new Date(day * 86400000)
                return Qt.formatDate(new Date(utc.getUTCFullYear(),
                                              utc.getUTCMonth(),
                                              utc.getUTCDate(), 12),
                                     Qt.DefaultLocaleLongDate)
            }
        }

        /// Below: arrived while away. In row, under day heading if both.
        Item {
            id: unreadLine
            objectName: "unreadLine"
            width: parent.width
            y: dayHeading.height
            readonly property bool shown: root.unreadFrom > 0
                                          && model.message_id === root.unreadFrom
            visible: unreadLine.shown
            height: unreadLine.shown ? unreadLabel.implicitHeight + 2 * Theme.paddingMedium : 0

            Rectangle {
                anchors {
                    left: parent.left
                    leftMargin: Theme.horizontalPageMargin
                    right: unreadLabel.left
                    rightMargin: Theme.paddingMedium
                    verticalCenter: unreadLabel.verticalCenter
                }
                height: 1
                color: Theme.rgba(Theme.highlightColor, 0.4)
            }

            Label {
                id: unreadLabel
                objectName: "unreadLabel"
                anchors.centerIn: parent
                font.pixelSize: Theme.fontSizeExtraSmall
                color: Theme.highlightColor
                textFormat: Text.PlainText
                //: The line in a conversation above the first message that
                //: arrived while the reader was away.
                text: unreadLine.shown ? qsTr("New messages") : ""
            }

            Rectangle {
                anchors {
                    left: unreadLabel.right
                    leftMargin: Theme.paddingMedium
                    right: parent.right
                    rightMargin: Theme.horizontalPageMargin
                    verticalCenter: unreadLabel.verticalCenter
                }
                height: 1
                color: Theme.rgba(Theme.highlightColor, 0.4)
            }
        }

        // Built once fetched: message is ~36 items; flicking unfetched history makes a screenful
        // of placeholders per frame. Takes message height, gives row width.
        Loader {
            id: body
            y: dayHeading.height + unreadLine.height
            width: parent.width
            active: model.loaded
            // Cover late-loaded pending message.
            onLoaded: {
                if (messageRow.doomed) {
                    messageRow.raiseRemorse()
                }
            }
            sourceComponent: MessageDelegate {
                objectName: "messageDelegate"
                // Disabled, not hidden: parts size by `visible`, so row would collapse under
                // countdown.
                enabled: !messageRow.doomed
                messageText: model.text
                styledText: model.styled_text
                isEdited: model.is_edited
                markdownMode: root.markdownMode
                downloadState: model.download_state
                isOutgoing: model.is_outgoing
                isInfo: model.is_info
                isForwarded: model.is_forwarded
                isPinned: model.is_pinned === true
                isSaved: (model.saved_message_id || 0) > 0
                         || (model.original_message_id || 0) > 0
                isFound: root.foundMessageId === model.message_id
                deliveryState: model.state
                sentAt: model.timestamp
                sentOtherDay: model.day_number > 0
                              && !AppFormat.sentOnDay(model.timestamp, model.day_number)
                senderName: model.sender_name
                senderColor: model.sender_color
                showSender: root.showSender
                quoteText: model.quote_text
                quoteAuthor: model.quote_author
                quoteIsVoice: model.quote_is_voice
                quoteMessageId: model.quote_message_id || 0
                filePath: model.file_path
                fileName: model.file_name
                fileMime: model.file_mime
                fileBytes: model.file_bytes
                durationMs: model.duration_ms
                viewType: model.view_type
                imageWidth: model.image_width
                imageHeight: model.image_height
                isNew: model.is_new
                hasHtml: model.has_html
                vcardName: model.vcard_name
                vcardAddr: model.vcard_addr
                vcardColor: model.vcard_color
                webxdcName: model.webxdc_name
                webxdcDocument: model.webxdc_document
                webxdcSummary: model.webxdc_summary
                webxdcIcon: model.webxdc_icon
                appsEnabled: root.appsEnabled
                locationsEnabled: root.locationsEnabled
                scrolling: root.held
                accountId: root.accountId
                messageId: model.message_id
                transcriber: root.transcriber
                sounds: root.sounds
                soundOwner: root
                transcriptMaker: root.transcriptMaker
                callState: model.call_state
                callHasVideo: model.call_has_video
                callDuration: model.call_duration
                hasLocation: model.has_location
                startsLocation: model.starts_location
                reactions: model.reactions
                onOpenRequested: root.openRequested(fileUrl, fileName, viewType,
                                                    previewWidth, model.message_id)
                onFullTextRequested: root.fullTextRequested(model.message_id,
                                                           model.sender_name)
                onInviteRequested: root.inviteRequested(link)
                onCardRequested: root.cardRequested(model.file_path, model.vcard_name)
                onAppRequested: root.appRequested(model.message_id)
                onCallRequested: root.callRequested(model.message_id,
                                                    model.is_outgoing,
                                                    model.call_state,
                                                    model.call_has_video)
                onDownloadRequested: root.downloadRequested(model.message_id)
                // Chips stay shown where chat takes nothing; tap sends nothing.
                onReactionRequested: if (root.canReact) root.reactionRequested(model.message_id, emoji)
                onReactionsRequested: root.reactionsRequested(model.message_id)
                // Read on tap, not bound: rows without role (tests' `ListModel`) stay quiet.
                onQuoteRequested: root.quoteRequested(model.quote_message_id || 0)
                onLocationRequested: root.locationRequested(model.message_id, model.sender_id)
                // Long press on download or play: row menu.
                onMenuRequested: messageRow.openMenu()
            }
        }
    }

    /// Fetched yet; else each open flashed "no messages yet".
    property bool loaded: true

    ViewPlaceholder {
        objectName: "emptyPlaceholder"
        enabled: root.loaded && root.count === 0
        text: root.placeholderText
    }
}
