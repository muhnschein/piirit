//! "+" menu: one row of icons unfolds over message row. Tap leaves it open for a tap; slide, let go
//! picks at once.
//!
//! Timers fired by test, never waited for. Finger's place comes from test: real touches, and how
//! bar looks over chat, only on a phone.

mod common;

use common::probe::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import QtQuick.Window 2.0
    import Sailfish.Silica 1.0
    Item {
        id: probe
        property string log: ''
        property QtObject pageStack: QtObject {
            property var currentPage: null
            function push(page) { probe.log += ('' + page).split('/').pop() + ' '; return null }
            function pushAttached() { return null }
            function nextPage() { return null }
            function previousPage() { return null }
            function pop() {}
        }
        Loader { id: loader; width: 540; height: 960 }

        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function find(name) { return findIn(loader.item, name) }

        // Message row 60 high, 16 above page's foot, as on a 540 px phone: icons 60 high, over it
        // at 824 and, grown, name's top at 704. '+' about x 410.
        function bar() { return loader.item }
        function load(url, offers) {
            var given = { base: 884, rowTop: 884, space: 784 }
            offers.split(' ').forEach(function(one) { if (one) { given[one + 'Available'] = true } })
            loader.setSource(url, given)
            loader.item.picked.connect(function(name) { probe.log += name + ' ' })
        }
        function press(x, y) { bar().press(Qt.point(x, y)) }
        function move(x, y) { bar().move(Qt.point(x, y)) }
        function fire(name) {
            var timer = find(name)
            if (!timer.running) { return false }
            timer.stop()
            timer.triggered()
            return true
        }
        // Open, grown; cell lit, its name; what was picked.
        function now() {
            return (bar().open ? 'open' : 'closed') + (bar().grown && bar().open ? ' grown' : '')
                   + ' [' + bar().lit + ': ' + find('attachName').text + '] ' + probe.log
        }

        function tap() {
            bar().close()
            press(410, 900)
            var down = now()
            bar().release()
            return down + '| ' + now()
        }
        function tapIcon() {
            tap()
            press(100, 824)
            var down = now()
            bar().release()
            return down + '| ' + now()
        }
        // On '+', on draft, then long on draft.
        function tapRow() {
            tap()
            press(410, 900)
            var down = now()
            bar().release()
            var plus = now()
            tap()
            press(100, 884)
            bar().release()
            var draft = now()
            tap()
            press(100, 884)
            fire('tapTimer')
            bar().release()
            return down + '| ' + plus + '| ' + draft + '| ' + now()
        }
        function holdStill() {
            press(410, 900)
            fire('tapTimer')
            var early = now()
            move(425, 885)
            bar().release()
            return early + '| ' + now()
        }
        function slide() {
            press(410, 900)
            move(390, 910)
            var still = now()
            move(390, 911)
            var near = now()
            move(200, 880)
            var far = now()
            bar().release()
            return still + '| ' + near + '| ' + far + '| ' + now()
        }
        // Thumb rolls over an edge between icons, half of '+'; on closed bar, on open one.
        function shaky() {
            press(410, 900)
            move(394, 914)
            bar().release()
            var opened = now()
            press(410, 900)
            move(394, 914)
            bar().release()
            return opened + '| ' + now()
        }
        // Quick, straight up to the icon over '+'; on closed bar, on open one.
        function flickUp() {
            press(410, 900)
            move(410, 850)
            bar().release()
            var closed = now()
            tap()
            press(410, 900)
            move(410, 850)
            bar().release()
            return closed + '| ' + now()
        }
        // As a fingertip does in any tap; then further.
        function shakyOnIcon() {
            tap()
            press(100, 850)
            move(104, 854)
            var shaky = now()
            move(104, 855)
            var slid = now()
            move(101, 851)
            return shaky + '| ' + slid + '| ' + now()
        }
        // Items under finger are not made anew by a press.
        function sameItems() {
            var before = find('attach-camera')
            before.objectName = 'mine'
            tap()
            bar().close()
            press(410, 900)
            return (find('mine') === before) + ' ' + (find('attach-camera') === null)
        }
        // Send ends with bar open: stickers are on offer again.
        function offeredLater() {
            tap()
            bar().stickersAvailable = true
            press(100, 850)
            var open = cells()
            bar().close()
            var closing = cells()
            press(410, 900)
            return open === closing && open.indexOf('sticker') < 0 ? cells() : 'moved: ' + open
        }
        // Slow, back to '+': no tap any more.
        function thereAndBack() {
            press(410, 900)
            fire('tapTimer')
            move(200, 900)
            move(410, 900)
            bar().release()
            return now()
        }
        // Off top: one row, whose top is lower, and back on it.
        function slideOff() {
            press(410, 900)
            move(200, 704)
            var top = now()
            move(200, 703)
            var above = now()
            var folds = fire('offTimer')
            var folded = now()
            move(200, 823)
            var near = now()
            move(200, 824)
            var back = now()
            move(200, 989)
            var low = now()
            move(200, 990)
            var below = now()
            bar().release()
            return [top, above, folds, folded, near, back, low, below, now()].join('| ')
        }
        // Let go off top; then keyboard goes, and bar is where finger was.
        function letGo() {
            press(410, 900)
            move(200, 600)
            bar().release()
            bar().base = 640
            return now()
        }
        // Off and back before it folds.
        function slip() {
            press(410, 900)
            move(200, 703)
            move(200, 704)
            return fire('offTimer') + ' ' + now()
        }
        // Moves on, off bar: must not put folding off.
        function slipOn() {
            press(410, 900)
            move(200, 704)
            move(200, 703)
            var changes = 0
            find('offTimer').runningChanged.connect(function() { changes++ })
            move(200, 600)
            return '' + changes
        }
        // Let go off bar, and back on an icon before it folds; picked, and open again.
        function again() {
            press(410, 900)
            move(200, 600)
            bar().release()
            press(200, 850)
            var late = fire('offTimer')
            fire('tapTimer')
            bar().release()
            press(410, 900)
            fire('tapTimer')
            return late + ' ' + now()
        }
        function slideOnOpen() {
            tap()
            press(100, 850)
            move(140, 850)
            var icons = now()
            bar().close()
            tap()
            press(100, 900)
            move(140, 900)
            var draft = now()
            move(140, 500)
            bar().release()
            return icons + '| ' + draft + '| ' + now()
        }
        function holdOnOpen() {
            tap()
            press(100, 850)
            fire('tapTimer')
            return now()
        }
        function tapBeside() {
            var area = find('attachDismiss')
            var before = area.enabled
            tap()
            var armed = area.enabled
            area.clicked(null)
            return before + ' ' + armed + ' ' + now() + area.enabled
        }
        // Chat left with finger down; then let go.
        function closedUnderFinger() {
            press(410, 900)
            bar().close()
            var timers = fire('tapTimer')
            move(200, 900)
            var moved = now()
            bar().release()
            return timers + ' ' + moved + '| ' + now()
        }

        function cells() {
            return bar().cells.map(function(cell) {
                var place = find('attach-' + cell.name)
                return cell.name + ' ' + Math.round(place.x) + '+' + Math.round(place.width)
            }).join(', ')
        }
        // Each lit from its left edge to its right.
        function edges() {
            press(410, 900)
            return bar().cells.map(function(cell, at) {
                move(at * bar().cell, 900)
                var left = bar().lit
                move((at + 1) * bar().cell - 1, 900)
                return left === cell.name && bar().lit === cell.name
            }).join(' ') + [-50, 600].map(function(x) { move(x, 900); return ' ' + bar().lit }).join('')
        }
        function icons() {
            return bar().cells.map(function(cell) {
                var icon = findIn(find('attach-' + cell.name), 'cellIcon')
                var mark = findIn(find('attach-' + cell.name), 'cellAppMark')
                return (icon.visible ? '' + icon.source : '').split('file=').pop().split(/[?&]/)[0].split('/').pop()
                       + (mark.visible ? 'grid' : '')
            }).join(', ')
        }
        function names() {
            return bar().cells.map(function(cell) { return cell.label }).join(', ')
        }
        function slideTo(x) {
            press(410, 900)
            move(x, 900)
        }
        function marked() {
            return bar().cells.map(function(cell) {
                return findIn(find('attach-' + cell.name), 'cellMark')
            }).filter(function(mark) {
                return mark.visible
            }).map(function(mark) {
                return mark.parent.objectName + ', ' + mark.parent.y + ' to '
                       + (mark.parent.y + mark.height)
            }).join(' ')
        }
        // Draft still folding: row's top is higher yet.
        function folding() { bar().rowTop = 700; return place() }
        // Ground's top and foot, icons' top, name's top and strength, ground's.
        function place() {
            var ground = find('attachGround')
            var rows = find('attachRows')
            return [ground.y, ground.y + ground.height, rows.y + find('attach-camera').y,
                    rows.y + find('attachName').y, find('attachName').opacity, ground.opacity,
                    rows.clip].join(' ')
        }
        // Rows, their height, how far chat goes up; open and grown.
        function room(space) {
            Theme.iconSizeMedium = 40
            bar().space = space
            tap()
            var open = bar().base - bar().block
            press(100, 850)
            fire('tapTimer')
            return open + ', grown ' + (bar().base - bar().block) + ', row ' + bar().line
        }
        function pushed() { return bar().size + ' ' + bar().push }
        function grounds() {
            return [Theme.DarkOnLight, Theme.LightOnDark].map(function(scheme) {
                Theme.colorScheme = scheme
                return '' + find('attachGround').color
            }).join(' ')
        }
        function still() { return '' + (bar().shown === 1 && bar().rise === (bar().grown ? 1 : 0)) }

        function page(url) {
            loader.setSource(url, { accountId: 1, chatId: 1, chatName: 'chat 1' })
            find('messageField').focus = true
            return ''
        }
        // Keyboard is up only in a window that has focus.
        Component {
            id: shownWindow
            Window { visible: true; Component.onCompleted: requestActivate() }
        }
        function pageInWindow(url) {
            loader.parent = shownWindow.createObject(probe).contentItem
            loader.focus = true
            return page(url)
        }
        function typingNow() { return '' + find('messageField').activeFocus }
        function dismissible() {
            var closed = find('keyboardDismiss').enabled
            find('attachBar').open = true
            return closed + ', under bar ' + find('keyboardDismiss').enabled
        }
        function seen() {
            return 'open ' + find('attachBar').open + ', field '
                   + (find('messageField').focus ? 'focused' : 'left')
        }
        function typing(url) {
            page(url)
            var field = find('messageField')
            var menu = find('attachBar')
            menu.open = true
            var opened = seen()
            field.text = 'a'
            var typed = seen()
            menu.open = true
            field.inputMethodComposing = true
            var composing = seen()
            menu.open = true
            loader.item.fillField('')
            return [opened, typed, composing, seen()].join('| ')
        }
        function choices(url) {
            page(url)
            ;['sticker', 'app', 'contact', 'location', 'camera', 'library'].forEach(function(name) {
                find('messageField').focus = true
                find('attachBar').picked(name)
                probe.log += find('messageField').focus ? 'keyboard ' : ''
            })
            return probe.log
        }
        function away(url) {
            page(url)
            loader.item.status = PageStatus.Active
            find('attachBar').open = true
            loader.item.status = PageStatus.Deactivating
            var left = seen()
            find('attachBar').open = true
            loader.item.editingMessageId = 5
            return left + '| ' + seen()
        }
        // Touch taken away by system; moves, release as MouseArea tells them, at its corner.
        function finger(url) {
            page(url)
            loader.item.width = 540
            loader.item.height = 960
            var menu = find('attachBar')
            var area = find('barFinger')
            var said = [area.enabled + ' ' + area.preventStealing]
            menu.open = true
            said.push(area.enabled, area.y === menu.base - menu.line, area.y + area.height)
            menu.press(Qt.point(300, menu.base))
            // Mouse is wherever Qt has it: not moved here.
            var there = area.mapToItem(menu, area.mouseX, area.mouseY)
            area.positionChanged(null)
            said.push(menu.finger.x === there.x && menu.finger.y === there.y)
            menu.move(Qt.point(0, menu.base))
            said.push(menu.lit, area.y === menu.base - 3 * menu.line)
            area.canceled()
            said.push(menu.open, probe.log)
            menu.open = true
            menu.press(Qt.point(0, menu.base - 1))
            area.released(null)
            return said.concat(menu.open, probe.log).join(' ')
        }
        function wiring(url) {
            page(url)
            loader.item.width = 540
            loader.item.height = 960
            var menu = find('attachBar')
            var area = find('attachFinger')
            menu.press(Qt.point(0, menu.base))
            menu.move(Qt.point(300, menu.base))
            area.positionChanged(null)
            return [area.parent.objectName, area.preventStealing,
                    menu.finger.x === area.mapToItem(menu, 0, 0).x].join(' ')
        }

        function lines(count) {
            var all = []
            for (var i = 0; i < count; i++) { all.push('line') }
            return all.join('\n')
        }
        function write(url, count) {
            page(url)
            loader.item.width = 540
            loader.item.height = 960
            loader.item.fillField(lines(count))
            return ''
        }
        function openMenu() { find('attachBar').open = true }
        function closeMenu() { find('attachBar').close() }
        function rest() {
            var menu = find('attachBar')
            return '' + (menu.shown === (menu.open ? 1 : 0) && menu.rise === (menu.grown ? 1 : 0))
        }
        function footOf(item) { return item.y + item.height }
        // What is where, from chat down; heights that depend on font only compared.
        function layout() {
            var menu = find('attachBar')
            var row = find('inputRow')
            var part = find('fieldWindow')
            var field = find('messageField')
            return ['chat to ' + footOf(find('messageList')) + (menu.rowTop === row.y ? '' : ' off'),
                    'row ' + row.y + ' to ' + footOf(row),
                    'field ' + field.height + (footOf(field) === part.height ? '' : ' moved'),
                    part.height === field.height ? 'whole' : part.height === part.lastLine
                        ? 'last line' : 'part',
                    part.clip ? 'cut' : 'uncut',
                    'ink ' + field.opacity, 'send ' + find('sendButton').opacity,
                    'plus ' + find('attachButton').icon.rotation,
                    'base ' + menu.base, 'space ' + (menu.space + find('conversationHeader').height)
                   ].join(', ')
        }
        // Line, and room Silica keeps under it: 4 and 8, or 4 and 4 where field scrolls.
        function lastLine() {
            var part = find('fieldWindow')
            var end = find('draftEnd')
            var line = part.lastLine - part.underText
            return [line > 5 && line < 48, part.underText, find('messageField').color.a,
                    end.visible, end.opacity, footOf(end) === part.height - part.underText,
                    end.text === find('messageField').text].join(' ')
        }
        // Field scrolled, seen on each frame while it folds: one text, as strong as field; no cursor.
        property var halfway: []
        function openWatched() {
            var menu = find('attachBar')
            var field = find('messageField')
            var end = find('draftEnd')
            halfway = ['before ' + field.cursorColor.a]
            menu.shownChanged.connect(function() {
                if (menu.shown === 0 || menu.shown === 1) { return }
                var seen = [field.color.a, end.visible, field.opacity < 1 && field.opacity > 0.6,
                            end.opacity === field.opacity, field.cursorColor.a].join(' ')
                if (halfway.indexOf(seen) < 0) { halfway.push(seen) }
            })
            menu.open = true
        }
        function watched() { return halfway.join(', ') }
        // Ground under message row, finger over it.
        function order() {
            var names = []
            var kids = find('inputRow').parent.children
            for (var i = 0; i < kids.length; i++) { names.push(kids[i].objectName) }
            return ['messageList', 'attachmentBar', 'attachBar', 'inputRow', 'barFinger']
                .map(function(name) { return names.indexOf(name) })
                .every(function(at, n, all) { return at >= 0 && (n === 0 || at > all[n - 1]) })
                + ''
        }
        // Empty draft: Send is off already.
        function sendOff() { return find('sendButton').enabled + ' ' + find('sendButton').opacity }
        // Bars between chat and field.
        function bars() {
            var menu = find('attachBar')
            var before = menu.space
            loader.item.replyAuthor = 'Ada'
            loader.item.replyBody = 'hi'
            loader.item.errorMessage = 'No'
            return [before - menu.space === find('replyBar').height + find('errorBanner').height,
                    footOf(find('attachmentBar'))].join(' ')
        }
        // Folded draft is not in sight.
        function lateDraft(url) {
            write(url, 2)
            loader.item.inFront = true
            loader.item.lateDraft = 'line'
            var timer = find('lateDraftSeen')
            var closed = timer.running
            find('attachBar').open = true
            return closed + ', open ' + timer.running
        }
    }
