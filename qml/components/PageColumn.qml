import QtQuick 2.0

/*
 * Column whose page keeps its place under another page.
 *
 * Silica hides a covered page, and its ValueButton and ComboBox have no height
 * while hidden: column shrinks, flickable goes to the top (#113). So flickable
 * takes `pageHeight`, height last seen on screen.
 */
Column {
    id: root

    /// For flickable's `contentHeight`.
    property real pageHeight: 0

    onHeightChanged: {
        // Before first shown, or filled in while covered: grows.
        if (root.visible || root.height > root.pageHeight) {
            root.pageHeight = root.height
        }
    }

    // Changed while covered: taken once rows have their heights again.
    onVisibleChanged: {
        if (root.visible) {
            settle.restart()
        }
    }

    Timer {
        id: settle
        objectName: "pageColumnSettle"
        interval: 100
        onTriggered: {
            if (root.visible) {
                root.pageHeight = root.height
            }
        }
    }
}
