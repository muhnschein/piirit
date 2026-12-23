import QtQuick 2.0
import Sailfish.Silica 1.0
import Piirit 1.0

/*
 * Chat file copies into Piirit's Downloads folder (sandbox grants Downloads;
 * made on first save). Pages then show `savedText`.
 */
FileSaver {
    id: saver

    /// Destination for all copies.
    readonly property string folder: StandardPaths.download + "/Piirit"

    //: Said once a file from a chat has been copied: the folder named
    //: Piirit inside Downloads. Keep "Piirit", which is the folder's name.
    readonly property string savedText: qsTr("Saved to Downloads/Piirit")

    /// URL last handed to another app.
    property string handedOn: ""
    /// Copy from `open` goes to `Qt.openUrlExternally`; false: page takes `opened` itself.
    property bool handsOn: true

    /// Copy as `keep` (same file already there: that one), then hand copy to another app:
    /// their sandboxes can't read chat's own folder, and file there is named by hash.
    function open(fileUrl, fileName) {
        saver.open_as(fileUrl, saver.folder, fileName)
    }

    /// `file://` URL of copy at `path`.
    function urlOf(path) {
        return "file://" + path.split("/").map(encodeURIComponent).join("/")
    }

    /// Hand file at `path` to another app; only one its sandbox can read: copy, or reader's own.
    function handOn(path) {
        saver.handedOn = saver.urlOf(path)
        Qt.openUrlExternally(saver.handedOn)
    }

    onOpened: if (saver.handsOn) saver.handOn(path)

    /// Copy `fileUrl` as `fileName` (or own name). Off Qt thread (slow for video), `busy`
    /// meanwhile; answers `saved` or `error`, in request order.
    function keep(fileUrl, fileName) {
        saver.save_as(fileUrl, saver.folder, fileName)
    }
}
