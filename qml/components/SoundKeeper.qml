import QtQuick 2.0
import Piirit 1.0

/*
 * App's one `SoundFacts`, core events through. Loaded by piirit.qml (Loader: window loads
 * without shim types in tests); `SoundPlayer.facts` hands it to rows.
 */
Item {
    id: root

    readonly property QtObject facts: keeper

    SoundFacts {
        id: keeper
        objectName: "soundFacts"
        active: Qt.application.state === Qt.ApplicationActive
    }

    Connections {
        target: core
        // Qt 5.6 handler syntax; see WelcomePage.qml.
        onCore_event: keeper.handle_event(context_id, kind, payload_json)
    }
}
