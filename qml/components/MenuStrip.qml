import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Choices side by side in a ContextMenu, picked as its entries: tap, or hold, slide, let go.
 * Menu itself follows finger's height only; strip adds which cell.
 */
MenuItem {
    id: strip

    /// ContextMenu this lies in.
    property Item menu
    property int count: 0
    /// Cells: left edge of first, width of each. Finger outside them: nearest.
    property real cellsX: 0
    property real cellWidth: strip.width / Math.max(1, strip.count)
    /// Cell under finger, -1 none.
    property int current: -1

    /// Finger let go on cell.
    signal chosen(int index)

    /// Area still holding press that opened menu (row, or picture, chip in it): finger's moves
    /// go there, not to menu. Silica names it nowhere public.
    readonly property Item heldArea: strip.menu && strip.menu._parentMouseArea || null

    function follow(area, fingerX) {
        var x = strip.mapFromItem(area, fingerX, 0).x - strip.cellsX
        strip.current = Math.max(0, Math.min(strip.count - 1, Math.floor(x / strip.cellWidth)))
    }

    x: 0
    width: parent ? parent.width : 0
    height: Theme.itemSizeSmall
    enabled: strip.count > 0

    onDownChanged: {
        if (!strip.down) {
            strip.current = -1
        } else if (strip.menu.pressed || !strip.heldArea) {
            strip.follow(strip.menu, strip.menu.mouseX)
        } else {
            strip.follow(strip.heldArea, strip.heldArea.mouseX)
        }
    }
    onClicked: if (strip.current >= 0) strip.chosen(strip.current)

    Connections {
        target: strip.menu
        onPositionChanged: if (strip.down) strip.follow(strip.menu, mouse.x)
    }
    Connections {
        target: strip.heldArea
        onPositionChanged: if (strip.down) strip.follow(strip.heldArea, mouse.x)
    }

    // Menu's own bar spans whole row: menu hides it on strips (`highlightColor`).
    Rectangle {
        objectName: "stripMark"
        visible: strip.current >= 0
        x: strip.cellsX + strip.current * strip.cellWidth
        width: strip.cellWidth
        height: parent.height
        color: Theme.rgba(Theme.highlightBackgroundColor, Theme.highlightBackgroundOpacity)
    }
}
