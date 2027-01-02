import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Switch on call's line (CallLine.qml): icon in line's ink, disc behind while on.
 */
IconButton {
    id: root

    property string iconName
    property color ink
    property bool on: false

    width: Theme.itemSizeExtraSmall
    height: Theme.itemSizeExtraSmall
    opacity: root.enabled ? 1.0 : Theme.opacityLow
    icon.source: "image://theme/" + root.iconName
    icon.color: root.ink
    icon.highlighted: false
    icon.width: Theme.iconSizeSmallPlus
    icon.height: Theme.iconSizeSmallPlus

    Rectangle {
        anchors.centerIn: parent
        z: -1
        width: parent.width - Theme.paddingSmall
        height: width
        radius: width / 2
        visible: root.on || root.pressed
        color: Theme.rgba(root.ink, 0.25)
    }
}
