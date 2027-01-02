import QtQuick 2.0
import Sailfish.WebView 1.0
import Sailfish.WebEngine 1.0

/*
 * Call media page: upstream calls-webapp, served on loopback (call_host.rs),
 * run by browser engine (peer connection, codecs, echo cancel). Own component:
 * `Sailfish.WebView` missing on some releases, only this breaks. Decides
 * nothing about the call; only how engine treats the page.
 */
Item {
    id: root

    WebScale {}

    /// Call page URL.
    property string url: ""

    /// Page on screen, app in front.
    property bool shown: true

    /// How page is turned.
    property int orientation: Qt.PortraitOrientation

    /// Call up: page runs shown or not.
    property bool holding: false

    /// Page drawn once.
    readonly property bool loaded: view.loaded

    /// Page up once call sound routed (CallAudio.ready): earlier, mic opens
    /// before sound moves, killing sound server (CallAudio.qml). Up page stays.
    property bool allowed: true

    /// Target URL, once mic granted. Set, not bound: grant first.
    property string target: ""

    /// Page address: `127.0.0.1:port`.
    function authorityOf(where) {
        var at = ("" + where).indexOf("//")
        if (at < 0) {
            return ""
        }
        var rest = ("" + where).substring(at + 2)
        var slash = rest.indexOf("/")
        return slash < 0 ? rest : rest.substring(0, slash)
    }

    /// Put view back if page navigates; holds mic, so stays. As WebxdcPage.qml.
    function keepInside() {
        var here = root.authorityOf(view.url)
        var ours = root.authorityOf(root.target)
        if (ours.length === 0 || here.length === 0 || here === ours) {
            return
        }
        view.stop()
        view.url = Qt.binding(function () { return root.target })
    }

    /// Origin granted mic and camera while held.
    property string granted: ""

    /// Device grants. Camera opens only when switched on (call_video.js); grant
    /// keeps switch from prompting.
    readonly property var devices: ["microphone", "camera"]

    /// Grant page mic and camera before it asks. Engine prompts per origin, new
    /// port each call ("remember" fails); reader consented already. Session
    /// grant, revoked at end. Origin only: engine-wide hits webxdc apps too.
    function grant(origin) {
        if (root.granted === origin) {
            return
        }
        root.revoke()
        if (origin.length === 0) {
            return
        }
        for (var i = 0; i < root.devices.length; i++) {
            WebEngine.notifyObservers("embedui:perms", {
                "msg": "add",
                "uri": "http://" + origin,
                "type": root.devices[i],
                // ALLOW_ACTION: session only.
                "permission": 1,
                "expireType": 1
            })
        }
        root.granted = origin
    }

    function revoke() {
        if (root.granted.length === 0) {
            return
        }
        for (var i = 0; i < root.devices.length; i++) {
            WebEngine.notifyObservers("embedui:perms", {
                "msg": "remove",
                "uri": "http://" + root.granted,
                "type": root.devices[i]
            })
        }
        root.granted = ""
    }

    /// Engine's audio callback latency, frames. Engine queues mic sound in buffer of 8x
    /// this and never drains it: usual 1200 (25 ms at 48 kHz) held voice ~135 ms, stalls
    /// added more for good (#301). Sound server buffers held at 50 ms (call_host.rs).
    readonly property int callLatency: 256
    readonly property int usualLatency: 1200

    /// Time engine looks for a route, ms. Its 5 s end a call whose answer, by mail, needs over
    /// 11 s. Past calls.rs `limit`, which ends call instead. Read once, by first call; no one
    /// else's: not put back.
    readonly property int patience: 100000

    /// Latency set for call; put back at end: engine-wide, hits webxdc apps too.
    property bool tuned: false

    function tune(frames) {
        WebEngineSettings.setPreference("media.cubeb_latency_mtg_frames", frames,
                                        WebEngineSettings.IntPref)
    }

    /// Grant origin, then point view. Not before engine up (event loop after first
    /// import, i.e. first call): earlier requests dropped with warning, call opens
    /// on mic prompt.
    function go() {
        if (!WebEngine.isInitialized()) {
            return
        }
        var where = root.allowed ? root.url : ""
        root.grant(root.authorityOf(where))
        if (where.length > 0) {
            WebEngineSettings.setPreference("media.peerconnection.ice.trickle_grace_period",
                                            root.patience, WebEngineSettings.IntPref)
            root.tune(root.callLatency)
            root.tuned = true
        }
        root.target = where
    }

    Connections {
        target: WebEngine
        // Qt 5.6 handler syntax; see WelcomePage.qml.
        onInitialized: root.go()
    }

    onUrlChanged: root.go()
    onAllowedChanged: {
        if (root.allowed) {
            root.go()
        }
    }
    Component.onCompleted: root.go()
    Component.onDestruction: {
        root.revoke()
        if (root.tuned) {
            root.tune(root.usualLatency)
        }
    }

    // `active`: WebView.qml's binding (`shown`) until page up. Hidden document
    // pauses media (other end's voice): active for the call. Never-active view
    // draws nothing (WebxdcPage.qml).
    WebView {
        id: view
        objectName: "callView"
        anchors.fill: parent
        active: root.shown || (root.holding && view.loaded)
        // Own, not page's found around it: it moves between call page and window, each move
        // would cover it till engine answers. No touch: else keyboard pushes its page up.
        webViewPage: null
        orientation: root.orientation
        viewportHeight: height
        enabled: false
        url: root.target
        onUrlChanged: root.keepInside()
    }
}
