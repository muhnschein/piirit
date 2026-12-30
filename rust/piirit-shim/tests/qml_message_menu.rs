//! Message menu (#506): one row of icons, each as message allows; face swaps it for emoji, dots
//! for what doesn't fit. Picked by tap, or hold, slide, let go; resting on face or dots swaps.
//!
//! Finger comes from stub `ContextMenu`, modelled on Silica's; real one only on a phone.

#![allow(clippy::expect_used)]

use std::rc::Rc;

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        width: 540
        height: 900
        property string raised: ''
        QtObject { id: appWindow; property bool _dimScreen: false }
        property real across: 540
        ListModel { id: rows }
        Loader { id: list; width: parent.across; height: 3000 }
        // Press that opened menu, on a part of the row: picture, chip.
        Item {
            id: held
            x: 130
            width: 200
            height: 80
            property bool pressed: true
            property real mouseX: 0
            signal positionChanged(var mouse)
        }

        function row(id, changes) {
            var message = {
                message_id: id, text: '', styled_text: '', is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000000, day_number: 19675, sender_name: 'Ada',
                sender_color: '#00875a', is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '', file_name: '', file_mime: '', file_bytes: 0, view_type: 'Text',
                image_width: 0, image_height: 0, is_new: false, has_html: false,
                is_edited: false, download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '', webxdc_summary: '',
                webxdc_icon: '', reactions: '', my_reaction: '', loaded: true,
                is_pinned: false, saved_message_id: 0, original_message_id: 0
            }
            for (var key in changes) { message[key] = changes[key] }
            rows.append(message)
        }
        function load(url) {
            row(1, { text: 'one' })
            row(2, { text: 'two', is_outgoing: true, state: 26 })
            row(3, { view_type: 'Image', file_path: '/tmp/piirit-menu/a b.jpg',
                     file_name: 'sea.jpg', file_mime: 'image/jpeg' })
            row(4, { text: 'four', is_outgoing: true, state: 24 })
            row(5, { text: 'five', saved_message_id: 70, is_pinned: true })
            row(6, { text: 'Ada joined.', is_info: true })
            row(7, { text: 'seven', view_type: 'File', file_path: '/tmp/piirit-menu/b.pdf',
                     file_name: 'b.pdf', file_mime: 'application/pdf',
                     download_state: 'Available' })
            row(8, { text: 'eight', is_outgoing: true, state: 26, file_path: '/tmp/piirit-menu/b.pdf',
                     file_name: 'b.pdf', file_mime: 'application/pdf', view_type: 'File' })
            list.setSource(url, { model: rows })
            if (list.status !== Loader.Ready) { return 'load-failed' }
            var view = list.item
            view.canReact = view.canSend = view.canEdit = view.canPin = true
            view.canDeleteForEveryone = true
            function log(name) {
                return function(a, b) {
                    raised += name + ':' + a + (b === undefined ? '' : ':' + b) + ';'
                }
            }
            view.originalRequested.connect(log('original'))
            view.resendRequested.connect(log('again'))
            view.copyRequested.connect(log('copy'))
            view.forwardRequested.connect(log('forward'))
            view.editRequested.connect(log('edit'))
            view.replyRequested.connect(function(id) { log('reply')(id) })
            view.reactionRequested.connect(log('react'))
            view.reactionPickerRequested.connect(function(id) { log('more')(id) })
            view.saveMessageRequested.connect(log('keep'))
            view.unsaveMessageRequested.connect(log('unkeep'))
            view.saveRequested.connect(log('file'))
            view.pinRequested.connect(log('pin'))
            view.deleteChoiceRequested.connect(log('delete'))
            return 'ok'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function findAll(node, name, out) {
            if (!node) { return out }
            if (node.objectName === name) { out.push(node) }
            var kids = node.children
            for (var i = 0; kids && i < kids.length; i++) { findAll(kids[i], name, out) }
            return out
        }
        /// Menu of message `id`.
        function menuOf(id) {
            return findAll(list.item, 'messageRow', []).filter(function(row) {
                var shown = findIn(row, 'messageDelegate')
                return shown && shown.messageId === id
            })[0].menu
        }
        function setAcross(px) { across = px; return 'ok' }
        function setChannel(on) { list.item.channel = on; return 'ok' }
        function named(menu, step) {
            return findAll(menu, step.split('/')[0], [])[+(step.split('/')[1] || 0)]
        }
        function cells(menu) {
            var bar = findIn(menu, 'messageBar')
            var out = []
            for (var i = 0; i < bar.children.length; i++) {
                if (bar.children[i].emoji !== undefined) { out.push(bar.children[i]) }
            }
            return out
        }
        /// Glyph's drawing, or emoji.
        function drawing(cell) {
            return cell.emoji || ('' + findIn(cell, 'cellIcon').source).split('?file=').pop()
                .split(/[?&]/)[0].split('/').pop().replace('.svg', '')
        }
        /// Seen left to right; lit in brackets, one with lit mark but unlit ink or reverse as '!'.
        function look(menu) {
            var seen = cells(menu).filter(function(cell) { return cell.visible })
            seen.sort(function(a, b) { return a.x - b.x })
            return seen.map(function(cell) {
                var lit = findIn(cell, 'cellMark').visible
                var inked = ('' + findIn(cell, 'cellIcon').source).indexOf('80c0ff') > 0
                return (!cell.emoji && lit !== inked ? '!' : '')
                       + (lit ? '[' + drawing(cell) + ']' : drawing(cell))
            }).join(' ')
        }
        function menuText(id) { return look(menuOf(id)) }
        function shut(menu) {
            menu.close()
            menu.folded()
        }
        /// Rest timer runs out; 'still' if it was not running.
        function rest(menu) {
            var bar = findIn(menu, 'messageBar')
            for (var i = 0; i < bar.data.length; i++) {
                if (bar.data[i].objectName === 'restTimer') {
                    if (!bar.data[i].running) { return 'still' }
                    if (bar.data[i].interval < 200 || bar.data[i].repeat) { return 'interval' }
                    bar.data[i].stop()
                    bar.data[i].triggered()
                    return 'swapped'
                }
            }
            return 'missing'
        }
        function end(menu) { return raised + (menu.active ? ' open: ' + look(menu) : ' closed') }
        /// Taps one after other; menu then: closed, or open and its look.
        function tap(id, path) {
            raised = ''
            var menu = menuOf(id)
            path.split(' ').forEach(function(step) { menu.tap(named(menu, step)) })
            var ended = end(menu)
            shut(menu)
            return ended
        }
        /// Finger slid over `path` (names, 'name/nth', '.' rests, '~' moves on within cell), let go on last: lit on the way,
        /// what was asked, menu then. `how`: 'held' since before menu opened, 'pressed' on open
        /// menu, 'scrolled' held while list scrolled under it.
        function slide(id, how, path) {
            raised = ''
            var menu = menuOf(id)
            var out = []
            if (how === 'pressed') { menu.unfold() } else { menu.hold(held) }
            menu._flickableMoved = how === 'scrolled'
            path.split(' ').forEach(function(step, at) {
                if (step === '.') {
                    out.push(rest(menu))
                    return
                }
                if (step === '~') {
                    held.positionChanged({ x: held.mouseX + 15,
                                           y: held.mapFromItem(menu, 0, 5).y })
                    return
                }
                var target = named(menu, step)
                if (how === 'pressed' && at === 0) { menu.press(target) } else { menu.moveTo(target) }
                var lit = cells(menu).filter(function(cell) {
                    return cell.visible && findIn(cell, 'cellMark').visible
                })
                out.push(lit.map(drawing).join('+') || 'none')
            })
            menu.letGo()
            out.push(end(menu))
            shut(menu)
            return out.join('|')
        }
        /// Finger `x` px into bar, after `view` was tapped if named; let go.
        function letGoAt(id, view, x) {
            raised = ''
            var menu = menuOf(id)
            if (view) { menu.tap(findIn(menu, view)) }
            var bar = findIn(menu, 'messageBar')
            menu.press(bar)
            menu.mouseX = x
            menu.positionChanged({ x: x, y: 5 })
            menu.letGo()
            var ended = end(menu)
            shut(menu)
            return ended
        }
        /// Hold and let go without reaching bar.
        function letGoNowhere(id) {
            raised = ''
            var menu = menuOf(id)
            menu.hold(held)
            held.mouseX = 20
            held.positionChanged({ x: 20, y: 5 })
            menu.letGo()
            var ended = end(menu)
            shut(menu)
            return ended
        }
        /// Slid to bin, letting go went unheeded (list moved): bin stays lit. Then tap elsewhere.
        function tapAfterUnheeded(id) {
            raised = ''
            var menu = menuOf(id)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'deleteItem'))
            menu._flickableMoved = true
            menu.letGo()
            menu.tap(findIn(menu, 'replyItem'))
            return end(menu)
        }
        /// Left showing emoji, opened again.
        function openedAgain(id) {
            var menu = menuOf(id)
            menu.tap(findIn(menu, 'reactItem'))
            var before = findIn(menu, 'messageBar').view
            shut(menu)
            menu.unfold()
            var after = look(menu)
            shut(menu)
            return before + '|' + after
        }
        /// Emoji picked: row while menu folds.
        function pickedFold(id) {
            var menu = menuOf(id)
            menu.tap(findIn(menu, 'reactItem'))
            menu.tap(named(menu, 'reactionOption/1'))
            var folding = look(menu)
            menu.folded()
            return folding
        }
        /// Finger on face, moved by steps of `path` ('x,y' px): '1' where rest began anew.
        function restarts(id, path) {
            var menu = menuOf(id)
            var bar = findIn(menu, 'messageBar')
            var timer = null
            for (var i = 0; i < bar.data.length; i++) {
                if (bar.data[i].objectName === 'restTimer') { timer = bar.data[i] }
            }
            menu.hold(held)
            menu.moveTo(findIn(menu, 'reactItem'))
            var at = held.mapFromItem(findIn(menu, 'reactItem'), 20, 20)
            held.positionChanged(at)
            var began = 0
            function count() { if (timer.running) { began++ } }
            timer.runningChanged.connect(count)
            var out = path.split(' ').map(function(step) {
                began = 0
                at = { x: at.x + +step.split(',')[0], y: at.y + +step.split(',')[1] }
                held.positionChanged(at)
                return began
            }).join('')
            timer.runningChanged.disconnect(count)
            shut(menu)
            return out
        }
        /// Finger gone from face before rest timer ran out, release ignored by Silica.
        function restWithoutFinger(id) {
            var menu = menuOf(id)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'reactItem'))
            held.pressed = false
            var ran = rest(menu)
            var after = look(menu)
            held.pressed = true
            shut(menu)
            return ran + '|' + after
        }
        /// List scrolled as menu opened. Finger then moves 200 px sideways: off bar, before menu
        /// unfolded, or in hold before; comes onto bar and lets go: nothing asked.
        function strayTravel(id, how) {
            raised = ''
            var menu = menuOf(id)
            var bar = findIn(menu, 'messageBar')
            function to(x, y) {
                var at = held.mapFromItem(bar, x, y)
                held.mouseX = at.x
                held.positionChanged(at)
            }
            menu.hold(held)
            menu._flickableMoved = true
            if (how === 'last hold') {
                to(300, 5)
                shut(menu)
                menu.hold(held)
            } else {
                menu._expanded = how !== 'folded'
                to(300, 5)
                menu._expanded = true
                if (how === 'off bar') { to(200, -20) }
            }
            to(100, 5)
            var heeded = !menu._flickableMoved
            menu._flickableMoved = false
            shut(menu)
            return '' + heeded
        }
        /// Showing what list then has no more: icons again. Wider list fits all; chat stops
        /// taking reactions.
        function viewGoes(id) {
            var menu = menuOf(id)
            across = 420
            menu.tap(findIn(menu, 'moreItem'))
            var before = findIn(menu, 'messageBar').view
            across = 540
            var wide = look(menu)
            shut(menu)
            menu.tap(findIn(menu, 'reactItem'))
            list.item.canReact = false
            var bare = look(menu)
            list.item.canReact = true
            shut(menu)
            return before + '|' + wide + '|' + bare
        }
        /// Pin goes (send failed) under a finger on bin: lit, and what letting go asks.
        function pinGoes(id) {
            raised = ''
            var menu = menuOf(id)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'deleteItem'))
            rows.setProperty(id - 1, 'state', 24)
            held.mouseX = held.mapFromItem(menu, 535, 0).x
            held.positionChanged({ x: held.mouseX, y: held.mapFromItem(menu, 0, 5).y })
            var lit = look(menu)
            menu.letGo()
            rows.setProperty(id - 1, 'state', 26)
            return lit + '|' + end(menu)
        }
        /// Each view's cells side by side, bar's end to end; 'x' where not. Sizes drawn.
        function geometry(id) {
            var menu = menuOf(id)
            var bar = findIn(menu, 'messageBar')
            var sizes = {}
            var out = [];
            ['', 'reactItem', 'moreItem'].forEach(function(view) {
                if (view && !findIn(menu, view)) { return }
                if (view) { menu.tap(findIn(menu, view)) }
                var seen = cells(menu).filter(function(cell) { return cell.visible })
                seen.sort(function(a, b) { return a.x - b.x })
                var at = seen[0].x
                var tight = true
                seen.forEach(function(cell) {
                    tight = tight && Math.abs(cell.x - at) < 0.01
                    at = cell.x + cell.width
                    var icon = findIn(cell, 'cellIcon')
                    var glyph = findIn(cell, 'emojiImage')
                    sizes[cell.emoji ? 'emoji' + glyph.width
                          : (drawing(cell) === 'icon-m-add' ? 'plus' : 'icon') + icon.width] = true
                })
                out.push((tight && Math.abs(at - bar.width) < 0.01 ? '' : 'x')
                         + Math.round(seen[0].x) + '+' + seen.length)
                if (view) { menu.tap(findIn(menu, view)) }
            })
            shut(menu)
            return out.join(' ') + ' ' + Object.keys(sizes).sort().join(' ')
        }
        /// Message marked while its menu is open, window undimmed once menu unfolds; menu's own
        /// ground and bar not drawn. Leaves menu open.
        function openRow(id) {
            var menu = menuOf(id)
            var row = findAll(list.item, 'messageRow', []).filter(function(one) {
                return one.menu === menu
            })[0]
            var before = findIn(row, 'messageDelegate').isHeld
            row.openMenu()
            appWindow._dimScreen = true
            menu.unfold()
            return before + ' ' + findIn(row, 'messageDelegate').isHeld + ' '
                   + appWindow._dimScreen + ' ' + menu.backgroundColor.a + ' '
                   + menu.highlightColor.a
        }
        function noticeLit(id) {
            var row = menuOf(id).parent
            row.openMenu()
            var lit = Qt.colorEqual(findIn(row, 'infoLabel').color, Theme.highlightColor)
            row.closeMenu()
            return '' + lit
        }
        function bubbleGround(id) {
            return findIn(menuOf(id).parent, 'bubble').color.a.toFixed(2)
        }
    }
