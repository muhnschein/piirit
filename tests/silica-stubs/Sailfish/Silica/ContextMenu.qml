import QtQuick 2.0
Item {
    id: menu
    default property alias contents: holder.data
    property color highlightColor
    width: parent ? parent.width : 540
    Item { id: holder; width: parent.width }
    // Silica closes menu on MenuItem tap; other calls must ask. Nothing to
    // close here, but call must resolve or handler stops at that line.
    function close() {}

    // Finger, as Silica's ContextMenu (5.1) follows it. Moves reach the area pressed first:
    // `_parentMouseArea` while hold that opened menu lasts, else menu. Entry at finger's
    // height, whatever its x, gets `down`; let go: `clicked`, then `down` cleared.
    property bool pressed: false
    property real mouseX: 0
    signal positionChanged(var mouse)
    property Item _parentMouseArea: null
    property Item finger: null

    /// Finger down on open menu, or `area` holding it since before menu opened.
    function fingerDown(area) {
        // Stays set once let go, till menu closes.
        if (area) { _parentMouseArea = area }
        pressed = area === null
    }
    /// Finger to middle of `target` (entry, or cell within one).
    function fingerTo(target) {
        var entry = target
        while (entry.parent !== holder) { entry = entry.parent }
        var area = pressed ? menu : _parentMouseArea
        var x = area.mapFromItem(target, target.width / 2, 0).x
        area.mouseX = x
        // Order of Silica's handler and ours is not ours to pick: ours may come first.
        area.positionChanged({ x: x, y: 0 })
        if (finger !== entry) {
            if (finger) { finger.down = false }
            finger = entry.visible && entry.enabled ? entry : null
            if (finger) { finger.down = true }
        }
    }
    function fingerUp() {
        pressed = false
        var entry = finger
        if (entry) { entry.clicked() }
        finger = null
        if (entry) { entry.down = false }
    }
    function tap(target) {
        fingerDown(null)
        fingerTo(target)
        fingerUp()
    }
}
