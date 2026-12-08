import QtQuick 2.0
import Nemo.DBus 2.0

// Platform triggers this on share to app. Real one registers method against
// desktop-file group of same name, at `/share/<method>` on session bus (held in
// StubBus); this carries only what test hands it, enough to drive this side.
Item {
    id: provider
    property string method: ""
    property var capabilities: []
    property bool registerName: false

    signal triggered(var resources)

    Component.onCompleted: StubBus.objects["/share/" + provider.method] = provider
    Component.onDestruction: delete StubBus.objects["/share/" + provider.method]
}
