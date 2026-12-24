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
        // Not on screen (never yet, or covered): grows only. Shown again, rows get their
        // heights back and land here.
        if (root.visible || root.height > root.pageHeight) {
            root.pageHeight = root.height
        }
    }
}
