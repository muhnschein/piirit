import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Calls.js" as Calls
import "../js/Errors.js" as Errors

/*
 * Call over: why, and call again (CallPage.qml).
 *
 * "Close" where "End call" was: late tap on that calls no one. Taps count only once reader can have
 * read it, and not from a cheek.
 */
Item {
    id: root

    property bool shown: false
    property bool atEar: false
    property bool inFront: true

    /// `Call.end_reason`, `end_detail`; duration, empty if never connected.
    property string reason: ""
    property string detail: ""
    property string lasted: ""

    /// Foot of page's top line; gap under lower button.
    property real head: 0
    property real foot: 0

    signal again()
    signal close()

    visible: root.shown

    onShownChanged: {
        if (root.shown) {
            unread.restart()
        }
    }

    onInFrontChanged: unread.restart()

    Timer {
        id: unread
        objectName: "unread"
        interval: 1000
    }

    function tapped(what) {
        if (!unread.running && !root.atEar) {
            what()
        }
    }

    Column {
        x: Theme.horizontalPageMargin
        y: root.head + Theme.itemSizeLarge
        width: parent.width - 2 * Theme.horizontalPageMargin
        spacing: Theme.paddingMedium

        Label {
            objectName: "overWhy"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            font.family: Theme.fontFamilyHeading
            font.pixelSize: Theme.fontSizeExtraLarge
            color: Theme.highlightColor
            text: Calls.ended(root.reason)
        }

        Label {
            objectName: "overMore"
            width: parent.width
            visible: text.length > 0
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            textFormat: Text.PlainText
            text: root.reason === "not-sent" || root.reason === "not-connected"
                  ? Errors.words(root.reason)
                  : root.detail.length > 0 ? Errors.words(root.detail) : root.lasted
        }
    }

    Column {
        anchors {
            bottom: parent.bottom
            bottomMargin: root.foot
            horizontalCenter: parent.horizontalCenter
        }
        spacing: Theme.paddingLarge

        Button {
            objectName: "againButton"
            //: After a call: calls the same person once more. A verb.
            text: qsTr("Call again")
            onClicked: root.tapped(root.again)
        }

        Button {
            objectName: "closeButton"
            //: Closes the call screen after a call. A verb.
            text: qsTr("Close")
            onClicked: root.tapped(root.close)
        }
    }
}
