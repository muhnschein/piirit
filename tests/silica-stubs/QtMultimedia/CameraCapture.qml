import QtQuick 2.0

// Still capture. Writes nothing: test calls `saved` with page's path, as real
// one does when file lands.
QtObject {
    property bool ready: true
    /// Last capture's requested path.
    property string requested: ""
    /// Captures asked for; last one's id.
    property int asked: 0
    /// Next capture is refused inside the call.
    property bool busy: false
    signal imageSaved(int requestId, string path)
    signal captureFailed(int requestId, string message)
    function captureToLocation(location) {
        asked += 1
        if (busy) {
            captureFailed(asked, "busy")
        } else {
            requested = location
        }
        return asked
    }
    /// Requested file written. As camerabin: any answer carries newest id.
    function saved() { imageSaved(asked, requested) }
    /// Requested file not written.
    function failed() { captureFailed(asked, "failed") }
}
