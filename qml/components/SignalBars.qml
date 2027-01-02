import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Call's connection: one bar lit while weak, all once good again.
 */
Row {
    id: root

    property bool weak: false
    property color color: Theme.highlightColor

    spacing: Math.max(2, Theme.paddingSmall / 2)

    Repeater {
        model: 3

        Rectangle {
            anchors.bottom: parent.bottom
            width: Theme.paddingSmall
            height: Theme.fontSizeSmall * (index + 1) / 3
            color: root.color
            opacity: index === 0 || !root.weak ? 1.0 : Theme.opacityLow
        }
    }
}