";

/// List's width (stub `itemSizeSmall` 60: 420 fits 7, 540 fits 9), message, row, why.
const LOOKS: [(i32, i32, &str, &str); 12] = [
    (
        540,
        1,
        "react reply forward copy bookmark pin icon-m-delete",
        "someone's text",
    ),
    (
        540,
        2,
        "react reply forward edit copy bookmark pin icon-m-delete",
        "own text",
    ),
    (
        540,
        3,
        "react reply forward bookmark icon-m-downloads pin icon-m-delete",
        "a picture",
    ),
    (
        540,
        4,
        "react send-again reply forward edit copy bookmark icon-m-delete",
        "core refuses to pin a message that failed to send",
    ),
    (
        540,
        5,
        "react reply forward copy bookmark-on pin-on icon-m-delete",
        "saved and pinned",
    ),
    (540, 6, "copy icon-m-delete", "a core notice"),
    (
        540,
        7,
        "react reply copy icon-m-downloads pin icon-m-delete",
        "a file not here yet",
    ),
    (
        540,
        8,
        "react reply forward edit copy bookmark icon-m-downloads pin icon-m-delete",
        "nine fit",
    ),
    (
        420,
        1,
        "react reply forward copy bookmark pin icon-m-delete",
        "seven fit",
    ),
    (
        420,
        2,
        "react reply forward edit copy icon-m-delete more",
        "eight don't: bin stays",
    ),
    (
        420,
        8,
        "react reply forward edit copy icon-m-delete more",
        "nine don't",
    ),
    (
        180,
        8,
        "react reply forward icon-m-delete more",
        "never under five",
    ),
];