";

fn probe(name: &str, offers: &str) -> Probe {
    let mut probe = Probe::new(name).stubs().load(PROBE_QML);
    let url = common::component_url("AttachBar.qml");
    call!(probe.qml(), "load", url, offers);
    probe
}

/// What `script` says of a bar with `offers` ("voice apps").
fn said(script: &str, offers: &str) -> String {
    call!(probe(&format!("attach-bar-{script}"), offers).qml(), script)
}

#[test]
fn a_tap_opens_the_bar_and_a_second_tap_picks() {
    assert_eq!(said("tap", "voice"), "closed [: ] | open [: ] ");
    assert_eq!(
        said("tapIcon", "voice"),
        "open [contact: Contact] | closed [: ] contact "
    );
}

#[test]
fn a_tap_on_the_message_row_closes_the_open_bar() {
    assert_eq!(
        said("tapRow", "voice"),
        "open [: ] | closed [: ] | closed [: ] | closed [: ] ",
        "on plus, on draft, long on draft"
    );
}

#[test]
fn holding_plus_without_sliding_only_opens() {
    assert_eq!(said("holdStill", "voice"), "open [: ] | open [: ] ");
}

#[test]
fn sliding_lights_what_is_over_the_finger_and_letting_go_picks_it() {
    assert_eq!(
        said("slide", "voice"),
        "closed [: ] | open grown [library: Photo or file] | open grown [camera: Camera] \
         | closed [: ] camera "
    );
    assert_eq!(said("thereAndBack", "voice"), "closed [: ] voice ");
}

