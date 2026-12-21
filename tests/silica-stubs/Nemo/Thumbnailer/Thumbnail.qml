import QtQuick 2.0

// Stub: platform thumbnailer. Generates nothing; holds preview properties,
// draws nothing. `FillMode`: QML `enum` (host Qt 5.15), so pages name values.
Item {
    enum FillMode { Stretch, PreserveAspectFit, PreserveAspectCrop }
    property url source
    property string mimeType
    property int fillMode: 2
    property size sourceSize
    /// Type platform reads file as (`video/` = frame, else picture); "" none asked. As
    /// platform: new file or first ask takes type then; type change alone renews nothing.
    /// Per item: platform's window-wide request cache not modelled.
    property string requestedMime: ""
    property bool complete: false

    function ask(renew) {
        if (!complete) {
            return
        }
        if (String(source).indexOf("file://") !== 0) {
            requestedMime = ""
        } else if (renew || requestedMime.length === 0) {
            requestedMime = mimeType.length > 0 ? mimeType : "(none)"
        }
    }

    onSourceChanged: ask(true)
    onMimeTypeChanged: ask(false)
    Component.onCompleted: {
        complete = true
        ask(true)
    }
}