/// Views in turn: first cell's x + cells; then sizes: icon sheet 64 with glyph 44, "+" 48 of 64.
const GEOMETRY: [(i32, i32, &str); 3] = [
    (540, 8, "0+9 0+8 emoji44 icon64 plus59"),
    (420, 8, "0+7 0+8 180+4 emoji44 icon64 plus59"),
    (540, 6, "0+2 icon64"),
];

/// Width, message, taps, what came of it.
const TAPS: [(i32, i32, &str, &str); 24] = [
    (540, 1, "replyItem", "reply:1; closed"),
    (540, 1, "forwardItem", "forward:1; closed"),
    (540, 1, "copyItem", "copy:one; closed"),
    (540, 2, "editItem", "edit:2:two; closed"),
    (540, 4, "resendItem", "again:4; closed"),
    (540, 1, "saveMessageItem", "keep:1; closed"),
    (540, 5, "unsaveMessageItem", "unkeep:5; closed"),
    (
        540,
        3,
        "saveItem",
        "file:file:///tmp/piirit-menu/a b.jpg:sea.jpg; closed",
    ),
    (540, 1, "pinItem", "pin:1:true; closed"),
    (540, 5, "unpinItem", "pin:5:false; closed"),
    (540, 2, "deleteItem", "delete:2:true; closed"),
    (
        540,
        1,
        "reactItem",
        " open: [react] 👍 ❤️ 😂 😮 😢 🙏 icon-m-add",
    ),
    (
        420,
        1,
        "reactItem reactItem",
        " open: react reply forward copy bookmark pin icon-m-delete",
    ),
    (540, 1, "reactItem reactionOption/1", "react:1:❤️; closed"),
    (540, 1, "reactItem reactionOption/5", "react:1:🙏; closed"),
    (420, 1, "reactItem reactionOption/5", "react:1:🙏; closed"),
    (540, 1, "reactItem reactionMore", "more:1; closed"),
    (
        420,
        8,
        "moreItem",
        " open: bookmark icon-m-downloads pin [more]",
    ),
    (
        420,
        8,
        "moreItem moreItem",
        " open: react reply forward edit copy icon-m-delete more",
    ),
    (420, 8, "moreItem saveMessageItem", "keep:8; closed"),
    (
        420,
        8,
        "moreItem saveItem",
        "file:file:///tmp/piirit-menu/b.pdf:b.pdf; closed",
    ),
    (420, 8, "moreItem pinItem", "pin:8:true; closed"),
    (420, 8, "deleteItem", "delete:8:true; closed"),
    (
        420,
        8,
        "moreItem moreItem reactItem",
        " open: [react] 👍 ❤️ 😂 😮 😢 🙏 icon-m-add",
    ),
];

