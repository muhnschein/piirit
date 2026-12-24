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
    // Stays set once let go, till menu closes.
    property Item _parentMouseArea: null
    property Item _highlightedItem: null
    property bool _expanded: true
    // List scrolled as menu opened: finger ignored till it travels (height only; here: never).
    property bool _flickableMoved: false

    function entryOf(target) {
        var entry = target
        while (entry.parent !== holder) { entry = entry.parent }
        return entry
    }
    function highlight(entry) {
        if (entry === _highlightedItem) { return }
        if (_highlightedItem) { _highlightedItem.down = false }
        _highlightedItem = entry
        if (entry) { entry.down = true }
    }
    /// `area` held since before menu opened.
    function hold(area) { _parentMouseArea = area }
    /// Press on open menu, on `target` (entry, or cell within one).
    function press(target) {
        _flickableMoved = false
        mouseX = menu.mapFromItem(target, target.width / 2, 0).x
        pressed = true
        var entry = entryOf(target)
        highlight(entry.visible && entry.enabled ? entry : null)
    }
    /// Finger to middle of `target`.
    function moveTo(target) {
        var area = pressed ? menu : _parentMouseArea
        var at = area.mapFromItem(target, target.width / 2, target.height / 2)
        area.mouseX = at.x
        // Order of Silica's handler and ours is not ours to pick: ours may come first.
        area.positionChanged({ x: at.x, y: at.y })
        var entry = entryOf(target)
        if (!_flickableMoved) { highlight(entry.visible && entry.enabled ? entry : null) }
    }
    /// Off every entry.
    function leave() { highlight(null) }
    function letGo() {
        pressed = false
        // Unheeded: entry under finger stays lit.
        if (_flickableMoved) {
            _flickableMoved = false
        } else if (_highlightedItem) {
            _highlightedItem.clicked()
            highlight(null)
        }
    }
    function tap(target) {
        press(target)
        letGo()
    }
}
