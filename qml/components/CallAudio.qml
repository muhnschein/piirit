import QtQuick 2.0
import Nemo.DBus 2.0

/*
 * Call sound: earpiece (voice), loudspeaker (video, or pictures come on unless
 * reader switched; as reference clients), headset/Bluetooth (unswitchable).
 * Reader switch holds for call; busy until mic back.
 *
 * Sailfish: moving sound while call mic open kills PulseAudio (Gecko/cubeb
 * pins mic; policy asserts every call stream moved, policy-group.c
 * start_move_group). Restarted, it forgets call streams; a few crashes and
 * systemd gives up (no sound till manual restart). Headset plugged mid-call
 * too; unpreventable. So never move while mic may be open (`open`):
 * - call set acquired before mic opens (`ready`, CallView.allowed);
 * - switch: page stops mic (`micWanted`); move once MicWatch sees no
 *   recording stream (`micKnown`, `micOpen`); page reopens mic;
 * - call over: set returned once mic shut.
 * Watcher can't tell: stopped mic counts shut after a few seconds.
 *
 * Set: class `aliencall` (Sailfish non-phone call) on ohm resource manager:
 * earpiece or headset first; with video playback: loudspeaker; other music
 * pauses. ohm drops sets with app's bus connection (crash restores routing).
 * Refused, no manager, or no id: loudspeaker for good.
 *
 * Naming set (registered only): app's streams (Call.audio_id) join policy
 * group `call`, pinned to low-latency output; route's group plays through
 * media output (OnePlus 6: 170 ms held, vs 42). Own set: stream group becomes
 * owner group, and owner `call` silences alarms, ringtones.
 *
 * Policy keeps one stream rule per app (module 14.2.50), unregister drops it; Qt's player sets
 * its own (group `player`) once. So call over: naming set hands streams to `player`, stays till
 * next call. Without: sounds started after call land in `othermedia`, muted.
 *
 * Ringing: set class `ringtone`, no streams (ngfd rings), moves nothing of
 * app's. Released after; answered call's set acquired first: music stays off.
 */
