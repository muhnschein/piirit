import QtQuick 2.0
import Sailfish.Silica 1.0
import Nemo.DBus 2.0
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

    /// Lipstick's file service: what `Qt.openUrlExternally` calls here. Its `openUrl` answers
    /// nothing; `checkUrlSupported` says whether any app takes the URL (by name).
    property DBusInterface fileService: DBusInterface {
        service: "org.sailfishos.fileservice"
        path: "/"
        iface: "org.sailfishos.fileservice"
    }

    /// Copy as `keep` (same file already there: that one), then hand copy to another app:
    /// their sandboxes can't read chat's own folder, and file there is named by hash.
    /// No app for it: `error`, nothing copied. Service gone or refusing: opened unasked.
    function open(fileUrl, fileName) {
        var copy = function () { saver.open_as(fileUrl, saver.folder, fileName) }
        if (!saver.handsOn) {
            copy()
            return
        }
        var name = fileName ? fileName : decodeURIComponent(("" + fileUrl).split("/").pop())
        saver.fileService.typedCall("checkUrlSupported",
                                    [{ type: "s", value: saver.urlOf(saver.folder + "/" + name) }],
                                    function (supported) {
            if (supported) {
                copy()
            } else {
                //: Delta Chat's "no_app_to_handle_data". Shown when a file from a chat is tapped and no app on the phone opens that kind of file.
                saver.error(qsTr("Can't find an app to handle this type of data."))
            }
        }, copy)
    }

    /// `file://` URL of copy at `path`.
    function urlOf(path) {
        return "file://" + path.split("/").map(encodeURIComponent).join("/")
    }

    function handOn(copy) {
        saver.handedOn = saver.urlOf(copy)
        Qt.openUrlExternally(saver.handedOn)
    }

    onOpened: if (saver.handsOn) saver.handOn(path)

    /// Copy `fileUrl` as `fileName` (or own name). Off Qt thread (slow for video), `busy`
    /// meanwhile; answers `saved` or `error`, in request order.
    function keep(fileUrl, fileName) {
        saver.save_as(fileUrl, saver.folder, fileName)
    }
}
