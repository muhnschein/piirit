//! "+" menu: one row of icons in field's place. Tap leaves it open for a tap; hold, slide, let go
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

        // Field's row 60 high, 16 above page's foot, '+' at 380 to 440: as on a 540 px phone.
        Item { id: row; y: 960 - 16 - height; width: 540; height: 60
            Item { id: plus; x: 380; y: row.height - 60; width: 60; height: 60 }
        }
        function bar() { return loader.item }
        function load(url, offers) {
            var given = { row: row, plus: plus }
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
        function tapTwice() {
            tap()
            press(100, 900)
            var down = now()
            bar().release()
            return down + '| ' + now()
        }
        function holdStill() {
            press(410, 900)
            fire('tapTimer')
            var early = now()
            fire('holdTimer')
            var held = now()
            bar().release()
            return early + '| ' + held + '| ' + now()
        }
        // Between the two timers: seen grown, not lit yet.
        function slowTap() {
            press(410, 900)
            fire('tapTimer')
            bar().release()
            return now()
        }
        function slide() {
            press(410, 900)
            move(405, 903)
            var still = now()
            move(390, 900)
            var near = now()
            move(200, 880)
            var far = now()
            bar().release()
            return still + '| ' + near + '| ' + far + '| ' + now()
        }
        // Under both timers, on '+' all the way; then as quick, to another icon.
        function shaky() {
            press(410, 900)
            move(430, 900)
            bar().release()
            var shaky = now()
            bar().close()
            press(410, 900)
            move(200, 900)
            bar().release()
            return shaky + '| ' + now()
        }
        // Hardly moved, yet over the next icon.
        function drift() {
            press(438, 900)
            move(442, 900)
            bar().release()
            return now()
        }
        // Row 300 high, icons in its last line: their name's top is at 764, grown or not.
        function onLongDraft() {
            row.height = 300
            tap()
            press(100, 883)
            fire('tapTimer')
            bar().release()
            var blank = now()
            tap()
            press(100, 884)
            var icon = now()
            move(100, 763)
            return blank + '| ' + icon + '| ' + now()
        }
        // Send ends with bar open: stickers are on offer again.
        function offeredLater() {
            tap()
            bar().stickersAvailable = true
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
            fire('holdTimer')
            move(200, 900)
            move(410, 900)
            bar().release()
            return now()
        }
        // Three lines of 60 over '+', which is at 884: top is 764.
        function slideOff() {
            press(410, 900)
            move(200, 764)
            var top = now()
            move(200, 763)
            var above = now()
            move(200, 764)
            var back = now()
            move(200, 990)
            var below = now()
            bar().release()
            return top + '| ' + above + '| ' + back + '| ' + below + '| ' + now()
        }
        function slideOnOpen() {
            tap()
            press(100, 900)
            move(140, 900)
            var on = now()
            move(140, 500)
            bar().release()
            return on + '| ' + now()
        }
        function holdOnOpen() {
            tap()
            press(100, 900)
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
            var timers = fire('tapTimer') || fire('holdTimer')
            move(200, 900)
            var moved = now()
            bar().release()
            return timers + ' ' + moved + '| ' + now()
        }
        // Touch taken away by system; moves, release as MouseArea tells them, at its corner.
        function finger() {
            var area = find('barFinger')
            var taken = area.enabled + ' ' + area.preventStealing
            tap()
            var given = area.enabled + ' ' + area.y + ' ' + area.height
            press(200, 900)
            area.positionChanged(null)
            var moved = now()
            area.canceled()
            var stolen = now()
            tap()
            press(200, 900)
            area.released(null)
            return [taken, given, moved, stolen, now()].join('| ')
        }

        function cells() {
            return bar().cells.map(function(cell) {
                return cell.name + ' ' + Math.round(cell.x) + '+' + Math.round(cell.width)
            }).join(', ')
        }
        // '+' further left: a sixth of what is left of its edge is narrower than it.
        function cellsOnNarrowPhone() { plus.x = 280; return cells() }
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
        // Ground's top, icons' top, name's top and strength; `tall`: draft of many lines.
        function place(tall) {
            row.height = tall
            var ground = find('attachGround')
            var name = find('attachName')
            return [ground.y, ground.y + ground.height, find('attach-camera').y, name.y,
                    name.opacity, ground.opacity].join(' ')
        }
        function grounds() {
            return [Theme.DarkOnLight, Theme.LightOnDark].map(function(scheme) {
                Theme.colorScheme = scheme
                return '' + find('attachGround').color
            }).join(' ')
        }
        // Grown, let go, and pressed again as it fades.
        function pressAgain() {
            bar().release()
            press(410, 900)
            return bar().rise + ', still seen ' + (bar().shown > 0)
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
        function wiring(url) {
            page(url)
            var menu = find('attachBar')
            var area = find('attachFinger')
            var before = find('inputRow').opacity
            menu.press(Qt.point(0, menu.row.y))
            menu.move(Qt.point(300, menu.row.y))
            area.positionChanged(null)
            return [before, menu.row.objectName, area.parent.objectName, area.preventStealing,
                    menu.finger.x === area.mapToItem(menu, 0, 0).x].join(' ')
        }
        function faded() { return '' + (find('inputRow').opacity === 0) }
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
        said("tapTwice", "voice"),
        "open [contact: Contact] | closed [: ] contact "
    );
}

#[test]
fn holding_plus_without_sliding_picks_photo_or_file() {
    assert_eq!(
        said("holdStill", "voice"),
        "open grown [: ] | open grown [library: Photo or file] | closed [: ] library "
    );
    assert_eq!(
        said("slowTap", "voice"),
        "open [: ] ",
        "let go before an icon is lit, yet something was picked, or bar stayed grown"
    );
}

