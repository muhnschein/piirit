import QtQuick 2.0
Item {
    id: menu
    default property alias contents: holder.data
    property color backgroundColor
    property color highlightColor
    property bool closeOnActivation: true
    property bool active: false
    width: parent ? parent.width : 540
    // Unfolds after `active`, as Silica's.
    height: 0
    Item { id: holder; width: parent.width }
    // Folds first: entry stays lit till `folded`.
    function close() {
        active = false
        _parentMouseArea = null
    }
    signal closed()
    function folded() {
        height = 0
        _setHighlightedItem(null)
        closed()
    }

    // Finger, as Silica's ContextMenu (5.1) follows it. Moves reach the area pressed first:
    // `_parentMouseArea` while hold that opened menu lasts, else menu. Entry at finger's
    // height, whatever its x, gets `down`; let go: `clicked`, then `down` cleared.
    property bool pressed: false
    property real mouseX: 0
    property real mouseY: 0
    signal positionChanged(var mouse)
    signal released(var mouse)
    // Stays set once let go, till menu closes.
    property Item _parentMouseArea: null
    property Item _highlightedItem: null
    property bool _expanded: true
    // List scrolled as menu opened: finger ignored till it travels (height only; here: never).
    // While not `_expanded`, menu hears nothing of an area held since before it opened.
    property bool _flickableMoved: false

    function entryOf(target) {
        var entry = target
        while (entry.parent !== holder) { entry = entry.parent }
        return entry
    }
    function _setHighlightedItem(entry) {
        if (entry === _highlightedItem) { return }
        if (_highlightedItem) { _highlightedItem.down = false }
        _highlightedItem = entry
        if (entry) { entry.down = true }
    }
    /// `area` held since before menu opened.
    function hold(area) {
        _parentMouseArea = area
        _last = null
        area.pressed = true
        unfold()
    }
    function unfold() {
        active = true
        height = holder.childrenRect.height
    }
    /// Press on open menu, on `target` (entry, or cell within one).
    function press(target) {
        unfold()
        _flickableMoved = false
        mouseX = menu.mapFromItem(target, target.width / 2, 0).x
        pressed = true
        var entry = entryOf(target)
        _setHighlightedItem(entry.visible && entry.enabled ? entry : null)
    }
    /// Finger's last place in area held.
    property var _last: null
    /// Finger to `target`, halfway down menu.
    function moveTo(target) {
        var area = pressed ? menu : _parentMouseArea
        var at = area.mapFromItem(menu, menu.mapFromItem(target, target.width / 2, 0).x,
                                  height / 2)
        area.mouseX = at.x
        // Order of Silica's handler and ours is not ours to pick: ours may come first.
        _last = at
        area.positionChanged({ x: at.x, y: at.y })
        if (!pressed && !_expanded) { return }
        var entry = entryOf(target)
        if (!_flickableMoved) { _setHighlightedItem(entry.visible && entry.enabled ? entry : null) }
    }
    /// Off every entry; `y`: finger there, from menu's top.
    function leave(y) {
        if (y !== undefined) {
            var area = pressed ? menu : _parentMouseArea
            var at = area.mapFromItem(menu, width / 2, y)
            _last = at
            area.positionChanged({ x: at.x, y: at.y })
            if (!pressed && !_expanded) { return }
        }
        _setHighlightedItem(null)
    }
    /// `at`: finger's place in area held; its last if not said, or middle of menu's left edge.
    function letGo(at) {
        // MouseArea: `pressed` changes after `released`.
        if (pressed || !_parentMouseArea) {
            released({ x: mouseX, y: 0 })
            pressed = false
            return
        }
        var heard = _expanded
        var area = _parentMouseArea
        area.released(at || _last || mapToItem(area, 0, height / 2))
        if (heard) { released(at) }
        area.pressed = false
    }
    onReleased: {
        // Unheeded: entry under finger stays lit.
        if (_flickableMoved) {
            _flickableMoved = false
        } else if (_highlightedItem) {
            _highlightedItem.clicked()
            // Closing after it; else entry stays lit unless it asks.
            if (closeOnActivation) { close() }
        }
    }
    /// Folded at once, if it closes. `press`, `letGo` to look at it folding.
    function tap(target) {
        press(target)
        letGo()
        if (!active) { folded() }
    }
}
