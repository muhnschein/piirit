import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Icons.js" as Icons

/*
 * Message menu: one row of icons in a ContextMenu, after Kirjo's edit bar. Face swaps row for
 * emoji, dots for icons that don't fit; each keeps its cell. Pick by tap, or hold, slide, let
 * go; resting on face or dots swaps too. Menu follows finger's height only; bar adds the cell.
 */
MenuItem {
    id: bar

    /// ContextMenu this lies in, its only entry.
    property Item menu
    /// Emoji offered; none: no face.
    property var reactions: []
    /// "+" after emoji.
    property bool moreReactions: false
    /// `{ name, icon }` in order (see Icons.js); last keeps its place when some don't fit.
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

    /// Every glyph of every view: `{ name, icon, emoji, x, width, views }`.
    readonly property var layout: {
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
                cells.push({ name: what.name, icon: what.icon || "", emoji: what.emoji || "",
                             x: from + at * width, width: width, views: views })
            })
        }
        if (lead) {
            put([{ name: "reactItem", icon: bar.own("react") }], 0, cell, ["", "reactions"])
            var emoji = bar.reactions.map(function(one) {
                return { name: "reactionOption", emoji: one }
            })
            if (bar.moreReactions) {
                emoji.push({ name: "reactionMore", icon: "icon-m-add" })
            }
            put(emoji, cell, (bar.width - cell) / emoji.length, ["reactions"])
        }
        put(front, lead * cell, cell, [""])
        if (rest.length > 0) {
            var narrow = Math.min(cell, (bar.width - cell) / rest.length)
            put(rest, bar.width - cell - rest.length * narrow, narrow, ["rest"])
            put([{ name: "moreItem", icon: bar.own("more") }], bar.width - cell, cell,
                ["", "rest"])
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
            bar.shown = ""
            bar.enteredX = -1
        }
    }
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
        interval: 300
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
        if (rest.running && Math.abs(bar.finger.x - bar.restedFrom.x)
                            + Math.abs(bar.finger.y - bar.restedFrom.y) > Theme.paddingMedium) {
            bar.settle()
        }
        bar.fingerX = bar.mapFromItem(area, x, y).x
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
    height: Theme.itemSizeSmall + Theme.paddingSmall
    enabled: bar.actions.length > 0

    onClicked: {
        var cell = bar.under
        var stays = cell === null || bar.swaps(cell)
        // Read by menu right after this.
        bar.menu.closeOnActivation = !stays
        if (!stays) {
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
        onPressedChanged: if (bar.menu.pressed) bar.follow(bar.menu, bar.menu.mouseX,
                                                              bar.menu.mouseY)
        onPositionChanged: bar.follow(bar.menu, mouse.x, mouse.y)
    }
    Connections {
        target: bar.heldArea
        onPositionChanged: {
            if (bar.menu._flickableMoved) {
                bar.heed(mouse)
            }
            bar.follow(bar.heldArea, mouse.x, mouse.y)
        }
    }

    Rectangle {
        anchors.fill: parent
        color: Theme.overlayBackgroundColor
    }
    Rectangle {
        anchors.fill: parent
        gradient: Gradient {
            GradientStop { position: 0; color: Theme.rgba(Theme.highlightBackgroundColor, 0.45) }
            GradientStop { position: 0.6; color: Theme.rgba(Theme.highlightBackgroundColor, 0.2) }
            GradientStop { position: 1; color: Theme.rgba(Theme.highlightBackgroundColor, 0.45) }
        }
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
            width: modelData.width
            height: bar.height
            visible: modelData.views.indexOf(bar.view) >= 0

            Rectangle {
                objectName: "cellMark"
                anchors.fill: parent
                visible: place.lit || place.on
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

    Repeater {
        model: 2

        Rectangle {
            width: bar.width
            height: Math.max(2, Theme.paddingSmall / 6)
            y: index * (bar.height - height)
            color: Theme.highlightColor
        }
    }
}