#[test]
fn sliding_lights_what_is_over_the_finger_and_letting_go_picks_it() {
    assert_eq!(
        said("slide", "voice"),
        "closed [: ] | open grown [library: Photo or file] | open grown [camera: Camera] \
         | closed [: ] camera "
    );
    assert_eq!(said("thereAndBack", "voice"), "closed [: ] library ");
}

#[test]
fn a_shaky_tap_is_a_tap_and_a_quick_slide_is_a_slide() {
    assert_eq!(said("shaky", "voice"), "open [: ] | closed [: ] camera ");
    assert_eq!(said("drift", "voice"), "open [: ] ");
}

#[test]
fn letting_go_off_the_bar_picks_nothing() {
    assert_eq!(
        said("slideOff", "voice"),
        "open grown [camera: Camera] | open grown [: ] | open grown [camera: Camera] \
         | open grown [: ] | closed [: ] "
    );
}

#[test]
fn an_open_bar_grows_under_a_finger_that_slides_or_stays() {
    assert_eq!(
        said("slideOnOpen", "voice"),
        "open grown [contact: Contact] | closed [: ] "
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
fn finger_on_the_bar_is_followed_and_a_touch_taken_away_picks_nothing() {
    assert_eq!(
        said("finger", "voice"),
        "false true| true 884 76| open grown [contact: Contact] | closed [: ] | closed [: ] camera "
    );
}

#[test]
fn icons_are_what_the_chat_can_send_with_photo_or_file_over_plus() {
    // "+" is 380 to 440.
    assert_eq!(
        said("cells", "voice"),
        "contact 0+147, camera 147+147, library 293+147, voice 440+100"
    );
    assert_eq!(
        said("cells", "stickers apps location voice"),
        "sticker 0+73, app 73+73, contact 147+73, location 220+73, camera 293+73, library 367+73, \
         voice 440+100"
    );
    assert_eq!(
        said("cells", ""),
        "contact 0+180, camera 180+180, library 360+180",
        "without a microphone icons leave a gap at the right"
    );
    assert_eq!(
        said("cells", "stickers apps location"),
        "sticker 0+76, app 76+76, contact 152+76, location 228+76, camera 304+76, library 380+160",
        "without a microphone, holding \"+\" lights the camera"
    );
    assert_eq!(
        said("cellsOnNarrowPhone", "stickers apps location voice"),
        "sticker 0+56, app 56+56, contact 112+56, location 168+56, camera 224+56, library 280+60, \
         voice 340+200",
        "holding \"+\" at its left edge lights the camera"
    );
    assert_eq!(
        said("names", "stickers apps location voice"),
        "Sticker, App, Contact, Location, Camera, Photo or file, Voice message"
    );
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
        "attach-camera, 824 to 960"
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
fn a_tap_right_after_a_hold_finds_the_icons_in_their_place() {
    assert_eq!(
        said_when_grown("pressAgain", "voice"),
        "0, still seen true",
        "icons come down from above"
    );
}

#[test]
fn light_ambience_gets_a_light_ground_to_read_the_name_on() {
    assert_eq!(said("grounds", ""), "#ffffff #404040");
}

#[test]
fn a_long_draft_s_blank_row_is_no_icon() {
    assert_eq!(
        said("onLongDraft", "voice"),
        "closed [: ] | open [contact: Contact] | open grown [: ] "
    );
}

#[test]
fn icons_stand_still_while_the_bar_is_open() {
    assert_eq!(
        said("offeredLater", "voice"),
        "sticker 0+110, contact 110+110, camera 220+110, library 330+110, voice 440+100"
    );
}

/// Ground, icons, name at rest: open, grown, with a field of one line or many.
#[test]
fn grown_bar_keeps_the_field_s_row_free_for_the_finger() {
    let mut probe = probe("attach-bar-place", "voice");
    for (label, script, tall) in [
        ("open", "tap", 60),
        ("open, long draft", "tap", 300),
        ("grown", "holdOnOpen", 60),
        ("grown, long draft", "holdOnOpen", 300),
    ] {
        probe.after(0, move |qml| {
            call!(qml, script);
        });
        probe.until(1, 20, move |qml, last| {
            let still = call!(qml, "still") == "true";
            if still || last {
                qml.record(label, call!(qml, "place", tall));
            }
            still
        });
    }
    probe.run();
    for (label, expected) in [
        // Ground top and foot, icons' top, name's top, name's and ground's strength.
        ("open", "884 960 884 884 0 1"),
        ("open, long draft", "644 960 884 884 0 1"),
        ("grown", "764 960 824 764 1 1"),
        ("grown, long draft", "644 960 824 764 1 1"),
    ] {
        assert_eq!(probe.value(label), expected, "{label}");
    }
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
fn plus_hands_its_finger_to_the_bar_that_takes_the_field_s_place() {
    let tree = common::qml_tree_without_enter_key();
    let url = common::page_url_in(&tree, "ConversationPage.qml");
    let mut probe = Probe::new("attach-page-wiring")
        .core()
        .stubs()
        .load(PROBE_QML);
    probe.after(0, move |qml| {
        qml.record("wiring", call!(qml, "wiring", url));
    });
    probe.until(1, 20, |qml, last| {
        let faded = call!(qml, "faded");
        let done = faded == "true";
        if done || last {
            qml.record("faded", faded);
        }
        done
    });
    probe.run();
    assert_eq!(probe.value("wiring"), "1 inputRow attachButton true true");
    assert_eq!(
        probe.value("faded"),
        "true",
        "field's row shows through the bar"
    );
}