#[test]
fn a_shaky_tap_is_a_tap_and_a_quick_slide_is_a_slide() {
    assert_eq!(said("shaky", "voice"), "open [: ] | closed [: ] ");
    assert_eq!(
        said("flickUp", "voice"),
        "closed [: ] voice | closed [: ] voice voice ",
        "quick slide straight up taken for a tap"
    );
    assert_eq!(
        said("shakyOnIcon", "voice"),
        "open [contact: Contact] | open grown [contact: Contact] | open grown [contact: Contact] ",
        "icons jump under a tap"
    );
}

#[test]
fn a_press_does_not_make_the_icons_anew() {
    assert_eq!(said("sameItems", "stickers voice"), "true true");
}

#[test]
fn off_the_bar_it_folds_to_one_row_and_letting_go_picks_nothing() {
    assert_eq!(
        said("slideOff", "voice"),
        "open grown [camera: Camera] | open grown [: ] | true| open [: ] | open [: ] \
         | open grown [camera: Camera] | open grown [camera: Camera] | open grown [: ] \
         | open [: ] "
    );
    assert_eq!(said("letGo", "voice"), "open [: ] ");
    assert_eq!(said("slip", "voice"), "false open grown [camera: Camera] ");
    assert_eq!(
        said("slipOn", "voice"),
        "0",
        "a moving finger keeps bar grown"
    );
}

