import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Icons.js" as Icons

/*
 * Message menu: one row of icons in a ContextMenu. Face swaps row for emoji, dots for icons
 * that don't fit; each keeps its cell. Pick by tap, or hold, slide, let go; resting on face or
 * dots swaps too. While finger slides on icons: grown, name above them, room for finger below.
 * Menu follows finger's height only; bar adds the cell.
 */
MenuItem {
    id: bar

    /// ContextMenu this lies in, its only entry.
    property Item menu
    /// Emoji offered; none: no face.
    property var reactions: []
    /// "+" after emoji.
    property bool moreReactions: false
    /// `{ name, icon, label }` in order (see Icons.js); last keeps its place when some don't fit.
    property var actions: []

    signal acted(string name)
    signal reacted(string emoji)
    signal otherReactionAsked()

    /// "" icons, "reactions", "rest" (behind dots).
    property string shown: ""
    readonly property string view: bar.shown === "rest" && bar.layout.rest === 0
                                   || bar.shown === "reactions" && bar.reactions.length === 0
                                   ? "" : bar.shown

    /// Icon sheet's side, and how much of it glyphs fill: stock ones 44 of 64, "+" 48.
    readonly property real sheet: Theme.iconSizeMedium
    readonly property real glyph: bar.sheet * 44 / 64

    /// Layout from pick or close on: what was picked changes message, menu still folds.
    property var frozen: null
    /// Every glyph of every view: `{ name, icon, label, emoji, x, width, views }`.
    readonly property var layout: {
        if (bar.frozen !== null) {
            return bar.frozen
        }
        var lead = bar.reactions.length > 0 ? 1 : 0
        var fitting = Math.max(5, Math.round(bar.width / Theme.itemSizeSmall))
        var front = bar.actions
        var rest = []
        if (lead + front.length > fitting) {
            var kept = fitting - lead - 2
            rest = front.slice(kept, -1)
            front = front.slice(0, kept).concat(front.slice(-1))
        }
        var cell = bar.width / Math.max(1, lead + front.length + (rest.length > 0 ? 1 : 0))
        var cells = []
        function put(names, from, width, views) {
            names.forEach(function(what, at) {
                cells.push({ name: what.name, icon: what.icon || "", label: what.label,
                             emoji: what.emoji || "",
                             x: from + at * width, width: width, views: views })
            })
        }
        if (lead) {
            //: Message menu: name of the button that shows emoji to react with.
            put([{ name: "reactItem", icon: bar.own("react"), label: qsTr("Reactions") }],
                0, cell, ["", "reactions"])
            var emoji = bar.reactions.map(function(one) {
                return { name: "reactionOption", emoji: one, label: qsTr("React") }
            })
            if (bar.moreReactions) {
                emoji.push({ name: "reactionMore", icon: "icon-m-add",
                             //: Message menu: name of the button that opens all emoji.
                             label: qsTr("Other emoji") })
            }
            put(emoji, cell, (bar.width - cell) / emoji.length, ["reactions"])
        }
        put(front, lead * cell, cell, [""])
        if (rest.length > 0) {
            var narrow = Math.min(cell, (bar.width - cell) / rest.length)
            put(rest, bar.width - cell - rest.length * narrow, narrow, ["rest"])
            //: Message menu: name of the button that shows the actions that did not fit.
            put([{ name: "moreItem", icon: bar.own("more"), label: qsTr("More") }],
                bar.width - cell, cell, ["", "rest"])
        }
        return { cells: cells, rest: rest.length }
    }

    function own(name) {
        return Qt.resolvedUrl("../art/menu/" + name + ".svg")
    }

    /// Cell under finger, null none. Left of or right of all: nearest, but blank left of rest.
    readonly property var under: {
        if (!bar.down) {
            return null
        }
        var last = null
        for (var i = 0; i < bar.layout.cells.length; i++) {
            var cell = bar.layout.cells[i]
            if (cell.views.indexOf(bar.view) < 0) {
                continue
            }
            if (bar.fingerX < cell.x + cell.width) {
                return bar.fingerX >= cell.x || cell.x <= 0 ? cell : null
            }
            last = cell
        }
        return last
    }
    /// What finger is on, same before and after a swap.
    readonly property string underName: bar.under ? bar.under.name + bar.under.emoji : ""
    onUnderNameChanged: {
        bar.rested = false
        if (bar.heldArea && bar.heldArea.pressed) {
            bar.grow()
        }
        if (bar.swaps(bar.under)) {
            bar.settle()
        } else {
            rest.stop()
        }
    }
    /// Menu opens with icons, whatever it was left at; not on closing: seen while it folds.
    readonly property bool open: bar.menu && bar.menu.active || false
    onOpenChanged: {
        if (bar.open) {
            bar.frozen = null
            bar.shown = ""
            bar.enteredX = -1
            bar.grown = false
            bar.stretched = false
        } else {
            bar.frozen = bar.layout
        }
    }

    readonly property real line: Theme.itemSizeSmall
    /// Three lines high, while finger is on menu. Taps don't grow it.
    property bool grown: false
    /// Has been, since menu opened: list moves along with it.
    property bool stretched: false
    /// How far, 0 to 1: Silica unfolds and folds menu, bar hangs from its foot.
    readonly property real rise: bar.menu
        ? Math.max(0, Math.min(1, (bar.menu.height - bar.line) / (2 * bar.line))) : 0

    function grow() {
        if (bar.under !== null) {
            bar.stretched = true
            bar.grown = true
        }
    }
    function fold() {
        off.stop()
        bar.grown = false
    }
    /// Finger above or below menu.
    function isOff() {
        var y = bar.menu.mapFromItem(null, bar.finger.x, bar.finger.y).y
        return y < 0 || y >= bar.menu.height
    }
    function followOff() {
        if (!bar.grown || !bar.isOff()) {
            off.stop()
        } else {
            off.start()
        }
    }
    // Slipping over the edge is no leaving. Looked at again: menu may have grown under finger.
    Timer {
        id: off
        objectName: "offTimer"
        interval: 150
        onTriggered: {
            if (bar.isOff()) {
                // Silica may have missed finger leave: it is deaf while menu unfolds.
                bar.menu._setHighlightedItem(null)
                // Once back on, any move grows it.
                bar.pressedAt = Qt.point(-bar.width, 0)
                bar.fold()
            }
        }
    }
    /// List moves along with a stretched menu; Silica would ignore finger after that.
    function keepHeeding() {
        if (bar.stretched && bar.menu._flickableMoved) {
            bar.menu._flickableMoved = false
        }
    }
    Component.onCompleted: bar.menu._flickableMovedChanged.connect(bar.keepHeeding)

    // Longer than a tap.
    Timer {
        id: press
        objectName: "pressTimer"
        interval: 180
        onTriggered: if (bar.menu.pressed) bar.grow()
    }
    property point pressedAt

    /// Swapped by resting: letting go must not swap back.
    property bool rested: false

    function swaps(cell) {
        return cell !== null && (cell.name === "reactItem" || cell.name === "moreItem")
    }
    function swap(cell) {
        var view = cell.name === "reactItem" ? "reactions" : "rest"
        bar.shown = bar.view === view ? "" : view
    }

    // Longer than a finger passing over takes, shorter than Silica's hold.
    Timer {
        id: rest
        objectName: "restTimer"
        interval: 400
        onTriggered: {
            // Silica leaves entry `down` when it ignores a release, or press is cancelled.
            if (bar.menu.pressed || bar.heldArea && bar.heldArea.pressed) {
                bar.rested = true
                bar.swap(bar.under)
            }
        }
    }

    property real fingerX: 0
    /// Where finger came onto bar, -1 off it.
    property real enteredX: -1
    /// Area still holding press that opened menu (row, or picture, chip in it): finger's moves
    /// go there, not to menu. Silica names it nowhere public.
    readonly property Item heldArea: bar.menu && bar.menu._parentMouseArea || null

    /// Finger in window, and where it was as rest began.
    property point finger
    property point restedFrom

    function follow(area, x, y) {
        bar.finger = area.mapToItem(null, x, y)
        // A slow pass is no rest.
        if (rest.running && bar.strayed(bar.restedFrom)) {
            bar.settle()
        }
        bar.fingerX = bar.mapFromItem(area, x, y).x
    }
    function strayed(from) {
        return Math.abs(bar.finger.x - from.x) + Math.abs(bar.finger.y - from.y)
               > Theme.paddingMedium
    }
    function settle() {
        bar.restedFrom = bar.finger
        rest.restart()
    }

    /// List scrolled as menu opened: Silica ignores finger till it travels half an entry, but
    /// counts height only. Sideways counts too.
    function heed(mouse) {
        var at = bar.mapFromItem(bar.heldArea, mouse.x, mouse.y)
        if (!bar.menu._expanded || at.y < 0 || at.y >= bar.height) {
            bar.enteredX = -1
        } else if (bar.enteredX < 0) {
            bar.enteredX = at.x
        } else if (Math.abs(at.x - bar.enteredX) > Theme.itemSizeSmall / 2) {
            bar.menu._flickableMoved = false
        }
    }

    x: 0
    width: parent ? parent.width : 0
    height: bar.line * (bar.grown ? 3 : 1)
    enabled: bar.actions.length > 0

    onClicked: {
        var cell = bar.under
        var stays = cell === null || bar.swaps(cell)
        // Read by menu right after this.
        bar.menu.closeOnActivation = !stays
        if (!stays) {
            bar.frozen = bar.layout
            if (cell.name === "reactionOption") {
                bar.reacted(cell.emoji)
            } else if (cell.name === "reactionMore") {
                bar.otherReactionAsked()
            } else {
                bar.acted(cell.name)
            }
            return
        }
        if (cell !== null && !bar.rested) {
            bar.swap(cell)
        }
        // Silica leaves entry lit, as it is about to close.
        bar.menu._setHighlightedItem(null)
    }

    Connections {
        target: bar.menu
        // Bar may still be `down` from a press that ended unheeded.
        onPressedChanged: {
            if (bar.menu.pressed) {
                bar.follow(bar.menu, bar.menu.mouseX, bar.menu.mouseY)
                bar.pressedAt = bar.finger
                press.restart()
            } else {
                bar.fold()
            }
        }
        onPositionChanged: {
            bar.follow(bar.menu, mouse.x, mouse.y)
            bar.followOff()
            if (bar.strayed(bar.pressedAt)) {
                bar.grow()
            }
        }
    }
    Connections {
        target: bar.heldArea
        onPositionChanged: {
            if (bar.menu._flickableMoved) {
                bar.heed(mouse)
            }
            bar.follow(bar.heldArea, mouse.x, mouse.y)
            bar.followOff()
        }
        onPressedChanged: if (!bar.heldArea.pressed) bar.fold()
        // Silica drops a release that comes while menu unfolds, as it does on growing, and
        // misses finger leave then. Heard before Silica, which connects anew each time.
        onReleased: {
            if (!bar.grown) {
                return
            }
            bar.follow(bar.heldArea, mouse.x, mouse.y)
            if (bar.isOff()) {
                bar.menu._setHighlightedItem(null)
            }
            if (!bar.menu._expanded) {
                bar.menu.released(mouse)
            }
        }
    }

    Label {
        objectName: "underLabel"
        x: Theme.horizontalPageMargin
        y: bar.height - bar.line * (1 + 2 * bar.rise)
        width: bar.width - 2 * x
        height: bar.line
        opacity: bar.rise
        horizontalAlignment: Text.AlignHCenter
        verticalAlignment: Text.AlignVCenter
        fontSizeMode: Text.HorizontalFit
        minimumPixelSize: Theme.fontSizeExtraSmall
        color: Theme.highlightColor
        text: bar.under ? bar.under.label : ""
    }

    Repeater {
        model: bar.layout.cells

        Item {
            id: place
            objectName: modelData.name
            /// Swapped to by this one.
            readonly property bool on: bar.view === "reactions" && modelData.name === "reactItem"
                                       || bar.view === "rest" && modelData.name === "moreItem"
            readonly property bool lit: bar.underName === modelData.name + modelData.emoji
            readonly property string emoji: modelData.emoji
            x: modelData.x
            y: bar.height - bar.line * (1 + bar.rise)
            width: modelData.width
            height: bar.line
            visible: modelData.views.indexOf(bar.view) >= 0

            Rectangle {
                objectName: "cellMark"
                width: place.width
                height: bar.height - place.y
                visible: place.lit
                color: Theme.rgba(Theme.highlightBackgroundColor, Theme.highlightBackgroundOpacity)
            }
            EmojiGlyph {
                anchors.centerIn: parent
                visible: place.emoji.length > 0
                size: Math.round(bar.glyph)
                emoji: place.emoji
            }
            Image {
                objectName: "cellIcon"
                anchors.centerIn: parent
                visible: place.emoji.length === 0
                width: Math.round(modelData.name === "reactionMore" ? bar.glyph * 64 / 48
                                                                    : bar.sheet)
                height: width
                sourceSize.width: width
                sourceSize.height: height
                source: modelData.icon.length === 0 ? ""
                        : Icons.source(modelData.icon, place.lit || place.on
                                       ? Theme.highlightColor : Theme.primaryColor)
            }
        }
    }
}
