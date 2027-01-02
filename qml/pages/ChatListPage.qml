import QtQuick 2.0
import Sailfish.Silica 1.0
import "../components"
import Piirit 1.0
import "../js/QuickActions.js" as QuickActions
import "../js/Emoji.js" as Emoji

Page {
    id: page

    property int accountId
    /// Archived filter on: archived chats in place of ordinary.
    property bool archived: false
    /// Attached right of a finished page (backup, handover); stack bottom stays window's.
    property bool attached: false
    /// Configured account count; switching offered if >1.
    property int accountCount: 0

    // Finished flow can't be swiped back into: back closed until window's list takes over.
    backNavigation: !flowEnd.pending

    // Not bound to field: core round trip per keystroke; only last answer wanted. Interval as
    // contact search.
    Timer {
        id: searchDebounce
        interval: 250
        onTriggered: searchModel.query = searchField.text
    }

    /// Field replaces pills.
    property bool searchOpen: false

    function openSearch() {
        page.searchOpen = true
        searchField.forceActiveFocus()
    }

    function closeSearch() {
        searchField.text = ""
        page.searchOpen = false
        searchField.focus = false
    }

    /// Enter hides keyboard, keeps search.
    function dismissKeyboard() {
        searchField.focus = false
    }

    /// Results replace chat list. Read from field: swap on keystroke.
    readonly property bool searching: searchField.text.trim().length > 0

    // Chat loaded before its page: no empty flash.
    ChatPrefetch {
        id: prefetch
        objectName: "prefetch"
        account_id: page.accountId
        onReady: page.openLoadedChat(chat_id)
    }

    /// Tap target during prefetch: answer carries only id.
    property string pendingChatName: ""
    property int pendingMessageId: 0

    function openChat(chatId, chatName, messageId) {
        page.pendingChatName = chatName
        page.pendingMessageId = messageId
        // Before push: arrivals mid-transition not announced.
        notifier.viewingChatId = chatId
        // Search hit too: page opens on it, not newest.
        prefetch.start(chatId, messageId ? messageId : 0)
    }

    // Id, not row: arrivals recreate rows. `=== true`: dconf undefined till read.
    function askMute(chatId, muted, isGroup) {
        var notifications = pageStack.push(Qt.resolvedUrl("ChatNotificationsPage.qml"), {
            accountId: page.accountId,
            chatId: chatId,
            muted: muted,
            mentionsStillNotify: isGroup && Settings.notificationsEnabled === true
                                 && Settings.mentionNotifications === true
        })
        if (notifications) {
            notifications.picked.connect(function(seconds) {
                chats.set_mute_duration(chatId, seconds)
            })
        }
    }

    // Asked first, as in the chat. Id, not row: as `askMute`.
    function askBlock(chatId, chatName) {
        var dialog = pageStack.push(Qt.resolvedUrl("BlockContactDialog.qml"), {
            contactName: chatName,
            blocking: true
        })
        if (dialog) {
            dialog.accepted.connect(function() {
                chats.block_chat(chatId)
            })
        }
    }

    function openLoadedChat(chatId) {
        // Only on screen: Profiles visit during load cancels chat.
        if (page.status !== PageStatus.Active) {
            return
        }
        pageStack.push(Qt.resolvedUrl("ConversationPage.qml"), {
            accountId: page.accountId,
            chatId: chatId,
            chatName: page.pendingChatName,
            findMessageId: page.pendingMessageId
        })
    }

    SearchResults {
        id: searchModel
        objectName: "search"
        account_id: page.accountId
        onError: page.errorMessage = message
        // Contact result has no chat until tapped.
        onChat_ready: page.openChat(chat_id, page.pendingChatName, 0)
    }

    ChatList {
        id: chats
        objectName: "chats"
        account_id: page.accountId
        archived: page.archived
        // Reply to own message passes muted group, if wanted. `=== true`: dconf undefined till read.
        notify_mentions: Settings.mentionNotifications === true
        silent: !notifier.enabled
        onError: page.errorMessage = message
    }

    // List owns arrival logic; page knows which chat is open.
    Notifier {
        id: notifier
        objectName: "notifier"
        accountId: page.accountId
        // List on top: chat opening (loads before its page is there), or reader on way back.
        covered: !!pageStack.currentPage && pageStack.currentPage !== page
                 && !page.chatOnTop(page.accountId, notifier.viewingChatId)
        // Off: nothing announced, model still reports arrivals. Attached list sits beside window's
        // list of same profile: that one announces, else each twice.
        enabled: Settings.notificationsEnabled === true && !page.attached
        // Not "not on": dconf undefined till read.
        off: Settings.notificationsEnabled === false
        onTookOver: chats.note_shown(chatId, count)
        onDismissed: chats.note_dismissed(chatId)
        onAppActiveChanged: page.tellSeen()
        detail: Settings.notificationDetail
    }

    /// Core answered. Empty = no chats or no answer yet (on resume): no "No chats yet" till set.
    property bool chatsLoaded: false

    /// Placeholder words follow rows, not the filter flag: flag flips before rows.
    property bool emptyUnreadOnly: false
    /// Same for kind filter: "chats", "channels", or "".
    property string emptyKind: ""
    /// Same for archived filter.
    property bool emptyArchived: false

    Connections {
        target: chats
        onMessage_arrived: notifier.arrived(chat_id, chat_name, sender, preview, picture)
        onMessage_restated: notifier.restated(chat_id, chat_name, sender, preview, unread)
        // Emitted once rows set.
        onRows_changed: {
            page.chatsLoaded = true
            if (chats.count === 0) {
                page.emptyUnreadOnly = chats.unread_only
                page.emptyArchived = chats.archived
                page.emptyKind = chats.channels_only ? "channels"
                                                     : chats.chats_only ? "chats" : ""
            }
        }
    }

    /// Bring `target` (list if none) to front as outside tap does: raise window (lipstick only
    /// calls app), pop pages above. Test pages: no window. Call ringing or core-busy work (backup,
    /// profile move; `quickActionsPaused`): app comes forward onto it, returns false; popping
    /// would leave call unanswered, or core nothing to report to. `tapped`: notification's.
    function comeForward(target, tapped) {
        if (typeof appWindow !== "undefined") {
            appWindow.activate()
            if (appWindow.callRinging === true) {
                appWindow.showCall()
                return false
            }
            if (appWindow.quickActionsPaused === true && !(tapped && page.tapMayLeave())) {
                return false
            }
        }
        var wanted = target ? target : page
        if (pageStack.currentPage !== wanted) {
            pageStack.pop(wanted, PageStackAction.Immediate)
        }
        return true
    }

    /// No page up that must also stay for a notification's tap.
    function tapMayLeave() {
        return pageStack.find(function (above) {
            return above.pausesQuickActions === true && above.staysForTap !== false
        }) === null
    }

    /// Open page of this profile's chat, null none. Popping it would drop its edit.
    function openedChat(chatId) {
        return pageStack.find(function (above) {
            return above.holdsChat === true && above.accountId === page.accountId
                && above.chatId === chatId
        })
    }

    /// Tapped while a page had to stay: opens once list is back. Null none.
    property var tapWaiting: null

    /// Replaces the pages above the list, so back returns here; sets the open chat for notifications.
    /// `sharedFile`, `sharedText`: handed to chat as a share is (ContactPage's Share). `messageId`:
    /// opens at it (media page's Show in chat).
    function openChatAbove(chatId, chatName, sharedFile, sharedText, messageId) {
        notifier.viewingChatId = chatId
        var properties = {
            accountId: page.accountId,
            chatId: chatId,
            chatName: chatName
        }
        if (sharedFile) {
            properties.sharedFile = sharedFile
        }
        if (sharedText) {
            properties.sharedText = sharedText
        }
        if (messageId) {
            properties.findMessageId = messageId
        }
        pageStack.replaceAbove(page, Qt.resolvedUrl("ConversationPage.qml"), properties)
    }

    /// Chat page of this profile on screen, however opened: its arrivals not announced
    /// till another page covers it.
    function chatOnScreen(chatId) {
        // Reader went on elsewhere: late jump would surprise.
        page.tapWaiting = null
        notifier.viewingChatId = chatId
        page.tellSeen()
    }

    /// Reader opened chat, or came back to it: its notification goes, window takes its missed
    /// call down.
    signal chatSeen(int accountId, int chatId)

    function tellSeen() {
        if (page.viewing(page.accountId, notifier.viewingChatId)) {
            notifier.clear(notifier.viewingChatId)
            page.chatSeen(page.accountId, notifier.viewingChatId)
        }
    }

    /// That chat's own page on top, no other (gallery, contact) over it.
    function chatOnTop(accountId, chatId) {
        var top = pageStack.currentPage
        return !!top && top.holdsChat === true
                && top.accountId === accountId && top.chatId === chatId
    }

    /// Reader has that chat before them.
    function viewing(accountId, chatId) {
        return notifier.appActive && page.chatOnTop(accountId, chatId)
    }

    /// Arrival in that chat is notified from here: this profile's, and not held back as seen.
    function announces(accountId, chatId) {
        return accountId === page.accountId && !notifier.seeing(chatId)
    }

    /// That chat's page gone (back may land off list). Page below may have told already.
    function chatGone(chatId) {
        if (notifier.viewingChatId === chatId) {
            notifier.viewingChatId = 0
        }
    }

    /// Open chat from notification tap; 0 `accountId`: this profile. Other profile's chat, and
    /// one to `lookUp`, open as cover's do.
    function showChat(accountId, chatId, lookUp) {
        page.tapWaiting = null
        var own = accountId === 0 || accountId === page.accountId
        var opened = own ? page.openedChat(chatId) : null
        if (!page.comeForward(opened, true)) {
            if (opened === null && appWindow.callRinging !== true) {
                page.tapWaiting = { accountId: accountId, chatId: chatId, lookUp: lookUp === true }
            }
            return
        }
        if (opened !== null) {
            // Scrolled up there: tapped message is at the end.
            opened.showNewest()
            return
        }
        if (own && lookUp !== true) {
            page.openChat(chatId, notifier.nameOf(chatId), 0)
        } else {
            page.quickAction("chat", own ? page.accountId : accountId, chatId)
        }
    }

    /// Cover quick action (piirit.qml). Chat kinds need `accountId`, `chatId`; `sendNow`: capture
    /// sent once chat picked. Comes forward over open pages. Chat looked up first: deleted one
    /// reported gone. Core not up: ends at list, chat opens once it is.
    function quickAction(kind, accountId, chatId, sendNow) {
        // Going back may activate list at once.
        var tapped = page.tapWaiting
        page.tapWaiting = null
        var opened = kind === "chat" && accountId === page.accountId ? page.openedChat(chatId)
                                                                    : null
        if (!page.comeForward(opened)) {
            page.tapWaiting = tapped
            return
        }
        // Earlier lookup no longer wanted.
        page.quickChatPending = false
        page.chatWaiting = null
        if (opened !== null) {
            return
        }
        if (QuickActions.isCapture(kind)) {
            page.capture(QuickActions.captures[kind], sendNow === true)
        } else if (kind === "search") {
            searchField.text = ""
            page.searchWanted = true
            page.takeSearch()
        } else if (kind === "qr" || kind === "scan") {
            pulleyHost.openPage(Qt.resolvedUrl("QrPage.qml"), {
                accountId: page.accountId,
                mode: kind === "scan" ? 1 : 0
            })
        } else if (kind === "profiles") {
            // As pull-down's Profiles does.
            pulleyHost.openPage(Qt.resolvedUrl("ProfilesPage.qml"),
                                { currentAccountId: page.accountId })
        } else if (kind === "chat" && core.status !== "ready") {
            // Tap started app, or core away: looked up once core up.
            page.chatWaiting = { accountId: accountId, chatId: chatId }
        } else if (kind === "chat") {
            page.quickChatPending = true
            // Through 0: same chat twice still a change.
            quickChat.chat_id = 0
            quickChat.account_id = accountId
            quickChat.chat_id = chatId
        }
    }

    /// Quick action's chat being looked up.
    property bool quickChatPending: false
    /// Quick action's chat waiting for core, null none.
    property var chatWaiting: null

    /// Camera quick action: capture, pick chat, open it with capture on bar. `sendNow` sends at
    /// once; else waits for caption and send, as share (piirit.qml). Pages replace, not stack:
    /// back from chat returns here. Pushed, not `pulleyHost`: camera's answer is connected to;
    /// animated push returns no page.
    function capture(how, sendNow) {
        // Earlier capture is dead now.
        page.dropCapture()
        var camera = pageStack.push(Qt.resolvedUrl("CapturePage.qml"), {
            mode: how.mode,
            front: how.front,
            closeOnPick: false
        })
        // Null without QtMultimedia: costs this action only.
        if (!camera) {
            return
        }
        camera.picked.connect(function (path) {
            // Finished after camera left (backed out): discard; page in its place
            // isn't camera's to replace.
            if (pageStack.currentPage !== camera || pageStack.busy) {
                captures.discard(path)
                return
            }
            page.pickChatFor(path, sendNow)
        })
    }

    /// Ask which chat a capture goes to, in the camera's place.
    function pickChatFor(path, sendNow) {
        page.unsentCapture = path
        var picker = pageStack.replace(Qt.resolvedUrl("ChatPickerPage.qml"), {
            accountId: page.accountId,
            closeOnPick: false,
            //: Over the list of chats, when picking the one to send a
            //: picture or a video just taken to.
            title: qsTr("Send to"),
            emptyText: qsTr("No chats yet")
        })
        if (!picker) {
            page.dropCapture()
            return
        }
        picker.chatPicked.connect(function (chatId, chatName) {
            // Chat owns capture; discarded once sent.
            page.unsentCapture = ""
            pageStack.replace(Qt.resolvedUrl("ConversationPage.qml"), {
                accountId: page.accountId,
                chatId: chatId,
                chatName: chatName,
                sharedFile: path,
                sendShared: sendNow
            })
        })
    }

    /// Capture awaiting chat pick, "" none. Back out discards.
    property string unsentCapture: ""

    function dropCapture() {
        if (page.unsentCapture.length === 0) {
            return
        }
        captures.discard(page.unsentCapture)
        page.unsentCapture = ""
    }

    Captures {
        id: captures
        objectName: "captures"
    }

    // Lookup failure emits loaded then error: open a turn later.
    ChatInfo {
        id: quickChat
        objectName: "quickChat"
        onLoaded_changed: {
            if (quickChat.loaded && page.quickChatPending) {
                quickChatFound.restart()
            }
        }
        onError: {
            if (page.quickChatPending) {
                page.quickChatPending = false
                goneNotice.show()
            }
        }
    }

    Notice {
        id: goneNotice
        objectName: "goneNotice"
        // Drawn over window: clear of error text.
        verticalOffset: -banner.height
        //: A quick action on the cover was tapped, and the chat it
        //: was set up to open has been deleted since.
        text: qsTr("That chat no longer exists.")
    }

    Timer {
        id: quickChatFound
        interval: 0
        onTriggered: {
            if (!page.quickChatPending) {
                return
            }
            page.quickChatPending = false
            // Only on screen: call page over this would be replaced.
            if (page.status !== PageStatus.Active) {
                return
            }
            if (quickChat.account_id === page.accountId) {
                page.openChat(quickChat.chat_id, quickChat.name, 0)
                return
            }
            // Other profile's chat: its list replaces stack (as profiles page); chat opens once
            // list on screen.
            pageStack.replaceAbove(null, Qt.resolvedUrl("ChatListPage.qml"), {
                accountId: quickChat.account_id,
                arrivingChatId: quickChat.chat_id,
                arrivingChatName: quickChat.name
            })
        }
    }

    /// Chat to open once on screen (other-profile quick action); 0 none.
    property int arrivingChatId: 0
    property string arrivingChatName: ""

    /// Search field takes keyboard once on screen (quick action).
    property bool searchWanted: false
    readonly property bool appActive: Qt.application.state === Qt.ApplicationActive
    onAppActiveChanged: {
        page.takeSearch()
        // Chats read under unread filter drop once app was away; kept so return didn't move list.
        if (page.appActive) {
            chats.forget_read()
        }
    }

    function takeSearch() {
        if (!page.searchWanted || page.status !== PageStatus.Active || !page.appActive) {
            return
        }
        page.searchWanted = false
        page.openSearch()
    }

    // Attached list arriving: pop to window's list (built, filled), else swipe back reopens
    // finished page.
    PendingNavigation {
        id: flowEnd
        stack: pageStack
        ready: page.status === PageStatus.Active
    }

    function endFinishedFlow() {
        var windowList = typeof appWindow !== "undefined" ? appWindow.chatList : null
        // Profiles page hands on window list's profile; other profile = not this flow, stays.
        if (!windowList || windowList.accountId !== page.accountId) {
            return
        }
        flowEnd.popTo(windowList)
    }

    // Back on list: no chat open. Leaving: pending deletes go now (still wanted gone).
    onStatusChanged: {
        if (status === PageStatus.Active) {
            if (page.attached) {
                page.endFinishedFlow()
            }
            notifier.viewingChatId = 0
            page.dropCapture()
            if (page.arrivingChatId !== 0) {
                var arriving = page.arrivingChatId
                page.arrivingChatId = 0
                page.openChat(arriving, page.arrivingChatName, 0)
            } else if (page.tapWaiting !== null) {
                var tapped = page.tapWaiting
                page.showChat(tapped.accountId, tapped.chatId, tapped.lookUp)
            }
            page.takeSearch()
        } else if (status === PageStatus.Deactivating) {
            doomedChats.flush()
        }
    }

    /// Delete wait, ms; tests set low.
    property alias pendingDelay: doomedChats.delay

    /// Chats in undo wait. Not `remorseAction`: arrival moves chat (remove + insert), destroying
    /// row and wait. See PendingRemoval.
    PendingRemoval {
        id: doomedChats
        onRemove: chats.delete_chat(id)
    }

    // Every chat's map (pulley).
    MapOpener {
        id: map
        objectName: "map"
        account_id: page.accountId
        onError: page.errorMessage = message
    }

    property string errorMessage: ""
    // Core going away handled: no "restart Piirit" banner.
    readonly property string coreStatusMessage:
        core.status === "reconnecting"
        ? qsTr("Lost the connection to the Delta Chat core. Reconnecting…")
        : core.status === "stopped"
          ? qsTr("Lost the connection to the Delta Chat core. Restart Piirit.")
          : ""

    Connections {
        target: core
        // Qt 5.6 handler syntax (WelcomePage.qml). Model ignores other accounts' events.
        onCore_event: chats.handle_event(context_id, kind, payload_json)
        onStatus_changed: {
            if (core.status === "ready") {
                // Resume: first page predates core, request lost. Ask again; idempotent.
                core.refresh_accounts()
                core.select_account(page.accountId)
                chats.reload()
                // Answer search typed before core up.
                searchModel.reload()
                if (page.chatWaiting) {
                    var waiting = page.chatWaiting
                    page.chatWaiting = null
                    page.quickAction("chat", waiting.accountId, waiting.chatId)
                }
            }
        }
        // Empty account list is window's (piirit.qml): lands mid-transition, when page can't
        // move stack.
        onAccounts_refreshed: page.accountCount = configured_count
        // Failures that would reach no one.
        onCore_error: page.errorMessage = message
        onIo_started: {
            if (!success) {
                page.errorMessage = error
            }
        }
    }

    Component.onCompleted: {
        core.refresh_accounts()
        // Shown profile is next launch's (core keeps it on disk); every route to a profile ends
        // here.
        core.select_account(page.accountId)
        // Next launch reads it without waiting for core.
        Settings.lastAccountId = page.accountId
        // Window too: shares arrive there, no page to read profile off. Test pages: no
        // `appWindow`.
        if (typeof appWindow !== "undefined") {
            appWindow.accountId = page.accountId
            // Quick actions land here, not on list beside backup (gone once swiped to).
            if (!page.attached) {
                appWindow.chatList = page
            }
        }
    }

    // One flickable owns pulley: PullDownMenu draws at top of its flickable; on list (below
    // field) it opened below field. Doesn't scroll: field kept out of view changing every
    // keystroke (lost keyboard mid-search).
    SilicaFlickable {
        id: pulleyHost
        anchors.fill: parent
        // Flickable content 0x0 until told; parent anchors go to content.
        contentWidth: width
        contentHeight: height

        // Silica builds pushed page before transition: slow ones (group page) read as missed
        // tap. animatorPush transitions first, builds behind; plain push fallback.
        function openPage(url, properties) {
            if (pageStack.animatorPush) {
                pageStack.animatorPush(url, properties)
            } else {
                pageStack.push(url, properties)
            }
        }

        PullDownMenu {
            objectName: "chatListPulley"

            // Nearest list last: create items at bottom, short pull. Settings: app's; profile
            // settings on profiles page rows.
            MenuItem {
                objectName: "settingsMenuItem"
                text: qsTr("Settings")
                // Profile passed: block list per account.
                onClicked: pulleyHost.openPage(Qt.resolvedUrl("SettingsPage.qml"),
                                          { accountId: page.accountId })
            }
            MenuItem {
                objectName: "profilesMenuItem"
                // Not gated on >1 profile: adding one is a reason to open.
                text: qsTr("Profiles")
                onClicked: pulleyHost.openPage(Qt.resolvedUrl("ProfilesPage.qml"),
                                          { currentAccountId: page.accountId })
            }
            MenuItem {
                // Every chat's shared locations, as reference clients' "All locations".
                objectName: "mapMenuItem"
                // `=== true`: dconf gives undefined before read.
                visible: Settings.locationStreamingEnabled === true
                //: Pull-down item. Opens the map of every chat's shared locations.
                text: qsTr("All locations")
                onClicked: map.show(0, 0, 0)
            }
            MenuItem {
                // Both directions: show own code, scan theirs (address alone can't encrypt).
                objectName: "qrMenuItem"
                text: qsTr("QR code")
                onClicked: pulleyHost.openPage(Qt.resolvedUrl("QrPage.qml"),
                                          { accountId: page.accountId })
            }
            MenuItem {
                // Chat, group, channel: one item, choice in dialog (pulley stays short).
                objectName: "newMenuItem"
                //: Pull-down item. Opens a dialog to pick a new chat, group or channel.
                text: qsTr("New")
                onClicked: pulleyHost.openPage(Qt.resolvedUrl("NewDialog.qml"),
                                          { accountId: page.accountId, landOn: page })
            }
        }

        // Behind title and pills; nothing scrolls under it.
        HeaderBand {
            lastBottom: heading.height
        }

        // Outside list, not header: in view's flickable Silica hides keyboard when content moves
        // (every keystroke), and focus scope can pass focus to delegate: lost mid-search.
        Column {
            id: heading
            anchors {
                top: parent.top
                left: parent.left
                right: parent.right
            }

            PageHeader {
                id: listHeader
                objectName: "chatListHeader"
                title: qsTr("Chats")
                // Nothing under title while filter on: lit pill says so; text would push search
                // row under finger.

                // Own profile left of title, opt-in. No model while off: nothing built. Core's
                // list holds every profile; only page's shows (as SettingsPage).
                Item {
                    parent: listHeader.extraContent
                    anchors.fill: parent

                    Repeater {
                        model: Settings.chatListProfile === true
                               ? core.account_list : null

                        MouseArea {
                            id: profileMark
                            objectName: "headerProfile"
                            visible: model.account_id === page.accountId
                            width: visible ? Math.min(profileName.x + profileName.implicitWidth,
                                                      parent.width - Theme.paddingLarge) : 0
                            height: parent.height

                            readonly property string name: model.display_name.length > 0
                                                           ? model.display_name : model.addr
                            readonly property string drawnName:
                                Emoji.inText(profileMark.name, false, profileName.font.pixelSize,
                                             "", Emoji.nameSaturation)

                            // Search pill's size, on title's line: Silica sets title at
                            // `topMargin`, not centred.
                            Avatar {
                                id: profileAvatar
                                objectName: "headerProfileAvatar"
                                width: searchPill.height
                                y: listHeader.topMargin + (listHeader.titleHeight - height) / 2
                                initial: profileMark.name
                                ownColor: model.color
                                picturePath: model.avatar_path
                            }

                            Label {
                                id: profileName
                                objectName: "headerProfileName"
                                x: profileAvatar.width + Theme.paddingMedium
                                width: profileMark.width - x
                                anchors.verticalCenter: profileAvatar.verticalCenter
                                font.pixelSize: Theme.fontSizeSmall
                                color: profileMark.pressed && profileMark.containsMouse
                                       ? Theme.secondaryHighlightColor : Theme.secondaryColor
                                truncationMode: TruncationMode.Fade
                                textFormat: profileMark.drawnName.length > 0 ? Text.StyledText
                                                                             : Text.PlainText
                                text: profileMark.drawnName.length > 0 ? profileMark.drawnName
                                                                       : profileMark.name
                            }

                            // As Delta Chat's own picture over its chat list: switch profile.
                            onClicked: pulleyHost.openPage(Qt.resolvedUrl("ProfilesPage.qml"),
                                                           { currentAccountId: page.accountId })
                        }
                    }
                }
            }

            // Search, Unread, Chats, Channels, Archived pills (archive: Search, Archived); field
            // fades in on Search, out when closed or left empty.
            Item {
                width: parent.width
                height: searchField.height

                SearchField {
                    id: searchField
                    objectName: "chatSearchField"
                    width: parent.width
                    visible: page.searchOpen || opacity > 0
                    opacity: page.searchOpen ? 1 : 0
                    enabled: page.searchOpen
                    Behavior on opacity { NumberAnimation { duration: 200 } }
                    // Pill's word, magnifier at pill size, place: one fades into other.
                    font.pixelSize: Theme.fontSizeMedium
                    textLeftMargin: Theme.horizontalPageMargin + searchPill.iconX
                                    + Theme.iconSizeSmallPlus + Theme.paddingSmall
                    // Own magnifier beside field; Silica's slot empty.
                    leftItem: Item {}
                    // Empty field offers to go away, not clear.
                    canHide: true
                    onHideClicked: page.closeSearch()
                    // EnterKey attached prop breaks test stubs.
                    Keys.onReturnPressed: page.dismissKeyboard()
                    Keys.onEnterPressed: page.dismissKeyboard()
                    // Word every search field uses.
                    placeholderText: qsTr("Search")
                    onTextChanged: {
                        searchDebounce.restart()
                        if (searchField.text.length > 0) {
                            page.searchOpen = true
                        } else if (!searchField.activeFocus) {
                            page.searchOpen = false
                        }
                    }
                    // Left empty: row goes back to pills.
                    onActiveFocusChanged: {
                        if (!searchField.activeFocus
                                && searchField.text.trim().length === 0) {
                            page.closeSearch()
                        }
                    }
                }

                // Magnifier over field, not leftItem (Silica puts that off-pill).
                Image {
                    objectName: "chatSearchMagnifier"
                    x: Theme.horizontalPageMargin + searchPill.iconX
                    anchors.verticalCenter: parent.verticalCenter
                    visible: searchField.visible
                    opacity: searchField.opacity
                    width: Theme.iconSizeSmallPlus
                    height: Theme.iconSizeSmallPlus
                    sourceSize.width: Theme.iconSizeSmallPlus
                    sourceSize.height: Theme.iconSizeSmallPlus
                    source: "image://theme/icon-m-search?"
                            + (searchField.activeFocus ? Theme.highlightColor
                                                       : Theme.primaryColor)
                }

                // Too wide even with Search as icon (long words, big text): strip scrolls sideways.
                Flickable {
                    id: pillStrip
                    objectName: "chatListPills"
                    width: parent.width
                    height: pills.height
                    anchors.verticalCenter: parent.verticalCenter
                    contentWidth: pills.width + 2 * Theme.horizontalPageMargin
                    flickableDirection: Flickable.HorizontalFlick
                    boundsBehavior: Flickable.StopAtBounds
                    clip: true
                    visible: !page.searchOpen || opacity > 0
                    opacity: page.searchOpen ? 0 : 1
                    enabled: !page.searchOpen
                    Behavior on opacity { NumberAnimation { duration: 200 } }

                    Row {
                        id: pills
                        objectName: "chatListPillRow"
                        x: Theme.horizontalPageMargin
                        spacing: Theme.paddingMedium

                        // All pills worded. Kind pills by flag, not `visible`: hidden strip
                        // hides them too.
                        readonly property real wordedWidth: searchPill.fullWidth + spacing
                            + unreadFilter.width + spacing + archivedFilter.width
                            + (chats.has_channels ? 2 * spacing + chatsFilter.width
                                                    + channelsFilter.width : 0)

                        // Gives up its word first: magnifier says it, filters need theirs.
                        PillButton {
                            id: searchPill
                            objectName: "chatSearchPill"
                            icon: "image://theme/icon-m-search"
                            text: qsTr("Search")
                            // Archive: always icon, beside Archived alone.
                            compact: page.archived
                                     || (pillStrip.width > 0
                                         && pills.wordedWidth + 2 * Theme.horizontalPageMargin
                                            > pillStrip.width)
                            onClicked: page.openSearch()
                        }

                        // Beside search, as reference clients. Hidden with Search pill while open:
                        // search covers every chat.
                        PillButton {
                            id: unreadFilter
                            objectName: "unreadFilterButton"
                            //: Turns the chat list's filter to unread chats on
                            //: and off.
                            text: qsTr("Unread")
                            checked: chats.unread_only
                            visible: !page.archived
                            onClicked: chats.unread_only = !chats.unread_only
                        }

                        // Kind pills only once a channel exists; one kind at a time, either with
                        // Unread (`ChatList` turns other off).
                        PillButton {
                            id: chatsFilter
                            objectName: "chatsFilterButton"
                            visible: chats.has_channels && !page.archived
                            //: Title of the chat list, and its filter button
                            //: that shows only chats that are not channels.
                            text: qsTr("Chats")
                            checked: chats.chats_only
                            onClicked: chats.chats_only = !chats.chats_only
                        }

                        PillButton {
                            id: channelsFilter
                            objectName: "channelsFilterButton"
                            visible: chats.has_channels && !page.archived
                            //: Turns the chat list's filter to channels on and
                            //: off.
                            text: qsTr("Channels")
                            checked: chats.channels_only
                            onClicked: chats.channels_only = !chats.channels_only
                        }

                        // Last: least used. On: other filters off (`ChatList`) and hidden.
                        PillButton {
                            id: archivedFilter
                            objectName: "archivedFilterButton"
                            //: Turns the chat list's filter to archived chats on
                            //: and off.
                            text: qsTr("Archived")
                            checked: page.archived
                            onClicked: page.archived = !page.archived
                        }
                    }
                }
            }
        }

        SilicaListView {
            id: listView
            objectName: "chatList"
            visible: !page.searching
            anchors {
                top: heading.bottom
                left: parent.left
                right: parent.right
                bottom: banner.top
            }
            // Else delegates draw outside list box, under error text.
            clip: true
            model: chats.rows

            // Pinned sort top; headings only when both groups non-empty.
            section {
                property: "is_pinned"
                // Wrapped, not hidden: SectionHeader keeps size; collapsed, text sat on first row.
                delegate: Item {
                    objectName: "chatSectionSlot"
                    width: listView.width
                    height: header.worthSaying ? header.height : 0
                    clip: true

                    SectionHeader {
                        id: header
                        objectName: "chatSection"
                        // No width: Silica's is page less margins at left margin; full width
                        // pushed text off-screen.
                        readonly property bool worthSaying:
                            chats.pinned_count > 0 && chats.unpinned_count > 0
                        visible: worthSaying
                        text: section === "true" ? qsTr("Pinned")
                                                 : qsTr("Other chats")
                    }
                }
            }

            delegate: ListItem {
                id: delegateRoot
                contentHeight: body.height

                /// Chat on its way out.
                readonly property bool doomed: doomedChats.pending(model.chat_id)

                /// Silica countdown over chat; draws, reports tap. Deletion is `doomedChats`':
                /// list reorders rows on arrivals.
                function raiseRemorse() {
                    remorse.active = true
                    //: What Silica's countdown says it is doing, over
                    //: a chat the reader has asked to delete.
                    remorse.item.execute(
                        body, qsTr("Deleting"), function() {},
                        doomedChats.countdownFor(model.chat_id))
                }

                // Built on first delete: dozen items per row for rare tap.
                Loader {
                    id: remorse
                    active: false
                    sourceComponent: RemorseItem {
                        objectName: "chatRemorse"
                        onCanceled: doomedChats.spare(model.chat_id)
                    }
                }

                // Row rebuilt mid-wait: restore countdown with time left.
                Component.onCompleted: {
                    if (delegateRoot.doomed) {
                        delegateRoot.raiseRemorse()
                    }
                }

                ChatListDelegate {
                    id: body
                    // Remorse fades. Hiding would hide children, and row height reads `visible`:
                    // collapses.
                    enabled: !delegateRoot.doomed
                    width: parent.width
                    chatName: model.name
                    preview: model.preview
                    previewSender: model.preview_sender
                    unreadCount: model.unread_count
                    lastUpdated: model.last_updated
                    isPinned: model.is_pinned
                    isMuted: model.is_muted
                    isContactRequest: model.is_contact_request
                    chatColor: model.color
                    avatarPath: model.avatar_path
                    summaryState: model.summary_state
                    // Search has own rows: query stays empty.
                    match: chats.query
                }

                // Built on first open: nine items per chat is waste.
                menu: Component {
                    ContextMenu {
                        MenuItem {
                            objectName: "markReadItem"
                            visible: !model.is_archived && model.unread_count > 0
                            text: qsTr("Mark as read")
                            onClicked: chats.mark_read(model.chat_id)
                        }
                        // Read chat gets one unread back till opened. Core re-marks last
                        // incoming: chat with only own messages unchanged.
                        MenuItem {
                            objectName: "markUnreadItem"
                            visible: !model.is_archived && model.unread_count === 0
                            text: qsTr("Mark as unread")
                            onClicked: chats.mark_unread(model.chat_id)
                        }
                        MenuItem {
                            objectName: "pinItem"
                            visible: !model.is_archived
                            text: model.is_pinned ? qsTr("Unpin") : qsTr("Pin")
                            onClicked: chats.set_pinned(model.chat_id, !model.is_pinned)
                        }
                        MenuItem {
                            objectName: "muteItem"
                            visible: !model.is_archived
                            //: Row menu in the chat list: opens the chat's notifications page
                            //: (on, or muted for how long). Delta Chat's "Notifications".
                            text: qsTr("Notifications")
                            onClicked: page.askMute(model.chat_id, model.is_muted,
                                                    model.is_group && !model.is_channel)
                        }
                        // Request: no reply till accepted, so yes or no.
                        MenuItem {
                            objectName: "acceptItem"
                            visible: !model.is_archived && model.is_contact_request
                            text: qsTr("Accept")
                            onClicked: chats.accept_chat(model.chat_id)
                        }
                        // Person only: core can't block a group, it deletes it; Delete below is for that.
                        MenuItem {
                            objectName: "blockItem"
                            visible: !model.is_archived && model.is_contact_request
                                     && !model.is_group
                            text: qsTr("Block")
                            onClicked: page.askBlock(model.chat_id, model.name)
                        }
                        MenuItem {
                            objectName: "archiveItem"
                            visible: !model.is_archived && !model.is_contact_request
                            text: qsTr("Archive")
                            onClicked: chats.archive(model.chat_id)
                        }
                        // Way out of archive; else only a message brings it back.
                        MenuItem {
                            objectName: "unarchiveItem"
                            visible: model.is_archived
                            text: qsTr("Unarchive")
                            onClicked: chats.unarchive(model.chat_id)
                        }
                        MenuItem {
                            objectName: "deleteItem"
                            text: model.is_member
                                  //: Row menu in the chat list, on a group or channel the reader is
                                  //: in: leaves it, then deletes it from this device.
                                  ? qsTr("Leave and delete") : qsTr("Delete")
                            // Page told, not row: arrivals recreate rows, killing waits.
                            onClicked: {
                                doomedChats.ask(model.chat_id)
                                delegateRoot.raiseRemorse()
                            }
                        }
                    }
                }

                // Opens chat; on pending delete, remorse takes tap (cancels).
                onClicked: page.openChat(model.chat_id, model.name, 0)
            }

            ViewPlaceholder {
                objectName: "chatListPlaceholder"
                // Not until core answered: see `chatsLoaded`.
                enabled: page.chatsLoaded && chats.count === 0
                // Silica fades it out over the rows that are back.
                visible: enabled
                // Channels alone never empty: its pill shows only beside a channel.
                //: The unread and channels filters are on and every
                //: channel has been read.
                text: page.emptyUnreadOnly && page.emptyKind === "channels" ? qsTr("No unread channels")
                    //: The unread filter is on and every chat has been
                    //: read.
                    : page.emptyUnreadOnly ? qsTr("No unread chats")
                    : page.emptyArchived ? qsTr("No archived chats")
                                         : qsTr("No chats yet")
                //: %1 is the label of the unread filter, a button beside
                //: the search button.
                hintText: page.emptyUnreadOnly && page.emptyKind === "channels" ? qsTr("Tap %1 to show all channels").arg(unreadFilter.text)
                    //: %1 is the label of a filter, a button beside the
                    //: search button.
                    : page.emptyUnreadOnly ? qsTr("Tap %1 to show all chats").arg(unreadFilter.text)
                    : page.emptyKind === "chats" ? qsTr("Tap %1 to show all chats").arg(chatsFilter.text)
                    : page.emptyArchived ? qsTr("Tap %1 to show all chats").arg(archivedFilter.text)
                                         : qsTr("Pull down to start one")
            }
        }

        SearchResultsList {
            id: resultsView
            objectName: "searchResults"
            visible: page.searching
            search: searchModel
            // Query follows the field by `searchDebounce`.
            asked: searchModel.query === searchField.text
            anchors {
                top: heading.bottom
                left: parent.left
                right: parent.right
                bottom: banner.top
            }
            onChatActivated: page.openChat(chatId, chatName, messageId)
            // No chat yet; name kept: answer carries only id.
            onContactActivated: {
                page.pendingChatName = contactName
                searchModel.open_chat_with(contactId)
            }
        }

        // Feedback while chat loads, else slow load reads as missed tap.
        BusyIndicator {
            objectName: "openingChat"
            anchors.centerIn: parent
            running: prefetch.loading
            size: BusyIndicatorSize.Large
        }

        Banner {
            id: banner
            objectName: "errorBanner"
            anchors {
                left: parent.left
                right: parent.right
                bottom: parent.bottom
            }
            // Core state outranks earlier failure. Read status: later page missed transition.
            text: page.coreStatusMessage.length > 0
                  ? page.coreStatusMessage : page.errorMessage
            // Reconnecting ends with status; stopped never.
            timeout: page.coreStatusMessage.length > 0 ? 0 : 8
            onDismissed: page.errorMessage = ""
        }
    }
}