#[test]
fn a_press_finds_the_bar_as_if_new() {
    assert_eq!(
        said("again", "voice"),
        "false open [: ] camera ",
        "folds under the next finger, or opens grown after a pick"
    );
}

#[test]
fn an_open_bar_grows_under_a_finger_that_slides_or_stays() {
    assert_eq!(
        said("slideOnOpen", "voice"),
        "open grown [camera: Camera] | open grown [camera: Camera] | open [: ] ",
        "from an icon; from draft; let go over chat"
    );
    assert_eq!(
        said("holdOnOpen", "voice"),
        "open grown [contact: Contact] "
    );
}

#[test]
fn a_tap_beside_the_open_bar_closes_it() {
    assert_eq!(
        said("tapBeside", "voice"),
        "false true closed [: ] false",
        "closed bar eats taps on the chat, or open one ignores them"
    );
}

#[test]
fn a_bar_closed_under_the_finger_stays_closed() {
    assert_eq!(
        said("closedUnderFinger", "voice"),
        "false closed [: ] | closed [: ] "
    );
}

#[test]
fn icons_are_what_the_chat_can_send_each_as_wide() {
    assert_eq!(
        said("cells", "voice"),
        "contact 0+135, camera 135+135, library 270+135, voice 405+135"
    );
    assert_eq!(
        said("cells", "stickers apps location voice"),
        "sticker 0+77, app 77+77, contact 154+77, location 231+77, camera 309+77, library 386+77, \
         voice 463+77"
    );
    assert_eq!(
        said("cells", ""),
        "contact 0+180, camera 180+180, library 360+180"
    );
    assert_eq!(
        said("names", "stickers apps location voice"),
        "Sticker, App, Contact, Location, Camera, Photo or file, Voice message"
    );
    assert_eq!(
        said("edges", "voice"),
        "true true true true contact voice",
        "icon lit is not the one over the finger; beyond page's edge it is the last one"
    );
}