/// Message, how, way, lit on it and end, why. 420 px wide.
const SLIDES: [(i32, &str, &str, &str, &str); 15] = [
    (
        1,
        "held",
        "reactItem . ~ .",
        "react|swapped|still| open: [react] 👍 ❤️ 😂 😮 😢 🙏 icon-m-add",
        "moving on within the face after a rest swaps again",
    ),
    (
        1,
        "held",
        "replyItem ~ .",
        "reply|still|reply:1; closed",
        "resting on an action swaps",
    ),
    (
        1,
        "held",
        "replyItem copyItem deleteItem",
        "reply|copy|icon-m-delete|delete:1:false; closed",
        "slide along the icons",
    ),
    (
        1,
        "held",
        "deleteItem replyItem",
        "icon-m-delete|reply|reply:1; closed",
        "slide back",
    ),
    (
        1,
        "pressed",
        "replyItem deleteItem",
        "reply|icon-m-delete|delete:1:false; closed",
        "press on the open menu, slide",
    ),
    (
        1,
        "scrolled",
        "replyItem deleteItem",
        "none|icon-m-delete|delete:1:false; closed",
        "slide sideways only, after the list scrolled to fit the menu",
    ),
    (
        5,
        "scrolled",
        "deleteItem deleteItem",
        "none|none| open: react reply forward copy bookmark-on pin-on icon-m-delete",
        "a finger that rests while the list scrolls picks nothing",
    ),
    (
        1,
        "held",
        "reactItem . reactionOption/2",
        "react|swapped|react+😂|react:1:😂; closed",
        "rest on the face, slide to an emoji",
    ),
    (
        1,
        "held",
        "reactItem . reactionMore",
        "react|swapped|react+icon-m-add|more:1; closed",
        "rest on the face, slide to +",
    ),
    (
        1,
        "held",
        "reactItem .",
        "react|swapped| open: [react] 👍 ❤️ 😂 😮 😢 🙏 icon-m-add",
        "letting go on the face after a rest swaps back",
    ),
    (
        1,
        "held",
        "reactItem . .",
        "react|swapped|still| open: [react] 👍 ❤️ 😂 😮 😢 🙏 icon-m-add",
        "one rest swaps more than once",
    ),
    (
        1,
        "held",
        "reactItem . reactionOption/0 reactItem . replyItem",
        "react|swapped|react+👍|react|swapped|reply|reply:1; closed",
        "rest again to go back",
    ),
    (
        1,
        "held",
        "reactItem",
        "react| open: [react] 👍 ❤️ 😂 😮 😢 🙏 icon-m-add",
        "let go on the face before it swapped",
    ),
    (
        1,
        "held",
        "reactItem replyItem .",
        "react|reply|still|reply:1; closed",
        "passing over the face swaps",
    ),
    (
        8,
        "held",
        "moreItem . saveItem",
        "more|swapped|icon-m-downloads+more|file:file:///tmp/piirit-menu/b.pdf:b.pdf; closed",
        "rest on the dots, slide to a hidden icon",
    ),
];