Item {
    id: audio

    /// Sound live: placed or answered, not over.
    property bool talking: false

    /// Call ringing here.
    property bool ringing: false

    /// Placed or answered with pictures.
    property bool video: false

    /// Pictures on screen.
    property bool watching: false

    /// Policy stream id (Call.audio_id); none: nothing asked.
    property string appId: ""

    /// Mic watcher knows; recording open (MicWatch.known, .open).
    property bool micKnown: false
    property bool micOpen: false

    /// Sound meant for loudspeaker.
    property bool speaker: false

    /// Page opens phone's camera, which gets nothing while call has video playback (shared
    /// neither). Lent then, route manager's `speaker` keeping sound where it is: mic stays open.
    property bool cameraAside: false
    property bool lent: false
    /// Not lent though asked: page's camera would get nothing, silently.
    property bool loanRefused: false
    /// Route manager's `speaker`: asked for with this loan; sent, not taken back yet.
    property bool keeping: false
    property bool routeKept: false

    /// Reader switched this call: pictures stop deciding.
    property bool chosen: false

    /// Sound on headset or paired device; switch can't move it.
    property bool elsewhere: false

    /// Set refused or no id: loudspeaker for good.
    property bool denied: false

    /// Sound routed: page may come up (CallView.allowed). Till call over.
    property bool ready: false

    /// Page may hold mic: not while sound moves, not before routed.
    property bool micWanted: false

    /// Mic may be open (page had it, not surely shut). Nothing sent meanwhile.
    property bool open: false

    /// Switch in progress: tap until mic back.
    property bool switching: false

    /// Switchable: sound on phone, under call's set, mic seen shut.
    readonly property bool switchable: talking && !denied && !elsewhere && !switching && !cameraAside
                                       && (micKnown || !open)

    /// Held set number; 0 none.
    property int held: 0

    /// Naming set number (streams' group); 0 none. Lives as long as `held`.
    property int named: 0

    /// Last call's naming set, streams in group `player`; 0 none.
    property int parked: 0

    /// Naming set's number: call set's plus this.
    readonly property int namingBase: 65536

    /// Held set has video playback (loudspeaker).
    property bool heldLoud: false

    /// Ringing set number; 0 none.
    property int ringHeld: 0

    /// Ringing set refused: not asked again this ring.
    property bool ringRefused: false

    /// Last set number (manager keys sets by client + number).
    property int count: 0

    /// Last request number; manager answers by it.
    property int reqno: 0

    /// Queue, oldest first: `{ id, method, args }`.
    property var queue: []

    /// Message sent, answer pending.
    property bool waiting: false

    // libresource (res-msg.h, res-types.h): message types, resources.
    readonly property int msgRegister: 0
    readonly property int msgUnregister: 1
    readonly property int msgUpdate: 2
    readonly property int msgAcquire: 3
    readonly property int msgRelease: 4
    readonly property int msgAudio: 7
    readonly property int audioPlayback: 1
    readonly property int videoPlayback: 2

    // Route types, ohm-ext/route.h.
    readonly property int routeBuiltin: 4
    readonly property int routeWired: 8
    readonly property int routeWireless: 16

    // After acquire: policy moves sound before mic opens (ohm answers, then
    // tells PulseAudio).
    Timer {
        id: settling
        objectName: "settling"
        interval: 500
        onTriggered: {
            if (audio.talking && !audio.open && !audio.waiting && audio.queue.length === 0) {
                audio.letIn()
            }
        }
    }

    // Watcher: mic shut, and again moment later (streams just opening).
    Timer {
        id: quieting
        objectName: "quieting"
        interval: 300
        onTriggered: {
            if (audio.quiet()) {
                audio.open = false
                audio.settle()
            }
        }
    }

    // No mic-shut signal: time after stop till surely shut (engine stops off
    // event loop on teardown).
    Timer {
        id: shutting
        objectName: "shutting"
        interval: 3000
        onTriggered: {
            if (audio.told() && !audio.micKnown) {
                audio.open = false
                audio.settle()
            }
        }
    }

    // Max wait for policy before page up. Silent: call goes on; unsent waits
    // for call over.
    Timer {
        id: patience
        objectName: "patience"
        interval: 5000
        onTriggered: {
            if (audio.talking && !audio.ready) {
                audio.letIn()
            }
        }
    }

    // Ring over: checked once state settles (answered call's set first).
    Timer {
        id: ringOver
        objectName: "ringOver"
        interval: 0
        onTriggered: audio.settle()
    }

    // Switch limit (mic not shutting, policy silent, mic not back): mic back,
    // sound stays.
    Timer {
        id: stalled
        objectName: "stalled"
        interval: 5000
        onTriggered: audio.giveUp()
    }

    /// Switch: loudspeaker or not.
    function choose(loud) {
        if (!audio.switchable) {
            return
        }
        audio.chosen = true
        audio.speaker = loud
    }

    onTalkingChanged: {
        settling.stop()
        stalled.stop()
        audio.switching = false
        audio.micWanted = false
        if (audio.talking) {
            audio.chosen = false
            audio.denied = audio.appId.length === 0
            audio.speaker = audio.video || audio.watching || audio.denied
            patience.restart()
            audio.lookAtRoute()
        } else {
            patience.stop()
            audio.ready = false
        }
        audio.look()
        audio.settle()
    }

    onRingingChanged: {
        if (audio.ringing) {
            ringOver.stop()
            audio.ringRefused = false
            audio.settle()
        } else {
            ringOver.restart()
        }
    }

    onWatchingChanged: {
        if (audio.watching && audio.talking && !audio.chosen) {
            audio.speaker = true
        }
    }

    onSpeakerChanged: audio.settle()
    onCameraAsideChanged: {
        audio.lend(true)
        audio.pump()
    }
    onMicKnownChanged: audio.look()
    onMicOpenChanged: {
        if (audio.micOpen && audio.switching && audio.open && audio.micWanted) {
            audio.switching = false
            stalled.stop()
        }
        audio.look()
    }

    /// Mic told to go: call over or sound moving.
    function told() {
        return audio.open && !(audio.talking && audio.micWanted)
    }

    /// Told to go, and gone (PulseAudio).
    function quiet() {
        return audio.told() && audio.micKnown && !audio.micOpen
    }

    /// Wait for mic shut.
    function look() {
        if (audio.quiet()) {
            if (!quieting.running) {
                quieting.start()
            }
        } else {
            quieting.stop()
        }
        if (audio.told() && !audio.micKnown) {
            if (!shutting.running) {
                shutting.start()
            }
        } else {
            shutting.stop()
        }
    }

    /// Page may have mic: nothing sent.
    function letIn() {
        patience.stop()
        audio.open = true
        audio.ready = true
        audio.micWanted = true
        audio.look()
    }

    /// Call set wanted (none once over; mic may be open: page told first). Ring
    /// set while ringing.
    function settle() {
        if (audio.open) {
            if (audio.talking && audio.ready && audio.held !== 0
                    && audio.heldLoud !== audio.speaker && !audio.switching) {
                audio.startSwitch()
            }
            return
        }
        if (!audio.talking) {
            audio.letGo()
        } else if (audio.held === 0) {
            if (!audio.denied && audio.appId.length > 0) {
                audio.hold()
            }
        } else if (audio.heldLoud !== audio.speaker) {
            audio.change()
        }
        audio.ring()
        audio.pump()
    }

    /// Ring set while ringing; call's set queued first.
    function ring() {
        if (audio.ringing) {
            if (audio.ringHeld === 0 && !audio.ringRefused && audio.appId.length > 0) {
                audio.count += 1
                var id = audio.count
                audio.ringHeld = id
                audio.send(id, "register",
                           audio.record(audio.msgRegister, id, "ringtone", audio.audioPlayback))
                audio.send(id, "acquire", audio.plain(audio.msgAcquire, id))
            }
        } else if (!ringOver.running) {
            audio.letGoRing()
        }
    }

    /// Page stops mic, then sound moves. No watcher: sound stays.
    function startSwitch() {
        if (!audio.micKnown) {
            audio.speaker = audio.heldLoud
            return
        }
        audio.switching = true
        audio.micWanted = false
        stalled.restart()
        audio.look()
    }

    /// Failed switch: mic back, switch shows sound as is.
    function giveUp() {
        if (!audio.switching) {
            return
        }
        audio.switching = false
        if (!audio.talking) {
            return
        }
        if (audio.open) {
            audio.speaker = audio.heldLoud
            audio.micWanted = true
            audio.look()
        } else {
            audio.letIn()
        }
    }

    /// Name streams (naming set, registered only), then acquire call set.
    function hold() {
        audio.unpark()
        audio.count += 1
        var id = audio.count
        var naming = audio.namingBase + id
        audio.named = naming
        audio.send(naming, "register",
                   audio.record(audio.msgRegister, naming, "aliencall", audio.audioPlayback))
        audio.nameStreams(naming, "call")
        audio.held = id
        audio.heldLoud = audio.speaker
        audio.send(id, "register",
                   audio.record(audio.msgRegister, id, "aliencall", audio.callResources()))
        audio.send(id, "acquire", audio.plain(audio.msgAcquire, id))
        audio.lend(false)
    }

    /// Video playback added or dropped; acquire again.
    function change() {
        var id = audio.held
        audio.heldLoud = audio.speaker
        if (!audio.lend(false)) {
            audio.update(id, false)
        }
    }

    /// Video playback to camera page, or back from it. `still`: sound stays where it is, so sent
    /// with mic open too. False: nothing to do.
    function lend(still) {
        audio.loanRefused = false
        var lent = audio.held !== 0 && audio.heldLoud && audio.cameraAside
        if (lent === audio.lent) {
            return false
        }
        audio.lent = lent
        var id = audio.held
        if (lent && !audio.elsewhere) {
            // On headset it would take sound from there.
            audio.keeping = true
            audio.sendRoute(id, "Enable", still)
        }
        audio.update(id, still)
        if (!lent && audio.keeping) {
            audio.keeping = false
            audio.sendRoute(id, "Disable", still)
        }
        return true
    }

    function update(id, still) {
        audio.send(id, "update",
                   audio.record(audio.msgUpdate, id, "aliencall", audio.callResources()), still)
        audio.send(id, "acquire", audio.plain(audio.msgAcquire, id), still)
    }

    /// App's streams from now on in policy group (those in `othermedia` too).
    function nameStreams(naming, group) {
        audio.send(naming, "audio", [
            { "type": "i", "value": audio.msgAudio },
            { "type": "u", "value": naming },
            { "type": "u", "value": audio.next() },
            { "type": "s", "value": group },
            { "type": "s", "value": audio.appId },
            // "*" matches all.
            { "type": "s", "value": "media.name" },
            { "type": "i", "value": 0 },
            { "type": "s", "value": "*" }
        ])
    }

    /// Release call set, then streams back to `player`.
    function letGo() {
        if (audio.held === 0) {
            return
        }
        var id = audio.held
        audio.held = 0
        audio.lent = false
        audio.loanRefused = false
        audio.keeping = false
        audio.parked = audio.named
        audio.named = 0
        audio.drop(id)
        if (audio.routeKept) {
            audio.sendRoute(id, "Disable", false)
        }
        audio.queue = audio.queue.filter(function (message) {
            return message.id !== audio.parked || message.method !== "audio"
        })
        audio.nameStreams(audio.parked, "player")
    }

    /// Release last call's naming set.
    function unpark() {
        var id = audio.parked
        audio.parked = 0
        audio.drop(id)
    }

    /// Release ring set.
    function letGoRing() {
        var id = audio.ringHeld
        audio.ringHeld = 0
        audio.drop(id)
    }

    /// Release set `id`: release then unregister (libresource style). Queued
    /// messages dropped; these go after one already out (pending register
    /// answered first).
    function drop(id) {
        if (id === 0) {
            return
        }
        audio.queue = audio.queue.filter(function (message) {
            return message.id !== id
        })
        audio.send(id, "release", audio.plain(audio.msgRelease, id))
        audio.send(id, "unregister", audio.plain(audio.msgUnregister, id))
    }

    /// Queue message about set `id`; `still`: moves no sound.
    function send(id, method, args, still) {
        audio.queue = audio.queue.concat([{ "id": id, "method": method, "args": args,
                                            "still": still === true, "to": manager }])
    }

    /// Same, for route manager: its `speaker`.
    function sendRoute(id, method, still) {
        audio.queue = audio.queue.concat([{ "id": id, "method": method,
                                            "args": [{ "type": "s", "value": "speaker" }],
                                            "still": still, "to": routes }])
    }

    /// Send oldest once earlier answered (as libresource): manager answers
    /// register after asking bus, refuses other ops before. Nothing that moves sound
    /// while mic may be open. Queue empty in call: `letIn` mic.
    function pump() {
        if (audio.waiting
                || (audio.open && !(audio.queue.length > 0 && audio.queue[0].still))) {
            return
        }
        if (audio.queue.length === 0) {
            if (audio.talking) {
                settling.restart()
            }
            return
        }
        var message = audio.queue[0]
        audio.queue = audio.queue.slice(1)
        audio.waiting = true
        if (message.method === "Enable") {
            audio.routeKept = true
        }
        message.to.typedCall(message.method, message.args, function (kind, setId, number, errcod) {
            audio.waiting = false
            if (message.method === "Disable") {
                audio.routeKept = false
            }
            if (typeof errcod === "number" && errcod !== 0) {
                audio.refused(message.id)
            }
            audio.pump()
        }, function () {
            audio.waiting = false
            if (message.method === "Enable") {
                audio.stay()
            } else if (message.to === manager) {
                audio.refused(message.id)
            }
            audio.pump()
        })
    }

    /// Refused or no manager: release sets, loudspeaker for good. Only if still
    /// held: refusal may be for a released set. Unnamed streams under call set
    /// would be paused as other music: naming refused counts the same.
    function refused(id) {
        if (id === audio.held || id === audio.named) {
            var naming = audio.named
            audio.letGo()
            if (id === naming) {
                audio.unpark()
            }
            audio.denied = true
            audio.speaker = true
        } else if (id === audio.ringHeld) {
            // Music plays on through ring.
            audio.letGoRing()
            audio.ringRefused = true
        }
    }

    /// No `speaker` at route manager: lending would move sound. Not done, page's camera stays
    /// off. Mic shut: switch to loudspeaker was under way, sent without the loan.
    function stay() {
        audio.routeKept = false
        audio.keeping = false
        audio.lent = false
        audio.loanRefused = audio.held !== 0 && audio.heldLoud && audio.cameraAside
        audio.queue = audio.queue.filter(function (message) {
            return message.id !== audio.held
                    || (message.method !== "update" && message.method !== "acquire"
                        && message.method !== "Disable")
        })
        if (audio.held !== 0 && !audio.open) {
            audio.update(audio.held, false)
        }
    }

    function next() {
        audio.reqno += 1
        return audio.reqno
    }

    /// Call set wants video playback (loudspeaker).
    function callResources() {
        return audio.heldLoud && !audio.lent ? audio.audioPlayback | audio.videoPlayback : audio.audioPlayback
    }

    /// Register or update: resources, class, requester.
    function record(type, id, klass, resources) {
        return [
            { "type": "i", "value": type },
            { "type": "u", "value": id },
            { "type": "u", "value": audio.next() },
            // Mandatory: no set beats one whose route policy won't give.
            { "type": "u", "value": resources },
            { "type": "u", "value": 0 },
            { "type": "u", "value": 0 },
            { "type": "u", "value": 0 },
            { "type": "s", "value": audio.appId },
            { "type": "s", "value": klass },
            { "type": "u", "value": 0 }
        ]
    }

    /// Acquire, release or unregister: set alone.
    function plain(type, id) {
        return [
            { "type": "i", "value": type },
            { "type": "u", "value": id },
            { "type": "u", "value": audio.next() }
        ]
    }

    /// Sound on headset or paired device.
    function lookAtRoute() {
        routes.typedCall("ActiveRoutes", [], function (sink, sinkType) {
            audio.elsewhere = typeof sinkType === "number" && !(sinkType & audio.routeBuiltin)
                    && (sinkType & (audio.routeWired | audio.routeWireless)) !== 0
        }, function () {})
    }

    // ohm resource manager, system bus. Needs Audio permission.
    DBusInterface {
        id: manager
        objectName: "resourceManager"
        bus: DBus.SystemBus
        service: "org.maemo.resource.manager"
        path: "/org/maemo/resource/manager"
        iface: "org.maemo.resource.manager"
    }

    // ohm route manager: current sound route. Read only.
    DBusInterface {
        id: routes
        objectName: "routes"
        bus: DBus.SystemBus
        service: "org.nemomobile.Route.Manager"
        path: "/org/nemomobile/Route/Manager"
        iface: "org.nemomobile.Route.Manager"
        signalsEnabled: true

        // AudioRouteChanged; `rc` prefix: QML functions can't start capital.
        function rcAudioRouteChanged(name, type) {
            if (audio.talking) {
                audio.lookAtRoute()
            }
        }
    }

    // Exit: nothing sent while mic may be open; ohm drops set when connection
    // goes, after own streams. Else send now unanswered: unregister overtaking
    // pending register still drops set.
    Component.onDestruction: {
        if (audio.open) {
            return
        }
        audio.letGo()
        audio.unpark()
        audio.letGoRing()
        var left = audio.queue
        audio.queue = []
        for (var i = 0; i < left.length; i++) {
            left[i].to.typedCall(left[i].method, left[i].args, function () {}, function () {})
        }
    }
}
