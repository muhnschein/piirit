import QtQuick 2.0
import Sailfish.Silica 1.0

/* Other of two calls, one line on top of call screen (CallPage.qml); as Phone app's. */
BackgroundItem {
    id: root

    property string name: ""
    property string what: ""

    height: Theme.itemSizeSmall

    Rectangle {
        anchors.fill: parent
        // Phone app's #00bb15, darker: white text reads on it.
        color: root.highlighted ? "#075a14" : "#0a7a1b"
    }

    CallName {
        anchors {
            left: parent.left
            leftMargin: Theme.horizontalPageMargin
            right: note.left
            rightMargin: Theme.paddingLarge
            verticalCenter: parent.verticalCenter
        }
        font.pixelSize: Theme.fontSizeMedium
        color: "white"
        plain: root.name
    }

    Label {
        id: note
        objectName: "bandWhat"
        anchors {
            right: parent.right
            rightMargin: Theme.horizontalPageMargin
            verticalCenter: parent.verticalCenter
        }
        font.pixelSize: Theme.fontSizeSmall
        color: "white"
        text: root.what
    }
}
