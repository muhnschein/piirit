//! Conversation header laid out as Silica `PageHeader` lays out its own. Title on page indicator's
//! line, right-aligned, text width, at most page less margins; page's own colour once header leads
//! somewhere.
//!
//! Second line under it (where `PageHeader` puts description): what a group's header says about
//! itself. Header keeps its height, so line drawn only while both fit -- else it would reach over
//! first message.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        width: 1080
        Loader { id: loader; width: 1080 }
        function load(url, title) {
            loader.setSource('', {})
            loader.setSource(url, { title: title })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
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
        // Header height, the title's width, its left edge, and whether it
        // is drawn in the page's colour.
        function layout() {
            var label = findIn(loader.item, 'headerTitle')
            if (!label) { return 'missing:headerTitle' }
            return loader.item.height + ',' + label.width + ',' + label.x + ','
                + (label.color == Theme.primaryColor ? 'primary' : 'highlight')
        }
        function setInteractive(on) {
            loader.item.interactive = on
            return 'ok'
        }
        function setSubtitle(text) {
            loader.item.subtitle = text
            return 'ok'
        }
        // Header too short for two lines: reader whose fonts fill it with
        // the name alone.
        function setRoom(height) {
            Theme.itemSizeLarge = height
            return 'ok'
        }
        // Header made upright on a phone with this notch.
        function loadUnderNotch(url, title, x, width, height) {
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
        // Title's top, room under the last line, header's height, notch's.
        function place() {
            var title = findIn(loader.item, 'headerTitle')
            var line = findIn(loader.item, 'headerSubtitle')
            var end = line.visible ? line.y + line.height : title.y + title.height
            return title.y + ',' + (loader.item.height - end) + ','
                + loader.item.height + ',' + Screen.topCutout.height
        }
        // Whether the second line is drawn, its width and left edge, the
        // gap between it and the title, and the room left above the
        // title and below the line -- which are equal when the pair is
        // centred where the title alone would be.
        function secondLine() {
            var title = findIn(loader.item, 'headerTitle')
            var line = findIn(loader.item, 'headerSubtitle')
            if (!title || !line) { return 'missing:headerSubtitle' }
            return (line.visible ? 'shown' : 'hidden') + ',' + line.width + ','
                + line.x + ',' + (line.y - (title.y + title.height)) + ','
                + title.y + ','
                + (loader.item.height - (line.y + line.height)) + ','
                + (line.color == Theme.secondaryColor ? 'secondary' : 'other')
        }
    }
";

#[test]
fn the_header_is_laid_out_as_a_page_header() {
    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }

    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    let long = "a very long name that would run the whole way across the header and further";
    macro_rules! under_notch {
        ($title:expr, $x:expr, $width:expr, $height:expr) => {
            call!(
                "loadUnderNotch",
                QString::from(common::component_url("ConversationHeader.qml")),
                QString::from($title),
                $x,
                $width,
                $height
            )
        };
    }
    macro_rules! text {
        ($title:expr, $subtitle:expr) => {
            call!("setText", QString::from($title), QString::from($subtitle))
        };
    }

    plan.after(1, move || unsafe {
        record!(
            "load",
            call!(
                "load",
                QString::from(common::component_url("ConversationHeader.qml")),
                QString::from(long)
            )
        );
        record!("long", call!("layout"));
        // Short title not widened.
        record!(
            "load-short",
            call!(
                "load",
                QString::from(common::component_url("ConversationHeader.qml")),
                QString::from("Ada")
            )
        );
        record!("short", call!("layout"));
        call!("setInteractive", true);
        record!("leads", call!("layout"));
        // Group second line.
        record!("subtitle", call!("setSubtitle", QString::from("7 members")));
        record!("second-line", call!("secondLine"));
        // No room.
        record!("shrink", call!("setRoom", 20));
        record!("no-room", call!("secondLine"));
        call!("setRoom", 120);
        // Notch, 440 to 640 of 1080: only title long enough to reach it goes below, header taller
        // by as much.
        record!("plain", under_notch!("Ada", 0, 0, 0));
        record!("short-notch", under_notch!("Ada", 440, 200, 80));
        record!("corner-notch", under_notch!("Ada", 980, 100, 80));
        record!("shallow-notch", under_notch!(long, 440, 200, 5));
        record!("long-notch", under_notch!(long, 440, 200, 80));
        record!("turned", call!("turn", false));
        record!("turned-back", call!("turn", true));
        // 8 px = stub's paddingMedium.
        under_notch!("Ada", 0, 0, 0);
        record!(
            "clear-by-padding",
            call!("notchNear", QString::from("headerTitle"), 9, 20, 0)
        );
        record!(
            "within-padding",
            call!("notchNear", QString::from("headerTitle"), 7, 20, 0)
        );
        under_notch!("Ada", 0, 0, 0);
        record!(
            "half-reported",
            call!("notchNear", QString::from("headerTitle"), 7, 20, 40)
        );
        // Second line longer than title.
        let wide = "Contact request, 12 members, and more words to be far wider";
        under_notch!("Ada", 0, 0, 0);
        record!("pair-plain", text!("Ada", wide));
        record!(
            "pair-above-second",
            call!("notchNear", QString::from("headerSubtitle"), 0, 0, 0)
        );
        record!(
            "pair-beside-second",
            call!("notchNear", QString::from("headerSubtitle"), 0, 1, 0)
        );
        // Second line not drawn, no room: its length says nothing.
        call!("setRoom", 40);
        under_notch!("Ada", 200, 680, 0);
        record!("hidden-plain", text!("Ada", wide));
        under_notch!("Ada", 200, 680, 80);
        record!("hidden-second", text!("Ada", wide));
        call!("setRoom", 120);
        // Text changes on open page, events run between. Name gains emoji: its markup, longer than
        // the page, is not the name's length.
        record!("grows-before", under_notch!("Ada", 440, 200, 80));
        text!("Ada \u{1f389}", "");
    });
    plan.after(1, move || unsafe {
        record!("gains-emoji", text!("Ada", ""));
        record!("grows", text!(long, ""));
    });
    plan.after(1, move || unsafe {
        record!("shrinks", text!("Ada", ""));
        // Notch 42 high: beside title of a pair, above title alone.
        under_notch!(long, 440, 200, 42);
        text!(long, "7 members");
    });
    plan.after(1, move || unsafe {
        record!("second-line-leaves", text!(long, ""));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    assert_layout(&steps);
}

/// `PageHeader` height and colours; long title capped at page less margins, short one at own width.
fn assert_layout(steps: &[(&str, String)]) {
    let context = format!("steps: {steps:?}");
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let layout = |label: &str| -> (f64, f64, f64, String) {
        let text = value(label);
        let mut parts = text.split(',');
        let mut number = || parts.next().and_then(|n| n.parse().ok()).unwrap_or(-1.0);
        let (height, width, x) = (number(), number(), number());
        (
            height,
            width,
            x,
            parts.next().unwrap_or_default().to_string(),
        )
    };
    let close = |a: f64, b: f64| (a - b).abs() < 0.5;

    for label in ["load", "load-short"] {
        assert_eq!(value(label), "ok", "the header did not load. {context}");
    }
    // Stub theme: itemSizeLarge 120, horizontalPageMargin 24, header highlight-coloured until it
    // leads somewhere. Long title reaches past middle, ends at right margin, never crosses left.
    let (height, width, x, colour) = layout("long");
    assert!(
        close(height, 120.0)
            && width > 540.0
            && x >= 24.0 - 0.5
            && close(x + width, 1080.0 - 24.0)
            && colour == "highlight",
        "a long title is not laid out as PageHeader lays one out: \
         {height} {width} {x} {colour}. {context}"
    );
    // Short title: text width.
    let (_, width, x, _) = layout("short");
    assert!(
        width < 200.0 && close(x + width, 1080.0 - 24.0),
        "a short title is not right-aligned at its own width: {width} {x}. {context}"
    );
    let (_, _, _, colour) = layout("leads");
    assert_eq!(
        colour, "primary",
        "a header that leads somewhere is not drawn in the page's colour. {context}"
    );
    assert_clear_of_notch(&value, &context);
    assert_second_line(&value("second-line"), &value("no-room"), context.as_str());
}

/// Upright, a line that would run into notch starts below it, room under lines kept (#168);
/// else header as on any phone. Once below, stays.
fn assert_clear_of_notch(value: &dyn Fn(&str) -> String, context: &str) {
    let numbers = |label: &str| -> [f64; 4] {
        value(label)
            .split(',')
            .filter_map(|number| number.parse().ok())
            .collect::<Vec<f64>>()
            .try_into()
            .unwrap_or_else(|_| panic!("no header to measure at {label}. {context}"))
    };
    let assert_as = |label: &str, plain: [f64; 4], lowered: bool| {
        let [top, room, height, notch] = numbers(label);
        let down = if lowered { notch - plain[0] } else { 0.0 };
        assert_eq!(
            [top, room, height],
            [plain[0] + down, plain[1], plain[2] + down],
            "{label}: header should be {}. {context}",
            if lowered {
                "below the notch"
            } else {
                "as with no notch"
            }
        );
    };
    let plain = numbers("plain");
    for label in [
        "short-notch",
        "shallow-notch",
        "turned",
        "grows-before",
        "gains-emoji",
        "second-line-leaves",
        "clear-by-padding",
    ] {
        assert_as(label, plain, false);
    }
    for label in [
        "corner-notch",
        "long-notch",
        "turned-back",
        "grows",
        "shrinks",
        "within-padding",
        "half-reported",
    ] {
        assert_as(label, plain, true);
    }
    assert_as("hidden-second", numbers("hidden-plain"), false);
    let pair = numbers("pair-plain");
    assert_as("pair-above-second", pair, false);
    assert_as("pair-beside-second", pair, true);
}

/// Second line: right-aligned at own width under title, no gap, pair centred where title alone
/// sat, in title's quieter colour. Gone entirely when no room for both.
fn assert_second_line(shown: &str, cramped: &str, context: &str) {
    let parts: Vec<&str> = shown.split(',').collect();
    assert_eq!(parts.len(), 7, "unexpected second line. {context}");
    let number = |at: usize| -> f64 { parts[at].parse().unwrap_or(-1.0) };
    let close = |a: f64, b: f64| (a - b).abs() < 1.5;
    let (width, x, gap, above, below) = (number(1), number(2), number(3), number(4), number(5));
    assert!(
        parts[0] == "shown"
            && width < 200.0
            && close(x + width, 1080.0 - 24.0)
            && close(gap, 0.0)
            && close(above, below)
            && parts[6] == "secondary",
        "the line under the title is not laid out as a header's second          line: {shown}. {context}"
    );
    assert!(
        cramped.starts_with("hidden"),
        "a header with no room for two lines still draws the second one,          so it reaches over what sits below it: {cramped}. {context}"
    );
}
