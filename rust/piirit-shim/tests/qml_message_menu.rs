//! Message menu (#506): one row of icons, each as message allows; face swaps it for emoji, dots
//! for what doesn't fit. Picked by tap, or hold, slide, let go; resting on face or dots swaps.
//! Under a sliding finger it grows: name on top, room for finger below; list moves along.
//!
//! Finger comes from stub `ContextMenu`, modelled on Silica's; real one only on a phone.

#![allow(clippy::expect_used)]

use std::rc::Rc;

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        width: 540
        height: 900
        property string raised: ''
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
            signal released(var mouse)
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
            view.openRequested.connect(function(url) { log('open')(url) })
            view.pinRequested.connect(log('pin'))
            view.infoRequested.connect(log('info'))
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
        /// Row's menu, row as on opening it: Silica's is open till menu has folded, and grows by
        /// its height.
        function menuOf(id) {
            var row = findAll(list.item, 'messageRow', []).filter(function(row) {
                var shown = findIn(row, 'messageDelegate')
                return shown && shown.messageId === id
            })[0]
            row.menuHeight = Qt.binding(function() { return row.menu.height })
            row.closeMenu()
            if (row.menu.height > 0) { row.menu.folded() }
            row.openMenu()
            return row.menu
        }
        function setAcross(px) { across = px; return 'ok' }
        function setTall(px) { list.height = px; return 'ok' }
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
        /// Seen left to right; '*' finger's cell, in brackets if icon is lit.
        function look(menu) {
            var seen = cells(menu).filter(function(cell) { return cell.visible })
            seen.sort(function(a, b) { return a.x - b.x })
            return seen.map(function(cell) {
                var inked = ('' + findIn(cell, 'cellIcon').source).indexOf('80c0ff') > 0
                return (findIn(cell, 'cellMark').visible ? '*' : '')
                       + (inked ? '[' + drawing(cell) + ']' : drawing(cell))
            }).join(' ')
        }
        function menuText(id) { return look(menuOf(id)) }
        function shut(menu) {
            menu.close()
            // Folded already.
            if (!menu.parent) { return }
            menu.parent.closeMenu()
            menu.folded()
        }
        function timerOf(menu, name) {
            var bar = findIn(menu, 'messageBar')
            for (var i = 0; i < bar.data.length; i++) {
                if (bar.data[i].objectName === name) { return bar.data[i] }
            }
            return null
        }
        /// Rest timer runs out; 'still' if it was not running.
        function rest(menu) {
            var timer = timerOf(menu, 'restTimer')
            if (!timer.running) { return 'still' }
            if (timer.interval < 200 || timer.repeat) { return 'interval' }
            timer.stop()
            timer.triggered()
            return 'swapped'
        }
        /// Whether bar has grown after `how`.
        function grows(id, how) {
            var menu = menuOf(id)
            var bar = findIn(menu, 'messageBar')
            var reply = findIn(menu, 'replyItem')
            function pressRunsOut() {
                var timer = timerOf(menu, 'pressTimer')
                var ran = timer.running && timer.interval > 100
                timer.stop()
                timer.triggered()
                return ran
            }
            switch (how) {
            case 'hold short of it':
                menu.hold(held)
                held.positionChanged({ x: 20, y: 5 })
                break
            case 'hold, slide on':
                menu.hold(held)
                menu.moveTo(reply)
                break
            case 'opened again':
                menu.hold(held)
                menu.moveTo(reply)
                shut(menu)
                menu.unfold()
                break
            case 'tap':
                menu.press(reply)
                break
            case 'tap, tremor':
                menu.press(reply)
                menu.positionChanged({ x: menu.mouseX + 3, y: 3 })
                break
            case 'press, slide':
                menu.press(reply)
                menu.positionChanged({ x: menu.mouseX + 9, y: 0 })
                break
            case 'press, stay':
                menu.press(reply)
                if (!pressRunsOut()) { return 'no timer' }
                break
            case 'tapped long ago':
                menu.press(reply)
                menu.pressed = false
                pressRunsOut()
                break
            case 'press beside icons':
                menu.tap(findIn(menu, 'moreItem'))
                menu.press(bar)
                menu.mouseX = 20
                menu.positionChanged({ x: 20, y: 0 })
                pressRunsOut()
                break
            }
            var grown = bar.grown && bar.height === 180 ? 'grown'
                        : !bar.grown && bar.height === 60 ? 'flat' : 'neither'
            menu.pressed = false
            shut(menu)
            return grown
        }
        /// Bar once grown finger did `how`.
        function folds(id, how) {
            var menu = menuOf(id)
            var bar = findIn(menu, 'messageBar')
            var reply = findIn(menu, 'replyItem')
            var off = timerOf(menu, 'offTimer')
            var out = []
            function note() {
                out.push((bar.grown ? 'grown' : 'flat') + (off.running ? ' waits' : '')
                         + (bar.under ? ' ' + bar.under.name : '') )
            }
            function waited() {
                if (off.interval < 50 || off.repeat) { out.push('interval') }
                off.stop()
                off.triggered()
                note()
            }
            if (how.indexOf('pressed') === 0) {
                menu.press(reply)
                menu.positionChanged({ x: menu.mouseX + 9, y: 0 })
            } else {
                menu.hold(held)
                menu.moveTo(reply)
            }
            menu.height = 180
            switch (how.split(', ')[1]) {
            case 'off above':
                menu.leave(-1)
                note()
                waited()
                menu.height = 60
                menu.leave(-50)
                note()
                // Ours may hear a move before menu lights the entry: next one counts.
                menu.moveTo(reply)
                menu.moveTo(reply)
                menu.height = 180
                menu.moveTo(reply)
                break
            case 'back where pressed':
                var at = menu.mapFromItem(reply, reply.width / 2, 0).x
                menu.leave(-1)
                waited()
                menu.height = 60
                menu._setHighlightedItem(bar)
                menu.positionChanged({ x: at, y: 0 })
                break
            case 'off below':
                menu.leave(180)
                note()
                menu.leave(300)
                waited()
                break
            case 'at edges':
                menu.leave(0)
                note()
                menu.leave(179)
                break
            case 'slip':
                menu.leave(181)
                note()
                menu.moveTo(reply)
                break
            case 'before it unfolds':
                menu.height = 60
                menu._expanded = false
                menu.leave(-20)
                note()
                menu.height = 180
                waited()
                break
            case 'as it unfolds':
                menu._expanded = false
                menu.leave(-20)
                note()
                waited()
                break
            case 'let go off':
                menu.leave(200)
                menu.letGo(held.mapFromItem(menu, 100, 200))
                break
            case 'let go on face':
                menu.moveTo(findIn(menu, 'reactItem'))
                menu.letGo()
                out.push(bar.view)
                break
            case 'cancelled':
                menu.leave()
                held.pressed = false
                break
            }
            note()
            menu._expanded = true
            menu.pressed = false
            shut(menu)
            return out.join(', ')
        }
        /// Grown bar, then folded one, at heights menu goes through: height, then from menu's top
        /// middle of icons, top of name, foot of finger's mark; name's opacity.
        function layers(id) {
            var menu = menuOf(id)
            var bar = findIn(menu, 'messageBar')
            menu.hold(held)
            var reply = findIn(menu, 'replyItem')
            menu.moveTo(reply)
            var label = findIn(bar, 'underLabel')
            var mark = findIn(reply, 'cellMark')
            var icon = findIn(reply, 'cellIcon')
            function drawn() {
                return [60, 120, 180, 90, 30].map(function(height) {
                    menu.height = height
                    var top = height - bar.height
                    return [height, top + reply.y + icon.y + icon.height / 2, top + label.y,
                            top + reply.y + mark.y + mark.height, label.opacity].join(',')
                }).join(' ')
            }
            var out = [drawn()]
            bar.fold()
            out.push(drawn())
            shut(menu)
            return out.join('|')
        }
        /// Names shown as finger goes along `path`, then off.
        function names(id, path) {
            var menu = menuOf(id)
            var label = findIn(menu, 'underLabel')
            menu.hold(held)
            var out = path.split(' ').map(function(step) {
                if (step === '.') { rest(menu) } else { menu.moveTo(named(menu, step)) }
                return label.text
            })
            menu.leave()
            out.push(label.text)
            shut(menu)
            return out.join('|')
        }
        function words(id) {
            return findIn(menuOf(id), 'messageBar').layout.cells.map(function(cell) {
                return cell.label
            }).join('|')
        }
        /// How far list scrolled as grown menu unfolds, then folds; its bottom margin. Silica
        /// scrolled 20 to fit the flat one.
        function listFollows(id) {
            var view = list.item
            var menu = menuOf(id)
            var row = menu.parent
            var from = view.contentY
            menu.hold(held)
            view.contentY += 20
            var out = ['margin ' + (view.bottomMargin > 0)]
            menu.moveTo(findIn(menu, 'replyItem'))
            out.push('margin ' + (view.bottomMargin >= 120))
            menu._flickableMoved = true
            out.push('heeded ' + !menu._flickableMoved)
            function at(height) {
                menu.height = height
                out.push(height + ':' + Math.round(view.contentY - from))
            }
            at(120)
            at(180)
            findIn(menu, 'messageBar').fold()
            out.push('folds')
            at(90)
            at(60)
            out.push('margin ' + (view.bottomMargin >= 120))
            menu._flickableMoved = true
            out.push('heeded ' + !menu._flickableMoved)
            menu.leave()
            // Row above grows.
            view.contentY -= 5
            menu.moveTo(findIn(menu, 'replyItem'))
            at(180)
            menu.close()
            at(90)
            at(0)
            shut(menu)
            out.push('margin ' + (view.bottomMargin > 0 || row.menuStretched))
            return out.join(' ')
        }
        /// Message near top of screen: how far menu's top moves as menu opens, where it stands
        /// grown, how far it moved once folded.
        function nearTop(id) {
            var view = list.item
            var menu = menuOf(id)
            var row = menu.parent
            view.contentY = row.y
            view.menuOpened(row)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'replyItem'))
            function top() { return Math.round(row.y - view.contentY + row.contentHeight) }
            var before = top()
            var out = [60, 180].map(function(height) { menu.height = height; return top() })
            findIn(menu, 'messageBar').fold()
            menu.height = 60
            out.push(top())
            shut(menu)
            return (out[0] - before) + ' ' + out[1] + ' ' + (out[2] - before)
        }
        /// Page covers chat with menu grown, then menu folds: how far off chat is on return.
        function leftGrown(id) {
            var view = list.item
            var menu = menuOf(id)
            var from = view.contentY = 400
            view.menuOpened(menu.parent)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'replyItem'))
            menu.height = 180
            view.stickToBottom = false
            view.rememberPlace()
            shut(menu)
            view.contentY = from + 50
            view.restorePlace()
            var off = Math.round(view.contentY - from)
            view.releaseRow()
            return off
        }
        /// List sent to its end over grown menu: how far folding moves it then.
        function endOverGrown(id) {
            var view = list.item
            var menu = menuOf(id)
            view.contentY = 400
            view.menuOpened(menu.parent)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'replyItem'))
            menu.height = 180
            view.jumpToNewest()
            var from = view.contentY
            menu.close()
            menu.height = 90
            var off = view.contentY - from
            shut(menu)
            return off
        }
        /// Let go while menu unfolds to its grown height, or (`opening`) to its first.
        function letGoUnfolding(id, where) {
            raised = ''
            var menu = menuOf(id)
            menu.hold(held)
            if (where === 'opening') {
                menu._flickableMoved = true
            } else {
                menu.moveTo(findIn(menu, 'replyItem'))
            }
            menu._expanded = false
            var y = where === 'below' ? menu.height + 1 : where === 'inside' ? 5 : -1
            if (where === 'left before') {
                menu.leave(y)
                menu._expanded = true
            }
            menu.letGo(held.mapFromItem(menu, 100, y))
            menu._expanded = true
            var ended = end(menu) + (menu._flickableMoved ? ' unheeded' : '')
            menu._flickableMoved = false
            shut(menu)
            return ended
        }
        /// Taps on row itself, menu closed, then open.
        function rowTaps(id) {
            raised = ''
            var row = menuOf(id).parent
            row.closeMenu()
            row.clicked()
            row.openMenu()
            row.clicked()
            row.closeMenu()
            return raised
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
        /// Slid to bin, hold taken away (no release): bin stays lit. Then tap elsewhere.
        function tapAfterCancel(id) {
            raised = ''
            var menu = menuOf(id)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'deleteItem'))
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
            menu.press(named(menu, 'reactionOption/1'))
            menu.letGo()
            var folding = look(menu)
            menu.folded()
            return folding
        }
        /// `how`: entry picked ('none': tap beside menu), key and value of message that change,
        /// 'early' before menu closes. Row while menu folds, then opened again
        /// before it has folded.
        function flips(id, how) {
            var item = how.split(' ')[0]
            var key = how.split(' ')[1]
            var value = JSON.parse(how.split(' ')[2])
            var menu = menuOf(id)
            var view = list.item
            var was = rows.get(id - 1)[key]
            function change() { rows.setProperty(id - 1, key, value) }
            function seen() {
                return look(menu) + ' ' + findIn(menu, 'underLabel').text
            }
            menu.unfold()
            var before
            var cell = cells(menu)[0]
            if (item === 'none') {
                before = seen()
                menu.close()
            } else {
                if (!findIn(menu, item).visible) { menu.tap(findIn(menu, 'moreItem')) }
                menu.press(findIn(menu, item))
                before = seen()
                if (how.split(' ')[3] === 'early') { view.pinRequested.connect(change) }
                menu.letGo()
                view.pinRequested.disconnect(change)
            }
            change()
            var folding = seen()
            var out = folding === before ? 'kept' : before + ' > ' + folding
            if (cells(menu)[0] !== cell) { out += ' drawn anew' }
            menu.unfold()
            menu._setHighlightedItem(null)
            out += '|' + look(menu)
            shut(menu)
            rows.setProperty(id - 1, key, was)
            return out
        }
        /// Finger on face, moved by steps of `path` ('x,y' px): '1' where rest began anew.
        function restarts(id, path) {
            var menu = menuOf(id)
            var timer = timerOf(menu, 'restTimer')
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
    }
