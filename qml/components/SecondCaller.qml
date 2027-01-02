import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Icons.js" as Icons

/* Someone else calls during a call: their screen, over call's own (CallPage.qml). */
Item {
    id: root

    property string name: ""
    property bool video: false
    property bool camera: true
    property string time: ""
    property color tint
    property color dim
    /// Own call's pictures below: covered.
    property bool overPictures: false
    /// Foot of band on top; gap under buttons.
    property real head: 0
    property real foot: 0

    signal decline()
    signal answer()
    signal switchCamera()

    Rectangle {
        objectName: "secondGround"
        anchors.fill: parent
        visible: root.overPictures
        color: "black"
    }

    // Touches stay here.
    MouseArea {
        anchors.fill: parent
    }

    Item {
        id: who
        x: Theme.horizontalPageMargin
        y: root.head + Theme.paddingLarge
        width: parent.width - 2 * Theme.horizontalPageMargin
        height: caller.height

        CallName {
            id: caller
            objectName: "secondName"
            width: parent.width - clock.width - Theme.paddingLarge
            font.pixelSize: Theme.fontSizeLarge
            plain: root.name
        }

        Label {
            id: clock
            anchors.right: parent.right
            font.pixelSize: Theme.fontSizeLarge
            color: root.dim
            text: root.time
        }
    }

    Column {
        id: words
        x: Theme.horizontalPageMargin
        y: who.y + who.height + Theme.itemSizeLarge
        width: who.width
        spacing: Theme.paddingMedium

        Label {
            objectName: "secondWhat"
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            font.family: Theme.fontFamilyHeading
            font.pixelSize: Theme.fontSizeLarge
            color: root.tint
            text: root.video ? qsTranslate("CallPage", "Incoming video call")
                             : qsTranslate("CallPage", "Incoming call")
        }

        Label {
            width: parent.width
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            //: On the call screen, when someone else calls during a call.
            text: qsTr("Answering ends your current call.")
        }
    }

    // As on any ringing video call (CallPage.qml).
    Switch {
        objectName: "secondCamera"
        anchors.horizontalCenter: parent.horizontalCenter
        y: words.y + words.height + 2 * Theme.paddingLarge
        visible: root.video
        icon.source: Icons.source(Icons.videoCall, "#ffffff")
        icon.sourceSize: Qt.size(Theme.iconSizeMedium, Theme.iconSizeMedium)
        automaticCheck: false
        checked: root.camera
        onClicked: root.switchCamera()
    }

    // Decline left, answer right, as for any call.
    Row {
        anchors {
            bottom: parent.bottom
            bottomMargin: root.foot
            horizontalCenter: parent.horizontalCenter
        }
        spacing: Theme.paddingLarge * 2

        Button {
            objectName: "declineSecond"
            text: qsTranslate("CallPage", "Decline")
            color: Theme.errorColor
            onClicked: root.decline()
        }

        Button {
            objectName: "answerSecond"
            text: qsTranslate("CallPage", "Answer")
            onClicked: root.answer()
        }
    }
}