/// What bar says of its size with `space` free over message row.
fn room(space: i32) -> String {
    let mut probe = probe(&format!("attach-bar-room-{space}"), "voice");
    let said = call!(probe.qml(), "room", space);
    probe.until(1, 20, |qml, last| {
        let still = call!(qml, "still") == "true";
        if still || last {
            qml.record("pushed", call!(qml, "pushed"));
        }
        still
    });
    probe.run();
    format!("{said}, size and push {}", probe.value("pushed"))
}

#[test]
fn a_short_page_gets_two_rows_and_lower_ones_only_when_it_must() {
    // Three rows of 60 and a message of 40.
    assert_eq!(
        room(220),
        "60, grown 180, row 60, size and push 180 180",
        "no room for finger although there is space"
    );
    assert_eq!(room(219), "60, grown 120, row 60, size and push 120 120");
    assert_eq!(room(100), "50, grown 100, row 50, size and push 100 100");
    assert_eq!(
        room(30),
        "40, grown 80, row 40, size and push 80 30",
        "icons cut, or chat pushed out of page"
    );
    assert_eq!(room(-10), "40, grown 80, row 40, size and push 80 0");
}

/// What `script` says once bar has faded in and grown, finger slid to Camera: none of it counts as
/// visible before.
fn said_when_grown(script: &'static str, offers: &str) -> String {
    let mut probe = probe(&format!("attach-bar-{script}"), offers);
    probe.after(0, |qml| {
        call!(qml, "slideTo", 200);
    });
    probe.until(1, 20, move |qml, last| {
        let still = call!(qml, "still") == "true";
        if still || last {
            qml.record("said", call!(qml, script));
        }
        still
    });
    probe.run();
    probe.value("said")
}

