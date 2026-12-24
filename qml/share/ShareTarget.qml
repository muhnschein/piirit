import QtQuick 2.0
import Sailfish.Silica 1.0
import Nemo.DBus 2.0
import Piirit 1.0
import "../js/Errors.js" as Errors

/*
 * What platform hands app on share, to window. Sheet lists `X-Share-Methods` of desktop file,
 * calls `share` at `/share/<method>`. Own objects as stock Messages, not `ShareProvider`: that
 * one refuses what has no `name` and `data` (Browser's link), hides type.
 */
Item {
    id: root

    /*
     * Share sheet words. Sheet reads desktop file (own translations); here so
     * `lupdate` collects them and desktop file fills from catalogues (as
     * harbour-maelstrom). Must match `Description=` of same-named group in
     * harbour-piirit.desktop (tests/qml_syntax.rs).
     */
    //: Shown in the phone's share sheet, for a file shared to this app.
    readonly property string filesDescription: qsTr("Send in a chat")
    //: Shown in the phone's share sheet, for text or a link shared to
    //: this app.
    readonly property string textDescription: qsTr("Send as a message")

    readonly property string shareXml:
        "  <interface name=\"org.sailfishos.share\">\n" +
        "    <method name=\"share\">\n" +
        "      <arg name=\"shareActionConfiguration\" type=\"a{sv}\" direction=\"in\"/>\n" +
        "    </method>\n" +
        "  </interface>\n"

    // Neither claims bus name: NotifierTaps does once both are there (#373). Sheet offers `files`
    // for every type, so each takes all kinds.
    DBusAdaptor {
        objectName: "shareFiles"
        path: "/share/files"
        iface: "org.sailfishos.share"
        xml: root.shareXml

        function share(configuration) {
            root.take(configuration)
        }
    }

    DBusAdaptor {
        objectName: "shareText"
        path: "/share/text"
        iface: "org.sailfishos.share"
        xml: root.shareXml

        function share(configuration) {
            root.take(configuration)
        }
    }

    // Where shared contact is written: core takes files.
    Captures {
        id: captures
        // Nothing to pick a chat for: page in front says why, window where it has no place for it.
        onError: {
            appWindow.activate()
            var page = appWindow.pageStack.currentPage
            if (page && page.errorMessage !== undefined) {
                page.errorMessage = message
            } else {
                notice.text = Errors.words(message)
                notice.show()
            }
        }
    }

    Notice {
        id: notice
        objectName: "shareNotice"
    }

    /// File name for contact card or note handed over as text; empty: it is text.
    function cardName(resource) {
        var name = "" + (resource.name || "")
        if (/\.(vcf|vnt)$/i.test(name)) {
            return name
        }
        return /vcard/i.test("" + (resource.type || "")) ? "contact.vcf" : ""
    }

    /// Shared item to window, which handles it. First file or text: desktop file allows one
    /// each. Resource: absolute path, or map of content (`data`; link only in `status`).
    function take(configuration) {
        var resources = configuration ? configuration.resources : undefined
        var filePath = ""
        var text = ""
        for (var i = 0; resources && i < resources.length; i++) {
            var one = resources[i]
            if (!one) {
                continue
            }
            if (typeof one === "string") {
                if (filePath.length === 0 && /^(file:\/\/)?\//.test(one)) {
                    filePath = one
                }
                continue
            }
            var words = "" + (one.data || one.status || "")
            var card = words.length > 0 ? root.cardName(one) : ""
            if (card.length > 0) {
                if (filePath.length === 0) {
                    filePath = captures.keep(card, words)
                }
            } else if (text.length === 0) {
                text = words
            }
        }
        if (filePath.length === 0 && text.length === 0) {
            return
        }
        // Window first: picker hidden behind the app is worse than none.
        appWindow.activate()
        appWindow.shareInto(filePath, text)
    }
}
