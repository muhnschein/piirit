import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Message link whose label is not its address, or whose host may not show (markdown.rs
 * `ASK_FIRST`): real address shown, opened on accept. Label can name another site (#401);
 * Delta Chat Desktop asks too. Any link out of a webxdc app (`WebxdcPage.qml`).
 */
Dialog {
    id: dialog

    /// Address opened, as shown.
    property string url

    /// Link of a webxdc app: reader is warned, app itself can't reach the internet.
    property bool fromApp: false

    /// Host address opens, from what Qt hands over (`openUrlExternally` builds same string):
    /// host Qt finds decoded, `\` as `%5C`; empty for mail or none. Own line: `user:password@` before it can
    /// fill screen (#452).
    /// Lower case last: folds some letters into ones Qt's IDNA refuses.
    readonly property string host: dialog.inAscii(dialog.hostOf("" + Qt.resolvedUrl(dialog.url)))
                                         .toLowerCase()
    readonly property bool mail: dialog.url.indexOf("mailto:") === 0

    // Web address without host Qt can name: opens nothing, or not what is shown.
    canAccept: dialog.host.length > 0 || dialog.mail

    onAccepted: Qt.openUrlExternally(dialog.url)

    // As browser reads it: extra slashes after scheme skipped.
    function hostOf(address) {
        var match = /^https?:\/*([^\/?#]*)/i.exec(address)
        if (!match) {
            return ""
        }
        var host = match[1].substring(match[1].lastIndexOf("@") + 1)
        var port = host.charAt(0) === "[" ? host.indexOf("]") + 1 : host.indexOf(":")
        var name = port > 0 ? host.substring(0, port) : host
        // Qt 5.6 leaves label it refuses empty: no host.
        return /^\.|\.\./.test(name) ? "" : name
    }

    // Host as DNS is asked for it (`xn--…`): letters of other scripts, slash lookalikes else
    // read as another site (#464). Qt keeps Unicode only under top domains it lists; `.invalid` is none.
    function inAscii(host) {
        if (/^[\x00-\x7f]*$/.test(host)) {
            return host
        }
        var suffix = ".invalid"
        var name = host.replace(/\.$/, "") + suffix
        var ascii = dialog.hostOf("" + Qt.resolvedUrl("https://" + name + "/"))
        return ascii.substring(0, ascii.length - suffix.length)
    }

    // Long address scrolls; host above it stays on first screen.
    SilicaFlickable {
        anchors.fill: parent
        contentHeight: column.height + Theme.paddingLarge

        Column {
            id: column
            width: parent.width
            spacing: Theme.paddingLarge

            // No title: question says it.
            DialogHeader {
                objectName: "openLinkHeader"
                //: Accepts opening a link from a message in the browser.
                acceptText: qsTr("Open")
                cancelText: qsTr("Cancel")
            }

            Label {
                objectName: "openLinkQuestion"
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.Wrap
                color: Theme.highlightColor
                text: qsTr("Do you want to open this link?")
            }

            // Peer's text: plain; long address breaks anywhere.
            Label {
                objectName: "openLinkHost"
                visible: dialog.host.length > 0
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.WrapAnywhere
                textFormat: Text.PlainText
                font.pixelSize: Theme.fontSizeLarge
                color: Theme.primaryColor
                text: dialog.host
            }

            Label {
                objectName: "openLinkAddress"
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.WrapAnywhere
                textFormat: Text.PlainText
                color: dialog.host.length > 0 ? Theme.secondaryColor : Theme.primaryColor
                text: dialog.url
            }

            Label {
                objectName: "openLinkWarning"
                visible: dialog.fromApp && dialog.host.length > 0
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.Wrap
                font.pixelSize: Theme.fontSizeSmall
                color: Theme.secondaryHighlightColor
                //: Shown before a link in a webxdc app, a small app sent in a chat, opens in the
                //: browser. The app itself has no internet access.
                text: qsTr("This link leads to a website outside the app. The website can see your IP address and everything in the link.")
            }
        }

        VerticalScrollDecorator {}
    }
}