";

/// List's width (stub `itemSizeSmall` 60: 420 fits 7, 540 fits 9), message, row, why.
const LOOKS: [(i32, i32, &str, &str); 12] = [
    (
        540,
        1,
        "react reply forward copy bookmark pin info icon-m-delete",
        "someone's text",
    ),
    (
        540,
        2,
        "react reply forward edit copy bookmark pin info icon-m-delete",
        "own text: nine fit",
    ),
    (
        540,
        3,
        "react reply forward bookmark icon-m-downloads pin info icon-m-delete",
        "a picture",
    ),
    (
        540,
        4,
        "react send-again reply forward edit copy bookmark info icon-m-delete",
        "core refuses to pin a message that failed to send",
    ),
    (
        540,
        5,
        "react reply forward copy bookmark-on pin-on info icon-m-delete",
        "saved and pinned",
    ),
    (540, 6, "copy info icon-m-delete", "a core notice"),
    (
        540,
        7,
        "react reply copy icon-m-downloads pin info icon-m-delete",
        "a file not here yet",
    ),
    (
        540,
        8,
        "react reply forward edit copy bookmark icon-m-downloads icon-m-delete more",
        "ten don't: bin stays",
    ),
    (
        420,
        1,
        "react reply forward copy bookmark icon-m-delete more",
        "eight don't",
    ),
    (
        420,
        2,
        "react reply forward edit copy icon-m-delete more",
        "nine don't",
    ),
    (
        420,
        8,
        "react reply forward edit copy icon-m-delete more",
        "ten don't",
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
    (540, 8, "0+9 0+8 360+3 emoji44 icon64 plus59"),
    (420, 8, "0+7 0+8 120+5 emoji44 icon64 plus59"),
    (540, 6, "0+3 icon64"),
];

/// Width, message, taps, what came of it.
const TAPS: [(i32, i32, &str, &str); 26] = [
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
    (540, 2, "infoItem", "info:2; closed"),
    (420, 8, "moreItem infoItem", "info:8; closed"),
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
        " open: react reply forward copy bookmark icon-m-delete more",
    ),
    (540, 1, "reactItem reactionOption/1", "react:1:❤️; closed"),
    (540, 1, "reactItem reactionOption/5", "react:1:🙏; closed"),
    (420, 1, "reactItem reactionOption/5", "react:1:🙏; closed"),
    (540, 1, "reactItem reactionMore", "more:1; closed"),
    (
        420,
        8,
        "moreItem",
        " open: bookmark icon-m-downloads pin info [more]",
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
        "none|none| open: react reply forward copy bookmark-on icon-m-delete more",
        "a finger that rests while the list scrolls picks nothing",
    ),
    (
        1,
        "held",
        "reactItem . reactionOption/2",
        "react|swapped|😂|react:1:😂; closed",
        "rest on the face, slide to an emoji",
    ),
    (
        1,
        "held",
        "reactItem . reactionMore",
        "react|swapped|icon-m-add|more:1; closed",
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
        "react|swapped|👍|react|swapped|reply|reply:1; closed",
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
        "more|swapped|icon-m-downloads|file:file:///tmp/piirit-menu/b.pdf:b.pdf; closed",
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

/// Finger, bar after it. Message 8.
const GROWS: [(&str, &str); 9] = [
    ("hold short of it", "flat"),
    ("hold, slide on", "grown"),
    ("opened again", "flat"),
    ("tap", "flat"),
    ("tap, tremor", "flat"),
    ("press, slide", "grown"),
    ("press, stay", "grown"),
    ("tapped long ago", "flat"),
    ("press beside icons", "flat"),
];

/// Message, what is picked and changes, row on opening again.
const FLIPS: [(i32, &str, &str); 8] = [
    (
        1,
        "saveMessageItem saved_message_id 70",
        "react reply forward copy bookmark-on pin info icon-m-delete",
    ),
    (
        5,
        "unsaveMessageItem saved_message_id 0",
        "react reply forward copy bookmark pin-on info icon-m-delete",
    ),
    (
        1,
        "pinItem is_pinned true",
        "react reply forward copy bookmark pin-on info icon-m-delete",
    ),
    (
        1,
        "pinItem is_pinned true early",
        "react reply forward copy bookmark pin-on info icon-m-delete",
    ),
    (
        5,
        "unpinItem is_pinned false",
        "react reply forward copy bookmark-on pin info icon-m-delete",
    ),
    (
        4,
        "resendItem state 20",
        "react reply forward edit copy bookmark pin info icon-m-delete",
    ),
    (
        8,
        "pinItem is_pinned true behind-dots",
        "react reply forward edit copy icon-m-delete more",
    ),
    (
        1,
        "none is_pinned true",
        "react reply forward copy bookmark pin-on info icon-m-delete",
    ),
];

/// Finger once menu grew, bar after each step of it. Message 8.
const FOLDS: [(&str, &str); 14] = [
    (
        "held, off above",
        "grown waits, flat, flat, grown replyItem",
    ),
    ("held, off below", "grown waits, flat, flat"),
    ("held, at edges", "grown, grown"),
    ("held, slip", "grown waits, grown replyItem"),
    (
        "held, before it unfolds",
        "grown waits editItem, grown editItem, grown editItem",
    ),
    ("held, as it unfolds", "grown waits editItem, flat, flat"),
    ("held, let go off", "flat"),
    ("held, let go on face", "reactions, flat"),
    ("held, cancelled", "flat"),
    (
        "pressed, off above",
        "grown waits, flat, flat, grown replyItem",
    ),
    ("pressed, off below", "grown waits, flat, flat"),
    ("pressed, back where pressed", "flat, grown replyItem"),
    ("pressed, slip", "grown waits, grown replyItem"),
    ("pressed, let go on face", "reactions, flat"),
];

/// Message, name of each of its cells. 540 px wide, all fit.
const WORDS: [(i32, &str); 5] = [
    (
        2,
        "Reactions|React|React|React|React|React|React|Other emoji|\
         Reply|Forward|Edit|Copy|Save message|Pin|Message info|Delete",
    ),
    (
        3,
        "Reactions|React|React|React|React|React|React|Other emoji|\
         Reply|Forward|Save message|Save to device|Pin|Message info|Delete",
    ),
    (
        4,
        "Reactions|React|React|React|React|React|React|Other emoji|\
         Send again|Reply|Forward|Edit|Copy|Save message|Message info|Delete",
    ),
    (
        5,
        "Reactions|React|React|React|React|React|React|Other emoji|\
         Reply|Forward|Copy|Unsave|Unpin|Message info|Delete",
    ),
    (6, "Copy|Message info|Delete"),
];

/// Width, view tapped open, finger's x, end. Message 8.
const EDGES: [(i32, &str, i32, &str); 5] = [
    (540, "", -5, " open: [react] 👍 ❤️ 😂 😮 😢 🙏 icon-m-add"),
    (540, "", 545, " open: pin info [more]"),
    (
        420,
        "moreItem",
        100,
        " open: bookmark icon-m-downloads pin info [more]",
    ),
    (420, "moreItem", 125, "keep:8; closed"),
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
            ("tapAfterCancel", 1),
            ("openedAgain", 1),
            ("pinGoes", 2),
            ("viewGoes", 1),
            ("pickedFold", 1),
            ("restWithoutFinger", 1),
        ] {
            common::record(&recorded, name, call!(name, id));
        }
        for (path, _) in STIRS {
            let began = call!("restarts", 1, QString::from(path));
            common::record(&recorded, path, began);
        }
        for (id, _) in WORDS {
            common::record(&recorded, &format!("words {id}"), call!("words", id));
        }
        common::record(&recorded, "layers", call!("layers", 1));
        common::record(&recorded, "follows", call!("listFollows", 5));
        common::record(&recorded, "rowTaps", call!("rowTaps", 3));
        for place in ["inside", "below", "above", "left before", "opening"] {
            let ended = call!("letGoUnfolding", 1, QString::from(place));
            common::record(&recorded, place, ended);
        }
        call!("setAcross", 420);
        for (how, _) in GROWS {
            let grown = call!("grows", 8, QString::from(how));
            common::record(&recorded, how, grown);
        }
        for (how, _) in FOLDS {
            let folded = call!("folds", 8, QString::from(how));
            common::record(&recorded, how, folded);
        }
        let path = QString::from("replyItem moreItem . saveItem . moreItem");
        common::record(&recorded, "names", call!("names", 8, path));
        call!("setAcross", 540);
        for (id, how, _) in FLIPS {
            call!("setAcross", if id == 8 { 420 } else { 540 });
            let flipped = call!("flips", id, QString::from(how));
            common::record(&recorded, how, flipped);
        }
        for how in ["off bar", "folded", "last hold"] {
            common::record(&recorded, how, call!("strayTravel", 1, QString::from(how)));
        }
        call!("setTall", 600);
        common::record(&recorded, "nearTop", call!("nearTop", 5));
        common::record(&recorded, "leftGrown", call!("leftGrown", 5));
        common::record(&recorded, "endOverGrown", call!("endOverGrown", 5));
        call!("setTall", 3000);
        call!("setAcross", 300);
        call!("setChannel", true);
        common::record(
            &recorded,
            "channel",
            call!("tap", 1, QString::from("reactItem")),
        );
        engine_handle.quit();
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
    for (how, expected) in GROWS {
        expect(how, expected, "a tap grows the menu, or a slide doesn't");
    }
    for (how, expected) in FOLDS {
        expect(
            how,
            expected,
            "menu is grown without a finger, or folds under it",
        );
    }
    for (_, how, reopened) in FLIPS {
        expect(
            how,
            &format!("kept|{reopened}"),
            "an icon changes while the menu folds, or stays old after",
        );
    }
    for (id, expected) in WORDS {
        expect(&format!("words {id}"), expected, "an icon's name is wrong");
    }
    for (_, view, x, expected) in EDGES {
        expect(
            &format!("{view}@{x}"),
            expected,
            "let go at the bar's edge, or on its blank part",
        );
    }
    for (label, expected, why) in [
        ("letGoNowhere", " open: react reply forward copy bookmark pin info icon-m-delete",
         "let go short of the bar"),
        ("tapAfterCancel", "reply:1; closed", "a tap runs the cell lit before, not the one tapped"),
        ("openedAgain", "reactions|react reply forward copy bookmark pin info icon-m-delete",
         "a menu opens as it was left"),
        ("pinGoes",
         "react send-again reply forward edit copy bookmark info *[icon-m-delete]|delete:2:true; closed",
         "another icon is lit than is run once one goes under the finger"),
        (
            "viewGoes",
            "rest|react reply forward copy bookmark pin info icon-m-delete|\
             reply forward copy bookmark pin info icon-m-delete",
            "a view stays with nothing in it",
        ),
        (
            "pickedFold",
            "[react] 👍 *❤️ 😂 😮 😢 🙏 icon-m-add",
            "another cell flashes while the menu folds",
        ),
        (
            "restWithoutFinger",
            "swapped|*[react] reply forward copy bookmark pin info icon-m-delete",
            "the row swaps with no finger on it",
        ),
        ("names", "Reply|More|More|Save to device|Save to device|More|",
         "the name is not that of the icon under the finger"),
        ("layers", "60,30,0,60,0 120,60,0,120,0.5 180,90,0,180,1 90,45,0,90,0.25 30,0,-30,30,0|\
         60,30,0,60,0 120,60,0,120,0.5 180,90,0,180,1 90,45,0,90,0.25 30,0,-30,30,0",
         "icons and name jump as the menu grows or folds"),
        ("follows", "margin false margin true heeded true 120:80 180:140 folds 90:50 60:20 margin true heeded true 180:135 \
         90:68 0:0 margin false",
         "the list doesn't move along with the grown menu, or doesn't come back"),
        ("inside", "reply:1; closed", "a finger let go while the menu grows picks nothing"),
        ("below", " open: react reply forward copy bookmark pin info icon-m-delete",
         "a finger let go below a growing menu picks"),
        ("above", " open: react reply forward copy bookmark pin info icon-m-delete",
         "a finger let go above a growing menu picks"),
        ("left before", " open: react reply forward copy bookmark pin info icon-m-delete",
         "a finger that left as the menu grew picks"),
        ("rowTaps", "open:file:///tmp/piirit-menu/a b.jpg;",
         "a tap that misses the changing menu opens the message"),
        ("opening", " open: react reply forward copy bookmark pin info icon-m-delete unheeded",
         "a finger let go while the menu opens is passed on"),
        ("off bar", "false", "travel off the bar counts"),
        ("folded", "false", "travel before the menu unfolded counts"),
        ("last hold", "false", "travel of the hold before counts"),
        ("nearTop", "0 0 0", "menu's top leaves the screen, or it folds elsewhere"),
        ("leftGrown", "0", "a page over the chat leaves it moved by the grown menu"),
        ("endOverGrown", "0", "a folding menu takes the chat back off its end"),
        (
            "channel",
            " open: [react] 👍 👎 ❤️ 😂 🙁",
            "a channel takes five reactions, no others",
        ),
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
    assert_eq!(drawn, 17, "not every own menu icon was measured");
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