#[test]
fn one_icon_is_lit_down_to_the_finger() {
    assert_eq!(
        said_when_grown("marked", "voice"),
        "attach-camera, 60 to 180",
        "down to message row"
    );
}

#[test]
fn every_choice_has_its_icon() {
    assert_eq!(
        said_when_grown("icons", "stickers apps location voice"),
        "sticker.svg, grid, icon-m-contact, icon-m-location, icon-m-camera, icon-m-attach, \
         icon-m-mic"
    );
}

#[test]
fn light_ambience_gets_a_light_ground_to_read_the_name_on() {
    assert_eq!(said("grounds", ""), "#000000 #404040");
}

#[test]
fn icons_stand_still_while_the_bar_is_open() {
    assert_eq!(
        said("offeredLater", "voice"),
        "sticker 0+108, contact 108+108, camera 216+108, library 324+108, voice 432+108"
    );
}

/// Ground, icons, name at rest: open, grown.
#[test]
fn icons_lie_over_the_message_row_and_grown_leave_a_row_for_the_finger() {
    let mut probe = probe("attach-bar-place", "voice");
    for (label, script) in [("open", "tap"), ("grown", "holdOnOpen")] {
        probe.after(0, move |qml| {
            call!(qml, script);
        });
        probe.until(1, 20, move |qml, last| {
            let still = call!(qml, "still") == "true";
            if still || last {
                qml.record(label, call!(qml, "place"));
            }
            still
        });
    }
    probe.run();
    // Ground's top and foot, icons' top, name's top, name's and ground's strength, clipped.
    assert_eq!(probe.value("open"), "824 960 824 764 0 1 true");
    assert_eq!(probe.value("grown"), "704 960 764 704 1 1 true");
    assert_eq!(
        call!(probe.qml(), "folding"),
        "520 960 580 520 1 1 true",
        "icons drawn over a draft that still folds"
    );
}

/// What `script` says of chat page.
fn on_page(script: &str) -> String {
    let tree = common::qml_tree_without_enter_key();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
    let mut probe = Probe::new(&format!("attach-page-{script}"))
        .core()
        .stubs()
        .load(PROBE_QML);
    call!(probe.qml(), script, url)
}

#[test]
fn the_keyboard_stays_up_under_the_bar_and_typing_closes_it() {
    assert_eq!(
        on_page("typing"),
        "open true, field focused\
         | open false, field focused| open false, field focused| open true, field focused",
        "opened; letter; word begun; field emptied as its text went out"
    );
}

