import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Message link whose label is not its address (markdown.rs `ASK_FIRST`): real address shown,
 * opened on accept. Label can name another site (#401); Delta Chat Desktop asks too.
 */
Dialog {
    id: dialog

    /// Address opened, as shown.
    property string url

    onAccepted: Qt.openUrlExternally(dialog.url)

    // Long address scrolls: host must stay readable.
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
                objectName: "openLinkAddress"
                x: Theme.horizontalPageMargin
                width: parent.width - 2 * Theme.horizontalPageMargin
                wrapMode: Text.WrapAnywhere
                textFormat: Text.PlainText
                color: Theme.primaryColor
                text: dialog.url
            }
        }

        VerticalScrollDecorator {}
    }
}
