import QtQuick 2.0
import Sailfish.Silica 1.0
import Nemo.Notifications 1.0
import Nemo.DBus 2.0
import Nemo.KeepAlive 1.2
import Piirit 1.0
import "."
import "../js/Calls.js" as Calls

/*
 * The app's one call, on the window (no page's); CallPage.qml pushed over
 * whatever is there, and left again with call going on (CallStage.qml). Phone
 * handling as far as a non-phone app can (system call
 * screen, history closed): ngfd VoIP ringtone (reader's tone, volume, silent
 * profile); mce "ringing" then "active" (mce forgets if app goes); lock screen
 * off, app forward, Decline/Answer notification for device-locked phones;
 * awake while up; missed-call notification with Call back.
 */
Item {
    id: center

    /// The call.
    readonly property alias call: call

    /// Its sound.
    readonly property alias audio: callAudio

    /// Under way: ringing, setting up, or live.
    readonly property bool busy: call.state !== "" && call.state !== "ended"
    /// Same, once both agreed to talk.
    readonly property bool inCall: center.busy && call.state !== "ringing"

    /// Last failure.
    property string errorMessage: ""

    /// Page stack from window; tests supply own.
    property var stack: null

    /// Page call shows on, while on stack.
    property Item page: null
    /// Call page before reader: not covered, not on its way out.
    readonly property bool pageUp: center.page !== null && center.page.leaving !== true
                                   && center.page.status !== PageStatus.Inactive

    /// Ended with its page not up: line says so for a moment.
    property bool endUnseen: false
    onPageUpChanged: if (center.pageUp) center.endUnseen = false

    /// Phone at ear (CallStage.qml); outlives call, till sensor says it left.
    property bool atEar: false

    /// Someone else calls: their band is on call page. Not if it is under others: those would go.
    readonly property int secondId: center.inCall ? call.second_id : 0
    onSecondIdChanged: {
        if (center.secondId > 0 && (center.page === null || center.page.leaving === true)) {
            center.show()
        }
    }

    /// Messages come to call's chat in this call, not seen there.
    property int unread: 0
    onInCallChanged: center.unread = 0
    /// Reader has newest of that chat before them (ConversationPage.qml).
    readonly property bool chatRead: {
        var top = center.stack !== null ? center.stack.currentPage : null
        return !!top && top.readerIsLooking === true && top.accountId === call.account_id
                && top.chatId === call.chat_id
    }
    onChatReadChanged: if (center.chatRead) center.unread = 0

    /// Wanted while last call's page leaves; pushed once gone, even if declined
    /// meanwhile (#110).
    property bool pageOwed: false

    /// Ringtone id playing (ngfd); 0 none.
    property int ringId: 0

    /// Ringtone picked (or timed out): mce may be told. Before, `voip_ringtone`
    /// beeps call-waiting (ngfd follows mce; #98).
    property bool ringSettled: false

    /// Fell back to `ringtone`, tried once.
    property bool ringFellBack: false

    /// Lock off once screen on, so page shows (#99).
    property bool unlockWanted: false

    /// Bring app forward. Window connects to `activate`.
    signal raise()

    /// Open chat from missed-call notification.
    signal chatRequested(int accountId, int chatId)

    Call {
        id: call
        objectName: "call"
        // Main lens: back camera.
        back_lenses: String(Settings.backLensLabels)
        own_link: Settings.callLink === true
        onRinging: center.ring()
        onEnded: center.over()
        onMissed: center.missed(account_id, chat_id, name, muted, told)
        onError: center.errorMessage = message
    }

    /// App not in front: camera let go (calls.rs `set_background`). Writable: tests.
    property bool away: Qt.application.state !== Qt.ApplicationActive
    /// Page up that opens phone's camera (window binds it): one camera at a time.
    property bool cameraTaken: false
    property bool cameraLent: false
    /// Lent, and engine and platform had their moment to let go.
    property bool cameraHanded: false
    /// That moment; goes on if call ends.
    property bool cameraDue: false
    readonly property bool cameraHeld: (center.inCall && call.camera)
                                       || (callAudio.held !== 0 && callAudio.heldLoud)
    readonly property bool cameraFree: center.cameraHanded
                                       || !(center.cameraHeld || center.cameraDue)
    onCameraTakenChanged: {
        center.cameraHanded = false
        center.cameraDue = center.cameraTaken && center.cameraHeld
        if (center.cameraTaken) {
            center.cameraLent = true
        }
        cameraMoves.restart()
    }
    Timer {
        id: cameraMoves
        objectName: "cameraMoves"
        // Engine closes camera 1.1-1.3 s after (OnePlus 6); asked sooner, page's camera dies at
        // first picture. Back: ScanView.qml unloads its own 1 s after.
        interval: center.cameraTaken ? 2000 : 1200
        onTriggered: {
            center.cameraHanded = center.cameraTaken && !callAudio.loanRefused
            center.cameraLent = center.cameraTaken
        }
    }
    readonly property bool cameraOff: center.away || center.cameraLent
    onCameraOffChanged: call.set_background(center.cameraOff)
    onAwayChanged: {
        if (!center.away) {
            // Call screen or line says it.
            overNote.withdraw()
        }
    }
    Component.onCompleted: call.set_background(center.cameraOff)

    /// Pictures on call screen.
    readonly property bool watching: center.busy && (call.local_video || call.remote_video
                                                 || call.camera_paused)

    Connections {
        target: core
        // Qt 5.6 handler syntax; see WelcomePage.qml.
        onCore_event: {
            call.handle_event(context_id, kind, payload_json)
            if (kind === "IncomingMsg" && center.inCall) {
                center.count(context_id, JSON.parse(payload_json))
            }
        }
        onStatus_changed: center.placeWaiting()
    }

    /// Call itself is a message too. camelCase, unlike call events.
    function count(accountId, message) {
        if (accountId === call.account_id && message.chatId === call.chat_id
                && message.msgId !== call.message_id && !center.chatRead) {
            center.unread += 1
        }
    }

    /// Chat list on screen (ChatListPage.qml); window binds it. Null none.
    property var chatList: null

    /// Call back tapped before core was up (tap started app). Null none.
    property var callWaiting: null
    function placeWaiting() {
        var wanted = center.callWaiting
        if (wanted !== null && core.status === "ready") {
            center.callWaiting = null
            center.place(wanted.accountId, wanted.chatId, wanted.video, wanted.dark)
        }
    }

    /// Reader opened that chat, or came back to it. Not as call screen leaves it: call missed
    /// meanwhile stays announced.
    function chatSeen(accountId, chatId) {
        if (center.page === null) {
            missedCalls.withdraw(accountId, chatId)
        }
    }

    /// `told`: core said it as a message too, which chat list notifies for its own profile.
    function missed(accountId, chatId, name, muted, told) {
        var list = center.chatList
        // Chat before reader, no call screen over it: row says it.
        var seen = center.page === null && list !== null && list.viewing(accountId, chatId)
        if (!muted && !seen && !(told && list !== null && list.announces(accountId, chatId))) {
            missedCalls.missed(accountId, chatId, name)
        }
    }

    /// Call chat (camera on if video, unless `dark`). False if in call already.
    function place(accountId, chatId, video, dark) {
        if (center.busy) {
            return false
        }
        center.placing = true
        if (!call.place(accountId, chatId, video === true, dark !== true)) {
            center.placing = false
            return false
        }
        center.show()
        return true
    }

    /// Take up call still ringing from its row, once core confirms.
    function pickUp(accountId, chatId, messageId) {
        if (center.busy) {
            center.show()
            return
        }
        call.pick_up(accountId, chatId, messageId)
    }

    /// Call placed, its page on the way: no line meanwhile (CallStage.qml).
    property bool placing: false

    /// Show call, page to front.
    function show() {
        if (!center.busy && call.state !== "ended") {
            return
        }
        if (center.page !== null && center.page.spent === true) {
            // Ended call's, under another page: would hide this one. Goes once reader is back at it.
            center.page.retire()
            center.pageOwed = true
            center.page = null
        } else if (center.page !== null && center.page.leaving === true) {
            // Last one's page still going: shown after.
            center.pageOwed = true
        } else if (!center.pageUp) {
            pushLater.restart()
        } else {
            center.placing = false
        }
    }

    /// Line tapped: to the call, or its end, if that says more; else line goes.
    function back() {
        if (center.busy || Calls.endIsNews(call.end_reason)) {
            center.show()
        } else {
            if (center.page !== null) {
                center.page.retire()
            }
            call.reset()
        }
    }

    /// From call page to its chat, call going on. Open below: back to it, else its unsent words
    /// are there twice (#555, #601). Pages that must stay (backup): call page just goes.
    function openChat() {
        if (center.stack === null || center.stack.busy === true) {
            return
        }
        var below = center.stack.previousPage(center.page)
        var there = below && below.holdsChat === true && below.accountId === call.account_id
                && below.chatId === call.chat_id
        if (there || center.chatList === null || !center.chatList.tapMayLeave()) {
            center.stack.pop()
        } else {
            center.chatList.showChat(call.account_id, call.chat_id)
        }
    }

    /// Call came in: ring and show.
    function ring() {
        center.unlockWanted = true
        center.raise()
        center.show()
        ringNote.ring()
        center.startRinging()
    }

    /// Ring with `voip_ringtone` (event for non-phone calls); repeats till stopped.
    function startRinging() {
        if (center.ringId !== 0) {
            return
        }
        center.ringFellBack = false
        // ngfd silent: mce told anyway, moment later (screen matters more).
        ringSettle.restart()
        center.play("voip_ringtone", {})
    }

    /// Play ringtone event; keep ngfd's number.
    function play(event, properties) {
        feedback.typedCall("Play", [
            { "type": "s", "value": event },
            { "type": "a{sv}", "value": properties }
        ], function (id) {
            center.settleRing()
            if (call.state !== "ringing") {
                // Stopped before ngfd answered: stop now.
                center.stopRinging(id)
            } else if (id !== 0) {
                // Same person called anew before ngfd answered: two play, later one stays.
                center.stopRinging()
                center.ringId = id
            } else if (center.ringId === 0) {
                // Refused: no such event.
                center.fallBack()
            }
        }, function () {
            center.settleRing()
        })
    }

    /// Phone's `ringtone` (voicecall, non-SIM calls) when `voip_ringtone` fails.
    /// Once per call.
    function fallBack() {
        if (center.ringFellBack || call.state !== "ringing") {
            return
        }
        center.ringFellBack = true
        center.ringId = 0
        center.play("ringtone", { "type": "voip" })
    }

    /// ngfd settled ringtone: mce may be told. Late answer not next call's.
    function settleRing() {
        ringSettle.stop()
        if (call.state === "ringing") {
            center.ringSettled = true
        }
    }

    Timer {
        id: ringSettle
        objectName: "ringSettle"
        interval: 1000
        onTriggered: center.settleRing()
    }

    /// Stop ringtone, playing or named.
    function stopRinging(id) {
        var which = id !== undefined ? id : center.ringId
        if (id === undefined) {
            center.ringId = 0
        }
        if (which !== 0) {
            feedback.typedCall("Stop", [{ "type": "u", "value": which }],
                               function () {}, function () {})
        }
    }

    function answer() {
        center.raise()
        center.show()
        call.answer()
    }

    function decline() {
        call.hang_up()
    }

    /// Call over: ringing stops.
    function over() {
        center.stopRinging()
        ringNote.withdraw()
        center.endUnseen = !center.pageUp && !pushLater.running && !center.pageOwed
        if ((center.away || call.next_rings) && Calls.endIsNews(call.end_reason) && Settings.notificationsEnabled !== false) {
            overNote.say()
        }
    }

    // Waits for reader. Page under others says it itself once back.
    Timer {
        objectName: "endSaid"
        interval: Calls.endIsNews(call.end_reason) ? 10000 : 4000
        running: center.endUnseen && !center.away && !center.atEar
        onTriggered: {
            center.endUnseen = false
            if (center.page === null) {
                call.reset()
            }
        }
    }

    // Pushed when stack takes it (mid-transition push refused, stderr only). See
    // PendingNavigation.qml.
    Timer {
        id: pushLater
        objectName: "pushLater"
        interval: 50
        repeat: true
        triggeredOnStart: true
        onTriggered: {
            if (center.stack === null || center.pageUp || call.state === "") {
                pushLater.stop()
                center.placing = false
                return
            }
            if (center.stack.busy === true) {
                return
            }
            pushLater.stop()
            // Under other pages.
            if (center.page !== null) {
                center.stack.pop(center.page)
                center.placing = false
                return
            }
            center.pageOwed = false
            var shown = center.stack.push(Qt.resolvedUrl("../pages/CallPage.qml"),
                                          { call: call, audio: callAudio,
                                            center: center })
            if (shown) {
                center.page = shown
            }
            center.placing = false
        }
    }

    // Forgotten when gone; next call pushes own.
    Connections {
        target: center.page
        ignoreUnknownSignals: true
        onDestroyed: center.page = null
    }

    // Pushed now if came in during old page's exit, also for calls ended
    // meanwhile. Gone page reads null here whether or not handler above ran.
    onPageChanged: {
        if (center.page === null && (center.pageOwed || (center.busy && !center.inCall))) {
            center.pageOwed = false
            if (center.busy || call.state === "ended") {
                // Not `show`: `pageUp` may still be the gone page's.
                pushLater.restart()
            }
        }
    }

    Connections {
        target: call
        // Qt 5.6 handler syntax; see WelcomePage.qml.
        onState_changed: {
            if (call.state !== "ended") {
                center.endUnseen = false
            }
            if (call.state !== "ringing") {
                // Answered, declined or gone: ringtone stops.
                center.stopRinging()
                ringNote.withdraw()
                ringSettle.stop()
                center.ringSettled = false
                center.unlockWanted = false
                if (center.busy) {
                    // Called back, or answered this time.
                    missedCalls.withdraw(call.account_id, call.chat_id)
                    overNote.withdraw()
                }
            } else {
                // Taken from row: shown, no ring.
                center.show()
            }
        }
        // Caller read after ring starts; shown once known.
        onCall_changed: ringNote.name()
    }

    // ngfd (system bus): sounds, vibration, lights; any app may ask.
    DBusInterface {
        id: feedback
        objectName: "feedback"
        bus: DBus.SystemBus
        service: "com.nokia.NonGraphicFeedback1.Backend"
        path: "/com/nokia/NonGraphicFeedback1"
        iface: "com.nokia.NonGraphicFeedback1"
        signalsEnabled: true

        // ngfd Status 0 = failed: VoIP ringing falls back to phone ringtone. `rc`
        // prefix: QML function can't start capital; `status` is a property.
        function rcStatus(id, status) {
            if (status === 0 && id !== 0 && id === center.ringId) {
                center.fallBack()
            }
        }
    }

    /// mce state: "ringing", "active" (call up), else "none".
    readonly property string mceState: call.state === "ringing"
                                       ? (center.ringSettled ? "ringing" : "none")
                                       : center.busy ? "active" : "none"
    /// mce told anything; app start's "none" not sent.
    property bool mceTold: false

    onMceStateChanged: {
        if (center.mceState === "none" && !center.mceTold) {
            return
        }
        center.mceTold = true
        mce.typedCall("req_call_state_change", [
            { "type": "s", "value": center.mceState },
            { "type": "s", "value": "normal" }
        ], function () {}, function () {})
        if (center.mceState === "ringing") {
            // Already lit: mce says nothing more.
            mce.typedCall("get_display_status", [], function (status) {
                center.displayIs(status)
            }, function () {})
        }
    }

    /// Screen state per mce. On while ringing: lock screen off (else page covered;
    /// #99), only once mce lit it, so pocket phone stays locked. mce relocks when
    /// over. Device lock (code, fingerprint) untouched: page waits behind it.
    function displayIs(status) {
        if (status !== "on" || !center.unlockWanted || call.state !== "ringing") {
            return
        }
        center.unlockWanted = false
        mce.typedCall("req_tklock_mode_change", [
            { "type": "s", "value": "unlocked" }
        ], function () {}, function () {})
        center.raise()
    }

    // mce (system bus): display, lock, proximity.
    DBusInterface {
        id: mce
        objectName: "mce"
        bus: DBus.SystemBus
        service: "com.nokia.mce"
        path: "/com/nokia/mce/request"
        iface: "com.nokia.mce.request"
    }

    // mce signals: screen going on for ringing call.
    DBusInterface {
        objectName: "mceSignals"
        bus: DBus.SystemBus
        service: "com.nokia.mce"
        path: "/com/nokia/mce/signal"
        iface: "com.nokia.mce.signal"
        signalsEnabled: true

        function display_status_ind(status) {
            center.displayIs(status)
        }
    }

    // Call sound: earpiece (voice), loudspeaker (video), or switch. Held from
    // carry-sound till over; page waits (CallPage.qml).
    CallAudio {
        id: callAudio
        objectName: "callAudio"
        // Closing: its sound plays on call's route.
        talking: (center.busy && call.state !== "ringing") || call.closing
        ringing: call.state === "ringing"
        video: call.has_video
        watching: center.watching
        appId: call.audio_id()
        cameraAside: center.cameraLent
        // Refused: page waits. Over: platform needs its moment from here.
        onLoanRefusedChanged: {
            center.cameraHanded = false
            center.cameraDue = center.cameraTaken
            cameraMoves.restart()
        }
        micKnown: micWatch.known
        micOpen: micWatch.open
        onMicWantedChanged: call.set_microphone(callAudio.micWanted)
    }

    // Mic open (PulseAudio)? Call sound waits on it. Connected only then.
    MicWatch {
        id: micWatch
        objectName: "micWatch"
        active: callAudio.talking || callAudio.open
    }

    // Awake while call up: suspend takes call's sound. Lit while ringing.
    KeepAlive {
        objectName: "callKeepAlive"
        enabled: center.busy || call.closing
    }

    // Lit while pictures on (no touch in video call), app in front.
    DisplayBlanking {
        objectName: "callDisplay"
        preventBlanking: call.state === "ringing" || (center.watching && !center.away)
    }

    // Picture over another page, sound on earpiece: hand that moves it is no ear.
    HandGuard {
        objectName: "handGuard"
        inCall: center.inCall
        // By switch: holds while camera is lent or paused too.
        wanted: !center.pageUp && !callAudio.speaker && !callAudio.elsewhere
                && (call.camera || call.remote_video)
        away: center.away
    }

    // Notification taps. Own path under chat notifications' name (NotifierTaps.qml):
    // neither drops other's calls.
    DBusAdaptor {
        objectName: "callAdaptor"
        path: "/call"
        iface: "piirit.piirit.Call"
        xml: "  <interface name=\"piirit.piirit.Call\">\n" +
             "    <method name=\"show\"/>\n" +
             "    <method name=\"answer\"/>\n" +
             "    <method name=\"decline\"/>\n" +
             "    <method name=\"showChat\">\n" +
             "      <arg name=\"accountId\" type=\"i\" direction=\"in\"/>\n" +
             "      <arg name=\"chatId\" type=\"i\" direction=\"in\"/>\n" +
             "    </method>\n" +
             "    <method name=\"callAgain\">\n" +
             "      <arg name=\"accountId\" type=\"i\" direction=\"in\"/>\n" +
             "      <arg name=\"chatId\" type=\"i\" direction=\"in\"/>\n" +
             "      <arg name=\"video\" type=\"b\" direction=\"in\"/>\n" +
             "      <arg name=\"dark\" type=\"b\" direction=\"in\"/>\n" +
             "    </method>\n" +
             "    <method name=\"callBack\">\n" +
             "      <arg name=\"accountId\" type=\"i\" direction=\"in\"/>\n" +
             "      <arg name=\"chatId\" type=\"i\" direction=\"in\"/>\n" +
             "    </method>\n" +
             "  </interface>\n"

        function show() {
            center.raise()
            center.show()
        }
        function answer() {
            center.answer()
        }
        function decline() {
            center.decline()
        }
        function showChat(accountId, chatId) {
            center.raise()
            if (!center.inCall && center.duringCall(accountId, chatId)) {
                return
            }
            missedCalls.withdraw(accountId, chatId)
            center.chatRequested(accountId, chatId)
        }
        function callAgain(accountId, chatId, video, dark) {
            center.raise()
            if (center.busy) {
                center.show()
                return
            }
            center.callWaiting = { accountId: accountId, chatId: chatId, video: video, dark: dark }
            center.placeWaiting()
        }
        function callBack(accountId, chatId) {
            center.raise()
            if (center.duringCall(accountId, chatId)) {
                return
            }
            missedCalls.withdraw(accountId, chatId)
            center.callWaiting = { accountId: accountId, chatId: chatId }
            center.placeWaiting()
        }
    }

    /// Call under way: its screen shown, tapped notification kept for after.
    function duringCall(accountId, chatId) {
        if (center.busy) {
            missedCalls.keep(accountId, chatId)
            center.show()
        }
        return center.busy
    }

    /// One remote action on own object.
    function action(name, label, method, args) {
        return {
            "name": name,
            "displayName": label,
            "service": "piirit.piirit",
            "path": "/call",
            "iface": "piirit.piirit.Call",
            "method": method,
            "arguments": args
        }
    }

    // Ringing call on lock screen. Critical: only urgency through previews. No
    // category, no sound (ngfd rings).
    Notification {
        id: ringNote
        objectName: "ringNote"
        appName: "Piirit"
        appIcon: "harbour-piirit"
        // By name: Qt 5.6 checks enum-bound number against names, refuses file
        // (and window with it).
        urgency: Notification.Critical

        /// Published, not taken down.
        property bool up: false

        function ring() {
            ringNote.summary = call.peer_name
            // Phone or camera first: says kind before read.
            ringNote.body = call.has_video ? "🎥 " + qsTr("Incoming video call")
                                           : "📞 " + qsTr("Incoming call")
            ringNote.previewSummary = ringNote.summary
            ringNote.previewBody = ringNote.body
            ringNote.timestamp = new Date()
            ringNote.remoteActions = [
                center.action("default", "", "show", []),
                center.action("decline", qsTr("Decline"), "decline", []),
                center.action("answer", qsTr("Answer"), "answer", [])
            ]
            ringNote.up = true
            ringNote.publish()
        }

        /// Caller's name once known; raised without.
        function name() {
            if (!ringNote.up || ringNote.summary === call.peer_name) {
                return
            }
            ringNote.summary = call.peer_name
            ringNote.previewSummary = ringNote.summary
            ringNote.publish()
        }

        function withdraw() {
            ringNote.up = false
            ringNote.close()
        }
    }

    // Call broke off or did not come about; app not in front, or next call has the screen. Quiet:
    // reader was in it.
    Notification {
        id: overNote
        objectName: "overNote"
        appName: "Piirit"
        appIcon: "harbour-piirit"

        property bool up: false

        function say() {
            var why = "📞 " + Calls.ended(call.end_reason)
            // 2: no names, as Notifier.qml's.
            var named = Settings.notificationDetail < 2
            overNote.summary = named ? call.peer_name : why
            overNote.body = named ? why : ""
            overNote.previewSummary = overNote.summary
            overNote.previewBody = overNote.body
            overNote.timestamp = new Date()
            overNote.remoteActions = [
                center.action("default", "", "show", []),
                center.action("callAgain", qsTranslate("CallOver", "Call again"), "callAgain",
                              [call.account_id, call.chat_id, call.has_video, !call.camera])
            ]
            overNote.up = true
            overNote.publish()
        }

        function withdraw() {
            if (overNote.up) {
                overNote.up = false
                overNote.close()
            }
        }
    }

    MissedCalls {
        id: missedCalls
        objectName: "missedCalls"
        calls: center
        word: qsTr("Missed call")
        callBackWord: qsTr("Call back")
    }
}
