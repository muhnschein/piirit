import QtQuick 2.0
import Nemo.DBus 2.0

/*
 * Keeps mce (system's display control) from switching display off when something covers sensor at
 * top of phone: it does so in any call with sound on earpiece. A notification held at mce outranks
 * call; dropped by itself after 30 s, and with app. Not call state "none": mce takes that for
 * call's end, and 5 s later display is off and phone locked again, as before it rang.
 */
Item {
    id: guard

    property bool wanted: false
    property bool inCall: false
    /// App not in front.
    property bool away: false

    property bool held: false
    /// Display on or dimmed.
    property bool lit: true

    onWantedChanged: guard.look()
    onInCallChanged: guard.look()
    onAwayChanged: {
        letGo.stop()
        guard.look()
    }
    onLitChanged: guard.look()

    /// Let go in a call with display off, mce lights it: held on, though reader is elsewhere.
    function look() {
        if (guard.inCall && (guard.wanted && !guard.away || guard.held && !guard.lit)) {
            letGo.stop()
            if (!guard.held) {
                guard.held = true
                guard.hold()
            }
        } else if (guard.held && !letGo.running) {
            letGo.start()
        }
    }

    function hold() {
        mce.typedCall("notification_begin_req", [
            { "type": "s", "value": "piirit-call" },
            { "type": "i", "value": 30000 },
            { "type": "i", "value": 0 }
        ], function () {}, function () {})
    }

    Timer {
        objectName: "handGuardRenews"
        interval: 20000
        repeat: true
        running: guard.held
        onTriggered: guard.hold()
    }

    // Later: hand that tapped picture may still cover sensor (display off at once), or display is
    // just going off. Call over: only after mce heard so; longer, power key would light display.
    Timer {
        id: letGo
        objectName: "handGuardLetsGo"
        interval: guard.inCall ? 2000 : 100
        onTriggered: {
            guard.held = false
            mce.typedCall("notification_end_req", [
                { "type": "s", "value": "piirit-call" },
                { "type": "i", "value": 0 }
            ], function () {}, function () {})
        }
    }

    DBusInterface {
        id: mce
        objectName: "handGuardMce"
        bus: DBus.SystemBus
        service: "com.nokia.mce"
        path: "/com/nokia/mce/request"
        iface: "com.nokia.mce.request"
    }

    DBusInterface {
        objectName: "handGuardSignals"
        bus: DBus.SystemBus
        service: "com.nokia.mce"
        path: "/com/nokia/mce/signal"
        iface: "com.nokia.mce.signal"
        signalsEnabled: true

        function display_status_ind(status) {
            guard.lit = status !== "off"
        }
    }
}
