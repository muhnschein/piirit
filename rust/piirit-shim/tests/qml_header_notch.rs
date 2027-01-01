//! Conversation header and the notch: below it once a line is long enough to reach it (#168),
//! else as on a phone without one.

mod common;
use common::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        width: 1080
        // Call's line over the pages, notch's strip under it.
        property QtObject appWindow: QtObject { property real callLineCovers: 0 }
        function covered(height) { appWindow.callLineCovers = height; return place() }
        Loader { id: loader; width: 1080 }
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
        // Header made upright, notch at x, this wide and high.
        function load(url, title, x, width, height) {
            Theme.itemSizeLarge = 120
            Screen.width = loader.width
            Screen.topCutout = Qt.rect(x, 0, width, height)
            loader.setSource('', {})
            loader.setSource(url, { title: title, portrait: true })
            return place()
        }
        function setText(title, subtitle) {
            loader.item.title = title
            loader.item.subtitle = subtitle
            return place()
        }
        function turn(portrait) {
            loader.item.portrait = portrait
            return place()
        }
        // Room for the title alone, whatever the font.
        function setRoomForTitle() {
            Theme.itemSizeLarge = findIn(loader.item, 'headerTitle').height
            return place()
        }
        // Centred notch ending `gap` left of a line's first letter, its lower
        // edge `below` under that line's top. `width` 0: as wide as that makes
        // it; else its right part is missing, as some ports report it.
        function notchNear(name, gap, below, width) {
            var line = findIn(loader.item, name)
            var end = line.x - gap
            var start = loader.item.width - end
            Screen.topCutout = Qt.rect(start, 0, width || end - start, line.y + below)
            return place()
        }
        // 'up': lines centred in a header of usual height. 'down': first line
        // at notch's lower edge, header taller by as much. Else the numbers.
        function place() {
            var title = findIn(loader.item, 'headerTitle')
            var line = findIn(loader.item, 'headerSubtitle')
            var lines = title.height + (line.visible ? line.height : 0)
            var centred = Math.floor((Theme.itemSizeLarge - lines) / 2)
            var top = Screen.topCutout.height
            if (title.y === centred && loader.item.height === Theme.itemSizeLarge) {
                return 'up'
            }
            if (title.y === top && top > centred
                    && Math.abs(loader.item.height - Theme.itemSizeLarge - top + centred) < 0.01) {
                return 'down'
            }
            return title.y + ',' + loader.item.height + ' centred ' + centred + ' notch ' + top
        }
    }
";

const LONG: &str = "a very long name that would run the whole way across the header and further";

/// Notch of a phone 1080 wide: x, width, height.
type Notch = (i32, i32, i32);
const NONE: Notch = (0, 0, 0);
const MIDDLE: Notch = (440, 200, 80);

fn load(qml: &Qml, title: &str, (x, width, height): Notch) -> String {
    let header = common::component_url("ConversationHeader.qml");
    call!(qml, "load", header, title, x, width, height)
}

fn text(qml: &Qml, title: &str, subtitle: &str) -> String {
    call!(qml, "setText", title, subtitle)
}

#[test]
fn only_a_line_long_enough_to_reach_the_notch_goes_below_it() {
    let mut probe = Probe::new("header-notch").stubs().load(PROBE_QML);
    probe.after(1, |qml| {
        qml.record("no notch: up", load(qml, LONG, NONE));
        qml.record("short title: up", load(qml, "Ada", MIDDLE));
        qml.record(
            "notch in title's corner: down",
            load(qml, "Ada", (980, 100, 80)),
        );
        load(qml, "Ada", MIDDLE);
        qml.record("under call's line: down", call!(qml, "covered", 80));
        call!(qml, "turn", false);
        qml.record("under call's line, turned: up", call!(qml, "covered", 80));
        call!(qml, "turn", true);
        qml.record("line gone: up", call!(qml, "covered", 0));
        qml.record("notch above lines: up", load(qml, LONG, (440, 200, 5)));
        qml.record("long title: down", load(qml, LONG, MIDDLE));
        qml.record("turned: up", call!(qml, "turn", false));
        qml.record("turned back: down", call!(qml, "turn", true));

        // 8 px = stub's paddingMedium.
        load(qml, "Ada", NONE);
        let near = |gap, width| call!(qml, "notchNear", "headerTitle", gap, 20, width);
        qml.record("clear by more than padding: up", near(9, 0));
        qml.record("within padding: down", near(7, 0));
        load(qml, "Ada", NONE);
        qml.record("notch reported without its right part: down", near(7, 40));
    });
    probe.after(1, |qml| {
        // Second line longer than title.
        let wide = "Contact request, 12 members, and more words to be far wider";
        let near = |below| call!(qml, "notchNear", "headerSubtitle", 0, below, 0);
        load(qml, "Ada", NONE);
        qml.record("pair, no notch: up", text(qml, "Ada", wide));
        qml.record("notch above second line: up", near(0));
        qml.record("notch beside second line: down", near(1));
        // Not drawn for want of room: its length says nothing.
        load(qml, "Ada", (200, 680, 80));
        call!(qml, "setRoomForTitle");
        qml.record("second line not drawn: up", text(qml, "Ada", wide));
    });
    // Text changes on open page, events run between: once down, stays.
    probe.after(1, |qml| {
        load(qml, "Ada", MIDDLE);
        // Emoji's markup, longer than the page, is not the name's length.
        qml.record("gains emoji: up", text(qml, "Ada \u{1f389}", ""));
    });
    probe.after(1, |qml| {
        qml.record("loses emoji: up", text(qml, "Ada", ""));
        qml.record("grows: down", text(qml, LONG, ""));
    });
    probe.after(1, |qml| {
        qml.record("shrinks: down", text(qml, "Ada", ""));
        qml.record("shrunk, turned: up", call!(qml, "turn", false));
        // Notch 1 px into title of a pair: above title alone.
        load(qml, "Ada", NONE);
        text(qml, "Ada", "7 members");
        let place = call!(qml, "notchNear", "headerTitle", 0, 1, 0);
        qml.record("notch beside title of a pair: down", place);
    });
    probe.after(1, |qml| {
        qml.record("second line leaves: up", text(qml, "Ada", ""));
    });
    probe.run();
    // Label ends with place wanted.
    for (label, place) in probe.steps() {
        assert!(
            label.ends_with(&format!(": {place}")),
            "{label}, but it is {place}. steps: {:?}",
            probe.steps()
        );
    }
}