/// Steps of a finger on the face (`paddingMedium` 8), whether rest began anew at each.
const STIRS: [(&str, &str); 4] = [
    ("3,0 -3,2 2,-2", "000"),
    ("20,0 1,1", "10"),
    ("0,10 0,-10", "11"),
    ("5,0 5,0 5,0", "010"),
];

/// Width, view tapped open, finger's x, end. Message 8.
const EDGES: [(i32, &str, i32, &str); 5] = [
    (540, "", -5, " open: [react] 👍 ❤️ 😂 😮 😢 🙏 icon-m-add"),
    (540, "", 545, "delete:8:true; closed"),
    (
        420,
        "moreItem",
        100,
        " open: bookmark icon-m-downloads pin [more]",
    ),
    (420, "moreItem", 185, "keep:8; closed"),
    (420, "reactItem", 425, "more:8; closed"),
];

#[test]
#[allow(clippy::too_many_lines)]
fn every_choice_in_a_message_menu_is_picked_by_tap_and_by_slide() {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");

    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_handle = engine.handle();
    let steps = common::Steps::default();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            QString::from_qvariant(engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            ))
            .unwrap_or_default()
        }};
    }

    let mut plan = common::Plan::default();
    let recorded = Rc::clone(&steps);
    plan.after(1, move || {
        let url = QString::from(common::component_url("ConversationList.qml"));
        common::record(&recorded, "load", call!("load", url));
    });
    let recorded = Rc::clone(&steps);
    plan.after(1, move || {
        for (width, id, _, _) in LOOKS {
            call!("setAcross", width);
            common::record(&recorded, &format!("{width}/{id}"), call!("menuText", id));
        }
        for (width, id, _) in GEOMETRY {
            call!("setAcross", width);
            common::record(
                &recorded,
                &format!("{width}/{id} cells"),
                call!("geometry", id),
            );
        }
        for (width, id, path, _) in TAPS {
            call!("setAcross", width);
            common::record(
                &recorded,
                &format!("{width}/{id} {path}"),
                call!("tap", id, QString::from(path)),
            );
        }
        for (id, how, path, _, _) in SLIDES {
            call!("setAcross", 420);
            let ended = call!("slide", id, QString::from(how), QString::from(path));
            common::record(&recorded, &format!("{how} {path}"), ended);
        }
        for (width, view, x, _) in EDGES {
            call!("setAcross", width);
            let ended = call!("letGoAt", 8, QString::from(view), x);
            common::record(&recorded, &format!("{view}@{x}"), ended);
        }
        call!("setAcross", 540);
        for (name, id) in [
            ("letGoNowhere", 1),
            ("tapAfterUnheeded", 1),
            ("openedAgain", 1),
            ("pinGoes", 2),
            ("viewGoes", 8),
            ("pickedFold", 1),
            ("restWithoutFinger", 1),
        ] {
            common::record(&recorded, name, call!(name, id));
        }
        for (path, _) in STIRS {
            let began = call!("restarts", 1, QString::from(path));
            common::record(&recorded, path, began);
        }
        for how in ["off bar", "folded", "last hold"] {
            common::record(&recorded, how, call!("strayTravel", 1, QString::from(how)));
        }
        call!("setAcross", 300);
        call!("setChannel", true);
        common::record(
            &recorded,
            "channel",
            call!("tap", 1, QString::from("reactItem")),
        );
        call!("setChannel", false);
        common::record(&recorded, "notice-held", call!("noticeLit", 6));
        common::record(&recorded, "openRow", call!("openRow", 1));
    });
    let recorded = Rc::clone(&steps);
    plan.until(1, 30, move |last| {
        let ground = call!("bubbleGround", 1);
        let done = last || ground.to_string() == "0.60";
        if done {
            common::record(&recorded, "bubble", ground);
            engine_handle.quit();
        }
        done
    });
    plan.run();
    engine.exec();

    let steps = steps.borrow();
    let context = format!("steps: {steps:?}");
    let expect = |label: &str, expected: &str, why: &str| {
        assert_eq!(
            common::value_of(&steps, label),
            expected,
            "{label}: {why}. {context}"
        );
    };
    expect("load", "ok", "the list did not load");
    for (width, id, expected, why) in LOOKS {
        expect(&format!("{width}/{id}"), expected, why);
    }
    for (width, id, expected) in GEOMETRY {
        let label = format!("{width}/{id} cells");
        expect(
            &label,
            expected,
            "cells leave gaps, or glyphs differ in size",
        );
    }
    for (width, id, path, expected) in TAPS {
        expect(
            &format!("{width}/{id} {path}"),
            expected,
            "tapped one after the other",
        );
    }
    for (_, how, path, expected, why) in SLIDES {
        expect(&format!("{how} {path}"), expected, why);
    }
    for (path, expected) in STIRS {
        expect(
            path,
            expected,
            "a slow pass counts as rest, or a tremor doesn't",
        );
    }
    for (_, view, x, expected) in EDGES {
        expect(
            &format!("{view}@{x}"),
            expected,
            "let go at the bar's edge, or on its blank part",
        );
    }
    for (label, expected, why) in [
        ("letGoNowhere", " open: react reply forward copy bookmark pin icon-m-delete",
         "let go short of the bar"),
        ("tapAfterUnheeded", "reply:1; closed", "a tap runs the cell lit before, not the one tapped"),
        ("openedAgain", "reactions|react reply forward copy bookmark pin icon-m-delete",
         "a menu opens as it was left"),
        ("pinGoes",
         "react send-again reply forward edit copy bookmark [icon-m-delete]|delete:2:true; closed",
         "another icon is lit than is run once one goes under the finger"),
        (
            "viewGoes",
            "rest|react reply forward edit copy bookmark icon-m-downloads pin icon-m-delete|\
             reply forward edit copy bookmark icon-m-downloads pin icon-m-delete",
            "a view stays with nothing in it",
        ),
        (
            "openRow",
            "false true false 0 0",
            "the message is not marked, the chat is dimmed, or Silica's own colours show",
        ),
        (
            "pickedFold",
            "[react] 👍 [❤️] 😂 😮 😢 🙏 icon-m-add",
            "another cell flashes while the menu folds",
        ),
        (
            "restWithoutFinger",
            "swapped|[react] reply forward copy bookmark pin icon-m-delete",
            "the row swaps with no finger on it",
        ),
        ("off bar", "false", "travel off the bar counts"),
        ("folded", "false", "travel before the menu unfolded counts"),
        ("last hold", "false", "travel of the hold before counts"),
        ("notice-held", "true", "a held notice is not marked"),
        ("bubble", "0.60", "the bubble does not show its mark"),
        ("channel", " open: [react] 👍 👎 ❤️ 😂 🙁", "a channel takes five reactions, no others"),
    ] {
        expect(label, expected, why);
    }

    // Own drawings as big as stock ones and emoji beside them: longer side 44 of 64.
    let art = common::art_dir().join("menu");
    let mut drawn = 0;
    for entry in std::fs::read_dir(&art).expect("own menu icons") {
        let file = entry.expect("own menu icon").path();
        let side = longer_side(&file.to_string_lossy());
        assert!(
            (42..=45).contains(&side),
            "{}: {side} of 64",
            file.display()
        );
        drawn += 1;
    }
    assert_eq!(drawn, 14, "not every own menu icon was measured");
}

/// Longer side of what is drawn (red on black).
fn longer_side(file: &str) -> u32 {
    let image = QImage::load_from_file(QString::from(file));
    let size = image.size();
    assert_eq!((size.width, size.height), (64, 64), "{file}");
    let inked: Vec<(u32, u32)> = (0..64)
        .flat_map(|y| (0..64).map(move |x| (x, y)))
        .filter(|&(x, y)| image.get_pixel_color(x, y).get_rgba().0 > 40)
        .collect();
    let extent = |of: fn(&(u32, u32)) -> u32| {
        let least = inked.iter().map(of).min().expect("something drawn");
        inked
            .iter()
            .map(of)
            .max()
            .expect("something drawn")
            .abs_diff(least)
    };
    extent(|at| at.0).max(extent(|at| at.1))
}
