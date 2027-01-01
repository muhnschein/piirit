import QtQuick 2.0
import Sailfish.Silica 1.0

/* Someone else calls during a call: their screen, over call's own (CallPage.qml). */
Item {
    id: root

    property string name: ""
    property bool video: false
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