#[test]
fn a_tap_beside_the_open_bar_leaves_the_keyboard_up() {
    let tree = common::qml_tree_without_enter_key();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
    // Window needs a renderer; no OpenGL here.
    let mut probe = Probe::new("attach-page-dismiss")
        .env("QT_QUICK_BACKEND", "software")
        .core()
        .stubs()
        .load(PROBE_QML);
    probe.after(0, move |qml| {
        call!(qml, "pageInWindow", url);
    });
    probe.until(1, 20, |qml, last| {
        let typing = call!(qml, "typingNow") == "true";
        if typing || last {
            qml.record("dismissible", call!(qml, "dismissible"));
        }
        typing
    });
    probe.run();
    assert_eq!(probe.value("dismissible"), "true, under bar false");
}

#[test]
fn every_icon_opens_its_page_and_takes_the_keyboard_down() {
    assert_eq!(
        on_page("choices"),
        "StickersPage.qml WebxdcStorePage.qml AttachContactPage.qml LocationShareDialog.qml \
         CapturePage.qml AttachLibraryPage.qml "
    );
}

#[test]
fn the_bar_closes_with_the_chat_or_the_plus() {
    assert_eq!(
        on_page("away"),
        "open false, field focused| open false, field focused",
        "left chat; edit begun"
    );
}

#[test]
fn fingers_on_plus_and_bar_are_followed_and_a_touch_taken_away_picks_nothing() {
    assert_eq!(on_page("wiring"), "attachButton true true");
    assert_eq!(
        on_page("finger"),
        "false true true true 960 true contact true false  false AttachContactPage.qml "
    );
}

/// Chat page with a draft of `lines`, bar opened and closed: what `scripts` say, each at rest.
fn page_says(lines: i32, scripts: &[&'static str]) -> Vec<String> {
    let tree = common::qml_tree_without_enter_key();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
    let mut probe = Probe::new(&format!("attach-page-{lines}-{}", scripts.join("-")))
        .core()
        .stubs()
        .load(PROBE_QML);
    call!(probe.qml(), "write", url, lines);
    for &script in scripts {
        probe.until(1, 20, move |qml, last| {
            let still = call!(qml, "rest") == "true";
            if still || last {
                qml.record(script, call!(qml, script));
            }
            still
        });
    }
    probe.run();
    probe
        .steps()
        .into_iter()
        .map(|(_, value)| value)
        .filter(|value| !value.is_empty())
        .collect()
}

#[test]
fn a_long_draft_folds_to_its_last_line_while_the_bar_is_open() {
    // Ten lines: 60 and 9 times 40, past a third of page.
    let said = page_says(
        10,
        &[
            "layout",
            "openMenu",
            "layout",
            "lastLine",
            "closeMenu",
            "layout",
        ],
    );
    let shut = "chat to 624, row 624 to 944, field 320, whole, uncut, ink 1, send 1, plus 0, \
                base 884, space 884";
    assert_eq!(
        said,
        [
            shut,
            "chat to 824, row 884 to 944, field 320, last line, cut, ink 0.6, send 0.4, plus 45, \
             base 884, space 884",
            "true 8 0 true 0.6 true true",
            shut
        ]
    );
}

#[test]
fn a_folding_draft_is_drawn_once_without_its_cursor() {
    assert_eq!(
        page_says(10, &["openWatched", "watched"]),
        ["before 1, 0 true true true 0"]
    );
}

#[test]
fn a_short_draft_stays_where_it_is_and_the_chat_moves_up() {
    let said = page_says(1, &["layout", "openMenu", "layout", "lastLine"]);
    assert_eq!(
        said,
        [
            "chat to 884, row 884 to 944, field 60, whole, uncut, ink 1, send 1, plus 0, \
             base 884, space 884",
            "chat to 824, row 884 to 944, field 60, last line, cut, ink 0.6, send 0.4, plus 45, \
             base 884, space 884",
            "true 12 1 false 0.6 true false",
        ]
    );
}

#[test]
fn bar_lies_between_chat_and_message_row_with_its_colour_under_both() {
    assert_eq!(
        page_says(1, &["order", "openMenu", "bars"]),
        ["true", "true 824"],
        "drawn over or under the wrong thing; reply or error bar not counted or covered"
    );
    assert_eq!(
        page_says(0, &["openMenu", "sendOff"]),
        ["false 1"],
        "greyed twice"
    );
}

#[test]
fn an_old_draft_folded_out_of_sight_does_not_count_as_seen() {
    assert_eq!(on_page("lateDraft"), "true, open false");
}
