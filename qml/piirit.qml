import QtQuick 2.0
import Sailfish.Silica 1.0
import "pages"
import "cover"
import "components"
import "js/QuickActions.js" as QuickActions
import "js/StockStrings.js" as StockStrings

ApplicationWindow {
    id: appWindow

    /// Label naming no format: plain. Silica's AutoText default loads an `<img>` in someone's name.
    _defaultLabelFormat: Text.PlainText

    /// Profile to open on; 0: none yet. Read once: later dconf writes must not reach screen.
    property int resumeAccountId: appWindow.rememberedProfile()

    /// dconf number. `> 0`: dconf gives `undefined` until read.
    function rememberedProfile() {
        return Settings.lastAccountId > 0 ? Settings.lastAccountId : 0
    }

    // Used phone opens on chat list; welcome page never made (no put-up/animate-out).
    initialPage: appWindow.resumeAccountId > 0 ? resumedChats : firstScreen

    Component {
        id: firstScreen
        WelcomePage {}
    }
    Component {
        id: resumedChats
        ChatListPage { accountId: appWindow.resumeAccountId }
    }

    // Cover quick actions tapped here. During call, cover shows call + own action.
    cover: Component {
        CoverPage {
            quickActionsAllowed: appWindow.chatList !== null
                                 && !appWindow.quickActionsPaused
            call: callCenter.call
            onQuickAction: appWindow.quickAction(side)
        }
    }

    /// Chat list app is on (quick action target). Null before first, after last profile.
    property Item chatList: null

    /// Page quick actions must not leave (backup, profile made/moved/joined, code shown/read);
    /// each sets `pausesQuickActions`. Notification tap waits too, unless page says `staysForTap`
    /// false.
    readonly property bool quickActionsPaused: {
        // Re-run when stack moves. Not previousPage(currentPage): mid-pop, current is off
        // stack and Silica throws.
        var moved = [pageStack.depth, pageStack.currentPage]
        return pageStack.find(function (page) { return page.pausesQuickActions === true })
            !== null
    }

    /// Call, or page that records (`needsQuiet`): no sound of ours meanwhile.
    readonly property bool quiet: {
        // As above.
        var moved = [pageStack.depth, pageStack.currentPage]
        return callCenter.busy || pageStack.find(function (page) { return page.needsQuiet === true }) !== null
    }

    /// Cover quick action: app opens, chat list does rest, like notification.
    function quickAction(side) {
        var action = QuickActions.shown(Settings, side)
        if (appWindow.chatList === null || action.kind === "") {
            return
        }
        appWindow.chatList.quickAction(action.kind, action.accountId, action.chatId,
                                       action.sendNow)
    }

    /// Profile app is on; shares land in window. 0 = none yet.
    property int accountId: 0

    /// Share arrived: ask chat, open it with file on attachment bar, text in field. Ringing call
    /// is answered or declined first.
    property var shareWaiting: null
    function shareInto(filePath, text) {
        if (appWindow.accountId === 0) {
            return
        }
        if (appWindow.callRinging) {
            appWindow.shareWaiting = { filePath: filePath, text: text }
            return
        }
        var picker = pageStack.push(
            Qt.resolvedUrl("pages/ChatPickerPage.qml"),
            { accountId: appWindow.accountId, closeOnPick: false })
        if (!picker) {
            return
        }
        picker.chatPicked.connect(function (chatId, chatName) {
            appWindow.openShared(picker, chatId, chatName, filePath, text)
        })
    }

    // Declined: once call page has gone.
    Timer {
        objectName: "shareLater"
        interval: 200
        repeat: true
        running: appWindow.shareWaiting !== null && !appWindow.callRinging
        onTriggered: {
            if (pageStack.busy !== true && (callCenter.inCall || callCenter.page === null)) {
                var share = appWindow.shareWaiting
                appWindow.shareWaiting = null
                appWindow.shareInto(share.filePath, share.text)
            }
        }
    }

    /// Open share's chat, replacing picker: back goes to before share. Already open below: back to
    /// it, else its unsent words are there twice (#555, #601). Not from under a page that must
    /// stay: call to answer, backup.
    function openShared(picker, chatId, chatName, filePath, text) {
        function wanted(page) {
            return page.holdsChat === true && page.chatId === chatId
                    && page.accountId === appWindow.accountId
        }
        // From the top down: whichever is met first.
        var found = pageStack.find(function (page) {
            return wanted(page) || (page.pausesQuickActions === true && page.staysForTap !== false)
        })
        if (found && wanted(found)) {
            // Refused while pages move: picker stays for another tap.
            if (pageStack.pop(found)) {
                found.addShared(filePath, text)
            }
            return
        }
        pageStack.replace(Qt.resolvedUrl("pages/ConversationPage.qml"), {
            accountId: appWindow.accountId,
            chatId: chatId,
            chatName: chatName,
            sharedFile: filePath,
            sharedText: text
        })
    }

    // Share sheet's way in, loaded not declared: background, off first frame. See
    // qml/share/ShareTarget.qml.
    Loader {
        id: shareTarget
        objectName: "shareTarget"
        asynchronous: true
        source: Qt.resolvedUrl("share/ShareTarget.qml")
    }

    // Three core settings, all profiles, each follows its key.
    Binding {
        target: core
        property: "download_limit"
        value: Settings.downloadLimit
    }
    Binding {
        target: core
        property: "media_quality"
        value: Settings.mediaQuality
    }
    Binding {
        target: core
        property: "delete_device_after"
        value: Settings.deleteDeviceAfter
    }
    // Who rings: nobody if off, else contacts (core 2 / 1); others' calls kept. Only reader's
    // choice writes 2: key travels with profile (backup, second device).
    Binding {
        target: core
        property: "who_can_call_me"
        value: Settings.callsRing === false ? 2 : 1
    }

    /// Reply and attachment of chats left with them unsent, by "account/chat": one entry per
    /// leaving, newest last (ConversationPage.leaveRest).
    property var leftInChats: ({})

    /// One sound at a time, app-wide. Lists read `appWindow.sounds`.
    readonly property QtObject sounds: soundPlayer

    SoundPlayer {
        id: soundPlayer
        blocked: appWindow.quiet
        objectName: "soundPlayer"
        onRefused: appWindow.sayNoSound()
        facts: soundKeeper.item ? soundKeeper.item.facts : null
    }

    /// Play or record tapped during a call: says why nothing happens.
    function sayNoSound() {
        if (callCenter.busy) {
            noSound.show()
        }
    }

    Notice {
        id: noSound
        objectName: "noSound"
        // Clear of message field.
        verticalOffset: -Theme.itemSizeExtraLarge
        //: A play or record button was tapped in a chat while a call is going on.
        text: qsTr("Sound cannot be played or recorded during a call.")
    }

    // Loaded, as `transcription`.
    Loader {
        id: soundKeeper
        objectName: "soundKeeper"
        source: Qt.resolvedUrl("components/SoundKeeper.qml")
    }

    /// Voice message transcription, app-wide (components/Transcription.qml); null if not
    /// loaded. Pages read `appWindow.transcriber`.
    readonly property QtObject transcriber: transcription.item
                                            ? transcription.item.transcriber : null

    // Loaded, not declared: window tests run without shim types. Synchronous: pages bind at once.
    Loader {
        id: transcription
        objectName: "transcription"
        source: Qt.resolvedUrl("components/Transcription.qml")
    }

    /// App's one call, no page owns it. See components/CallCenter.qml.
    CallCenter {
        id: callCenter
        objectName: "callCenter"
        stack: pageStack
        chatList: appWindow.chatList
        cameraTaken: !!pageStack.currentPage && pageStack.currentPage.takesCamera === true
        onRaise: appWindow.activate()
        // Missed-call notification: open its chat, looked up first (may be deleted).
        onChatRequested: {
            if (appWindow.chatList !== null) {
                appWindow.chatList.showChat(accountId, chatId, true)
            }
        }
    }

    /// What of the call is on every page. See components/CallStage.qml.
    CallStage {
        id: callStage
        objectName: "callStage"
        anchors.fill: parent
        center: callCenter
        stack: pageStack
        below: [pageStack, appWindow.indicatorParentItem]
    }

    Connections {
        target: appWindow.chatList
        onChatSeen: callCenter.chatSeen(accountId, chatId)
    }

    /// Phone's position to core while a chat gets it live.
    LocationFeed {
        id: locationFeed
        objectName: "locationFeed"
    }
    /// Live sharing on, no position going out: bars warn.
    readonly property bool locationStalled: locationFeed.stalled
    /// Chat notification tapped: window's list opens it. Adaptor owns bus name, so built only
    /// once share target settled: share sheet that started app calls `/share/files` the moment
    /// name is taken (#373).
    Loader {
        objectName: "notifierTaps"
        active: shareTarget.status === Loader.Ready || shareTarget.status === Loader.Error
        sourceComponent: Component {
            NotifierTaps {
                onChatRequested: {
                    if (appWindow.chatList !== null) {
                        appWindow.chatList.showChat(accountId, chatId)
                    }
                }
            }
        }
    }

    readonly property bool callBusy: callCenter.busy
    /// Call waits for an answer: notifications, quick actions keep its page up.
    readonly property bool callRinging: callCenter.busy && !callCenter.inCall
    /// Top of pages under call's line, px.
    readonly property real callLineCovers: callStage.covered
    /// Call has no hold on phone's camera.
    readonly property bool cameraFree: callCenter.cameraFree

    /// Call chat; camera on for video. False if already in call.
    function placeCall(accountId, chatId, video) {
        return callCenter.place(accountId, chatId, video === true)
    }

    /// Bring call to front.
    function showCall() {
        callCenter.show()
    }

    /// Take up ringing call from chat row.
    function pickUpCall(accountId, chatId, messageId) {
        callCenter.pickUp(accountId, chatId, messageId)
    }

    /// IO asked for. Once per app life.
    property bool askedForIo: false

    /// Run ever had a profile: tells empty lists apart. None yet (welcome, don't resend) vs last
    /// gone (chat list on account core lacks; taps answer "account not found").
    property bool hadProfile: false

    /// Way back to welcome, held until stack takes it (last profile leaves mid-pop).
    PendingNavigation {
        id: welcomeAgain
        stack: pageStack
    }

    /// Way to another profile's chats, held likewise.
    PendingNavigation {
        id: otherProfile
        stack: pageStack
    }

    /// Move window off profiles core lacks onto `resumeAccountId`. Deleted profile stayed on list
    /// (and dconf): pages said "account not found". Each refresh: stale profile left at once.
    function leaveGoneProfiles(resumeAccountId) {
        // Quick action's chat gone with profile: cover can't open it.
        var sides = ["quickActionLeft", "quickActionRight"]
        for (var i = 0; i < sides.length; i++) {
            var prefix = sides[i]
            if (Settings[prefix] === "chat" && Settings[prefix + "Account"] > 0
                    && !core.is_configured_account(Settings[prefix + "Account"])) {
                Settings[prefix] = ""
                Settings[prefix + "Account"] = 0
                Settings[prefix + "Chat"] = 0
            }
        }
        if (appWindow.accountId === 0 || resumeAccountId === 0
                || core.is_configured_account(appWindow.accountId)) {
            return
        }
        // Now, not on new list: app may close first; next launch must not resume onto it.
        appWindow.accountId = resumeAccountId
        Settings.lastAccountId = resumeAccountId
        otherProfile.replaceAbove(null, Qt.resolvedUrl("pages/ChatListPage.qml"),
                                  { accountId: resumeAccountId })
    }

    // Last profile gone: welcome move lives here, not pages (swipe destroys profiles page, chat
    // list mid-transition: ran twice or never).
    Connections {
        target: core
        // Qt 5.6 handler syntax; see WelcomePage.qml.
        onAccounts_refreshed: {
            if (configured_count > 0) {
                appWindow.hadProfile = true
                appWindow.leaveGoneProfiles(resume_account_id)
                return
            }
            if (!appWindow.hadProfile) {
                return
            }
            appWindow.hadProfile = false
            // Nothing to share into or return to.
            appWindow.accountId = 0
            Settings.lastAccountId = 0
            welcomeAgain.replaceAbove(null,
                                      Qt.resolvedUrl("pages/WelcomePage.qml"),
                                      {})
        }
    }

    // IO is window's: resuming onto chat list skips welcome. All profiles get IO.
    Connections {
        target: core
        // Qt 5.6 handler syntax; see WelcomePage.qml.
        onStatus_changed: {
            if (core.status !== "ready") {
                return
            }
            // No network before core up: nothing to start. Marked asked-for and stopped for
            // `resumeIo`. Core dying mid-outage: `pauseIo` guard makes it no-op.
            if (networkWatch.lost) {
                appWindow.askedForIo = true
                appWindow.pauseIo()
                return
            }
            if (!appWindow.askedForIo) {
                appWindow.askedForIo = true
                core.start_all_account_io()
            } else if (appWindow.ioPaused) {
                // Network came back while core was away: `resumeIo` found no core.
                appWindow.resumeIo()
            }
        }
    }

    /// App in front. Property so bindings see it turn true. Not `applicationActive`: Silica's.
    property bool appActive: Qt.application.state === Qt.ApplicationActive

    /// IO stopped for no network: only stop reason while running (no message cost). Others
    /// (background) break messages: background is their only path.
    property bool ioPaused: false

    /// Network back: restart IO if stopped for it; ask core. Called by connman and app open:
    /// wrong watch costs only a reconnect.
    function resumeIo() {
        // Core still starting: its IO starts fresh.
        if (core.status !== "ready") {
            return
        }
        if (appWindow.ioPaused) {
            appWindow.ioPaused = false
            core.start_all_account_io()
        }
        core.maybe_network()
    }

    /// No network a while: stop IO once. Not gated on core: shim remembers IO asked for, resumes
    /// on restarted core; stopping now makes it forget, so core returns stopped. Never-asked or
    /// stopped IO left alone.
    function pauseIo() {
        if (!appWindow.askedForIo || appWindow.ioPaused) {
            return
        }
        appWindow.ioPaused = true
        core.stop_all_account_io()
    }

    // Back in app: connection may be dead after network change (IDLE takes 5 min). Reconnect.
    onAppActiveChanged: {
        if (appWindow.appActive) {
            appWindow.liveAway = false
            appWindow.resumeIo()
            appWindow.updated = core.was_updated()
        }
    }

    /// Web apps' live channels rest. Not at once: each return is told to chat by hidden message.
    /// Not in a call: its end must get through, resting restarts IO.
    property bool liveAway: false
    onCallBusyChanged: {
        if (appWindow.callBusy) {
            appWindow.liveAway = false
        }
    }
    onLiveAwayChanged: core.set_live_away(appWindow.liveAway)
    Timer {
        objectName: "liveRest"
        interval: 60000
        running: !appWindow.appActive && !appWindow.callBusy && !appWindow.liveAway
        onTriggered: appWindow.liveAway = true
    }

    /// Update replaced files of running app: pages not opened yet no longer fit it.
    property bool updated: false
    property bool toldOfUpdate: false

    // Reader told once, in front, after any call or backup; page change ends first.
    Timer {
        objectName: "updateNotice"
        interval: 500
        repeat: true
        running: appWindow.updated && !appWindow.toldOfUpdate && appWindow.appActive
                 && !callCenter.busy && callCenter.page === null && !appWindow.quickActionsPaused
        onTriggered: {
            if (pageStack.busy !== true) {
                appWindow.toldOfUpdate = true
                pageStack.push(updatedPage)
            }
        }
    }

    // Inline: a page file of its own would come from the new version.
    Component {
        id: updatedPage
        Page {
            objectName: "updatedPage"
            allowedOrientations: Orientation.All
            SilicaFlickable {
                anchors.fill: parent
                contentHeight: height
                ViewPlaceholder {
                    enabled: true
                    //: Shown when a new version was installed while the app was open.
                    text: qsTr("Piirit was updated")
                    hintText: qsTr("Restart Piirit.")
                }
            }
        }
    }

    // Nobody looking: phone announces network changes on bus; rescues messages. See
    // components/NetworkWatch.qml.
    NetworkWatch {
        id: networkWatch
        objectName: "networkWatch"

        onNetworkChanged: {
            appWindow.resumeIo()
            if (appWindow.transcriber !== null) {
                appWindow.transcriber.network_returned()
            }
        }

        // Gone past a handover. Stopping costs nothing; reconnects wake radio.
        onNetworkLost: appWindow.pauseIo()
    }

    Component.onCompleted: {
        // Drops `resumeAccountId` binding: window has answer; key is list's.
        appWindow.resumeAccountId = appWindow.rememberedProfile()
        // Phone had profile last look: empty list means it lost it.
        appWindow.hadProfile = appWindow.resumeAccountId > 0
        // First server gets strings before any message: see DeltaChatCore.set_stock_strings.
        core.set_stock_strings(JSON.stringify(StockStrings.all()))
        core.start(rpcServerPath)
    }
}
