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
    readonly property int current: strip.down
        ? Math.max(0, Math.min(strip.count - 1,
                               Math.floor((strip.fingerX - strip.cellsX) / strip.cellWidth)))
        : -1

    /// Finger let go on cell.
    signal chosen(int index)

    property real fingerX: 0
    /// Where finger came onto strip, -1 off it.
    property real enteredX: -1
    /// Area still holding press that opened menu (row, or picture, chip in it): finger's moves
    /// go there, not to menu. Silica names it nowhere public.
    readonly property Item heldArea: strip.menu && strip.menu._parentMouseArea || null

    function follow(area, x) {
        strip.fingerX = strip.mapFromItem(area, x, 0).x
    }

    /// List scrolled as menu opened: Silica ignores finger till it travels half an entry, but
    /// counts height only. Sideways on a strip counts too.
    function heed(mouse) {
        var at = strip.mapFromItem(strip.heldArea, mouse.x, mouse.y)
        if (!strip.visible || !strip.menu._expanded || at.y < 0 || at.y >= strip.height) {
            strip.enteredX = -1
        } else if (strip.enteredX < 0) {
            strip.enteredX = at.x
        } else if (Math.abs(at.x - strip.enteredX) > Theme.itemSizeSmall / 2) {
            strip.menu._flickableMoved = false
        }
    }

    x: 0
    width: parent ? parent.width : 0
    height: Theme.itemSizeSmall
    enabled: strip.count > 0

    onDownChanged: {
        if (strip.down) {
            var area = strip.menu.pressed || !strip.heldArea ? strip.menu : strip.heldArea
            strip.follow(area, area.mouseX)
        }
    }
    onClicked: if (strip.current >= 0) strip.chosen(strip.current)

    Connections {
        target: strip.menu
        // Strip may still be `down` from a press that ended unheeded.
        onPressedChanged: if (strip.menu.pressed) strip.follow(strip.menu, strip.menu.mouseX)
        onPositionChanged: strip.follow(strip.menu, mouse.x)
    }
    Connections {
        target: strip.heldArea
        onPositionChanged: {
            if (strip.menu._flickableMoved) {
                strip.heed(mouse)
            }
            strip.follow(strip.heldArea, mouse.x)
        }
    }

    // Menu's own bar spans whole row: menu hides it on strips (`onStrip`).
    Rectangle {
        objectName: "stripMark"
        visible: strip.current >= 0
        x: strip.cellsX + strip.current * strip.cellWidth
        width: strip.cellWidth
        height: parent.height
        color: Theme.rgba(Theme.highlightBackgroundColor, Theme.highlightBackgroundOpacity)
    }
}
