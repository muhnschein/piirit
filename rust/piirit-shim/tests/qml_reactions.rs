//! Reactions as conversation draws them: chips hung off bubble's inside bottom
//! corner, ours lit; quick-reaction row atop a row's menu.
//!
//! Delegate and list loaded alone, as other QML tests: page cannot load headlessly.

// Qt harness: `unsafe` `env::set_var` before Qt starts (`unused_unsafe`: unsafe only from
// edition 2024), `borrow_as_ptr` for engine pointer.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        width: 540
        height: 400

        property string raised: ''

        // The delegate on its own.
        Loader { id: delegate }
        function loadDelegate(url) {
            delegate.setSource(url, { width: 540 })
            if (delegate.status !== Loader.Ready) { return 'load-failed' }
            delegate.item.reactionRequested.connect(function(emoji) {
                raised = 'chip:' + emoji
            })
            return 'ok'
        }
        function set(property, value) {
            delegate.item[property] = value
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
            for (var i = 0; kids && i < kids.length; i++) {
                findAll(kids[i], name, out)
            }
            return out
        }
        function get(name, property) {
            var item = findIn(delegate.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        function chips() {
            var found = findAll(delegate.item, 'reactionChip', [])
            var parts = []
            for (var i = 0; i < found.length; i++) {
                var emoji = findIn(found[i], 'chipEmoji')
                var count = findIn(found[i], 'chipCount')
                parts.push((emoji ? emoji.emoji : '?')
                           + (count && count.text.length > 0 ? ' ' + count.text : '')
                           + (emoji && emoji.drawn ? '' : '~')
                           + (found[i].mine ? '*' : '')
                           + '@' + Math.round(found[i].x))
            }
            return parts.join('|')
        }
        function tapChip(index) {
            var found = findAll(delegate.item, 'reactionChip', [])
            if (index >= found.length) { return 'missing' }
            delegate.item.reactionRequested(found[index].emoji)
            return 'ok'
        }
        function height() { return '' + delegate.item.height }
        function raisedSignal() { return raised }

        // The list, over a plain model with one row in it.
        ListModel { id: rows }
        Loader { id: list; width: 540; height: 400 }
        function loadList(url) {
            rows.append({
                message_id: 7, text: 'one', is_outgoing: false,
                is_info: false, state: 16,
                timestamp: 1700000000, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                quote_text: '', quote_author: '', file_path: '',
                file_name: '', view_type: 'Text', image_width: 0,
                image_height: 0, reactions: '', my_reaction: '👍'
            })
            list.setSource(url, { model: rows })
            if (list.status !== Loader.Ready) { return 'load-failed' }
            // As the page binds it, in a chat that takes messages.
            list.item.canReact = true
            list.item.reactionRequested.connect(function(id, emoji) {
                raised = 'menu:' + id + ':' + emoji
            })
            list.item.reactionPickerRequested.connect(function(id, current) {
                raised = 'more:' + id + ':' + current
            })
            return 'ok'
        }
        // The menu is a property of the row, not a visual child of it.
        function menuOptions() {
            var row = findIn(list.item, 'messageRow')
            if (!row || !row.menu) { return 'no-menu' }
            var found = findAll(row.menu, 'reactionOption', [])
            var parts = []
            for (var i = 0; i < found.length; i++) { parts.push(found[i].emoji) }
            return parts.join('')
        }
        function pickOption(index) {
            var row = findIn(list.item, 'messageRow')
            if (!row || !row.menu) { return 'no-menu' }
            var found = findAll(row.menu, 'reactionOption', [])
            if (index >= found.length) { return 'missing' }
            found[index].choose()
            return 'ok'
        }
        // The '+' after the emoji: the picker, for the message the menu
        // was opened on and the reader's own reaction on it.
        function pickMore() {
            var row = findIn(list.item, 'messageRow')
            if (!row || !row.menu) { return 'no-menu' }
            var more = findIn(row.menu, 'reactionMore')
            if (!more) { return 'missing' }
            more.choose()
            return 'ok'
        }
        function moreVisible() {
            var row = findIn(list.item, 'messageRow')
            if (!row || !row.menu) { return 'no-menu' }
            var more = findIn(row.menu, 'reactionMore')
            return more ? '' + more.visible : 'missing'
        }
        function setCanReact(on) {
            list.item.canReact = on
            return 'ok'
        }
        function clearRaised() { raised = ''; return 'ok' }
        // A chip on the list's row, tapped.
        function tapListChip() {
            var row = findIn(list.item, 'messageDelegate')
            if (!row) { return 'missing' }
            row.reactionRequested('👍')
            return 'ok'
        }
        function setChannel(on) {
            list.item.channel = on
            return 'ok'
        }
        function slots() {
            var row = findIn(list.item, 'messageRow')
            if (!row || !row.menu) { return 'no-menu' }
            var picker = findIn(row.menu, 'reactionPicker')
            return picker ? '' + picker.slots : 'missing'
        }
        function pickerVisible() {
            var row = findIn(list.item, 'messageRow')
            if (!row || !row.menu) { return 'no-menu' }
            var picker = findIn(row.menu, 'reactionPicker')
            return picker ? '' + picker.visible : 'missing'
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn reactions_are_chips_on_the_message_and_a_row_in_its_menu() {
    // SAFETY: single-threaded; set before Qt starts.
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

    plan.after(1, move || unsafe {
        record!(
            "load",
            call!(
                "loadDelegate",
                QString::from(common::component_url("MessageDelegate.qml"))
            )
        );
        call!("set", QString::from("messageText"), QString::from("hello"));
    });
    plan.after(1, move || unsafe {
        record!("bare-height", call!("height"));
        record!(
            "bare-row",
            call!(
                "get",
                QString::from("reactionRow"),
                QString::from("visible")
            )
        );
        call!(
            "set",
            QString::from("reactions"),
            QString::from(
                r#"[{"emoji":"👍","count":2,"self":true},{"emoji":"❤️","count":1,"self":false}]"#
            )
        );
    });
    plan.after(1, move || unsafe {
        record!("reacted-height", call!("height"));
        record!(
            "reacted-row",
            call!(
                "get",
                QString::from("reactionRow"),
                QString::from("visible")
            )
        );
        record!("chips", call!("chips"));
        record!(
            "footer-y",
            call!("get", QString::from("footerLabel"), QString::from("y"))
        );
        record!(
            "row-y",
            call!("get", QString::from("reactionRow"), QString::from("y"))
        );
        record!(
            "row-height",
            call!("get", QString::from("reactionRow"), QString::from("height"))
        );
        record!(
            "row-x",
            call!("get", QString::from("reactionRow"), QString::from("x"))
        );
        record!(
            "row-width",
            call!("get", QString::from("reactionRow"), QString::from("width"))
        );
        record!(
            "bubble-x",
            call!("get", QString::from("bubble"), QString::from("x"))
        );
        record!(
            "bubble-width",
            call!("get", QString::from("bubble"), QString::from("width"))
        );
        record!(
            "bubble-height",
            call!("get", QString::from("bubble"), QString::from("height"))
        );
        record!("tap", call!("tapChip", 1));
        record!("chip-raised", call!("raisedSignal"));
        call!("set", QString::from("reactions"), QString::from(""));
    });
    plan.after(1, move || unsafe {
        record!(
            "cleared-row",
            call!(
                "get",
                QString::from("reactionRow"),
                QString::from("visible")
            )
        );
        record!("cleared-height", call!("height"));
        record!(
            "list",
            call!(
                "loadList",
                QString::from(common::component_url("ConversationList.qml"))
            )
        );
    });
    plan.after(1, move || unsafe {
        record!("picker", call!("pickerVisible"));
        record!("options", call!("menuOptions"));
        record!("pick", call!("pickOption", 1));
        record!("menu-raised", call!("raisedSignal"));
        record!("more", call!("pickMore"));
        record!("more-raised", call!("raisedSignal"));
        record!("more-visible", call!("moreVisible"));
        record!("slots", call!("slots"));
        call!("clearRaised");
        call!("tapListChip");
        record!("list-chip", call!("raisedSignal"));
        call!("setChannel", true);
    });
    plan.after(1, move || unsafe {
        record!("channel-options", call!("menuOptions"));
        record!("channel-more", call!("moreVisible"));
        record!("channel-slots", call!("slots"));
        record!("channel-pick", call!("pickOption", 4));
        record!("channel-raised", call!("raisedSignal"));
        // Chat that takes nothing (left group, keyless): no picker, chip tap sends nothing.
        call!("setChannel", false);
        call!("setCanReact", false);
        call!("clearRaised");
    });
    plan.after(1, move || unsafe {
        record!("stub-picker", call!("pickerVisible"));
        call!("tapListChip");
        record!("stub-chip", call!("raisedSignal"));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    assert_outcome(&steps);
}

#[allow(clippy::too_many_lines)]
fn assert_outcome(steps: &[(&str, String)]) {
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    assert_eq!(value("load"), "ok", "the delegate did not load. {context}");
    assert_eq!(
        value("bare-row"),
        "false",
        "a message nobody reacted to shows a reaction strip. {context}"
    );
    assert_eq!(
        value("reacted-row"),
        "true",
        "a message with reactions does not show them. {context}"
    );
    // Ours marked; count shows only past one; both drawn as pictures, not text (`~` would
    // say text); second chip after first, not on top.
    let chips = value("chips");
    let parts: Vec<&str> = chips.split('|').collect();
    assert_eq!(
        parts.len(),
        2,
        "two reactions are not two chips: {chips:?}. {context}"
    );
    assert!(
        parts[0].starts_with("👍 2*@0"),
        "the first chip is not our counted thumbs-up at the start: {chips:?}. {context}"
    );
    let second_x: f64 = parts[1]
        .rsplit('@')
        .next()
        .and_then(|x| x.parse().ok())
        .unwrap_or(-1.0);
    assert!(
        parts[1].starts_with("❤️@") && second_x > 0.0,
        "the second chip is not an unmarked, uncounted heart placed after \
         the first: {chips:?}. {context}"
    );

    let bare: f64 = value("bare-height").parse().unwrap_or_default();
    let reacted: f64 = value("reacted-height").parse().unwrap_or_default();
    let cleared: f64 = value("cleared-height").parse().unwrap_or_default();
    assert!(
        bare > 0.0 && reacted > bare,
        "the row does not grow for its reactions (bare {bare}, reacted {reacted}). {context}"
    );
    // Strip hangs off bubble: below footer (bubble's last line), straddling bubble's bottom
    // edge, at inside corner: right one for others' messages (bubble on left).
    let number = |label: &str| value(label).parse::<f64>().unwrap_or(-1.0);
    let (row_y, row_height) = (number("row-y"), number("row-height"));
    let (row_x, row_width) = (number("row-x"), number("row-width"));
    let footer_y = number("footer-y");
    let (bubble_x, bubble_width, bubble_height) = (
        number("bubble-x"),
        number("bubble-width"),
        number("bubble-height"),
    );
    assert!(
        row_y > footer_y && row_y < bubble_height && row_y + row_height > bubble_height,
        "the strip does not straddle the bubble's bottom edge below the footer \
         (strip {row_y}+{row_height}, footer {footer_y}, bubble {bubble_height}). {context}"
    );
    // Inside bubble, ending at right padding, not starting at left.
    let bubble_right = bubble_x + bubble_width;
    let row_right = row_x + row_width;
    assert!(
        row_x > bubble_x && row_right < bubble_right && bubble_right - row_right < 16.0,
        "the strip is not at the bubble's inside corner for an incoming message \
         (strip {row_x}..{row_right}, bubble {bubble_x}..{bubble_right}). {context}"
    );
    assert_eq!(
        value("chip-raised"),
        "chip:❤️",
        "tapping a chip did not name its emoji. {context}"
    );
    assert_eq!(
        value("cleared-row"),
        "false",
        "the strip stays once the reactions are gone. {context}"
    );
    assert!(
        (cleared - bare).abs() < 0.5,
        "the row did not shrink back once the reactions were gone \
         (bare {bare}, cleared {cleared}). {context}"
    );

    assert_eq!(value("list"), "ok", "the list did not load. {context}");
    assert_eq!(
        value("list-chip"),
        "menu:7:👍",
        "a chip tapped on a list row reaches nobody. {context}"
    );
    assert_eq!(
        (value("stub-picker"), value("stub-chip")),
        ("false".to_string(), String::new()),
        "a chat that takes no messages offers reactions, or a chip tap sends one, which \
         core refuses. {context}"
    );
    assert_eq!(
        value("picker"),
        "true",
        "the row's menu offers no reactions. {context}"
    );
    assert_eq!(
        value("options"),
        "👍❤️😂😮😢🙏",
        "the quick reactions are not the six the reference clients offer. {context}"
    );
    assert_eq!(
        value("menu-raised"),
        "menu:7:❤️",
        "picking from the menu did not name the message and the emoji. {context}"
    );
    assert_eq!(
        value("more"),
        "ok",
        "the menu has no way to every other emoji. {context}"
    );
    assert_eq!(
        value("more-raised"),
        "more:7:👍",
        "the '+' did not ask for the picker for this message, with the \
         reader's own reaction to mark. {context}"
    );
    assert_eq!(
        value("more-visible"),
        "true",
        "an ordinary chat's menu hides the '+'. {context}"
    );

    // Channel: core's five, spelled as core compares them (heart with U+FE0F), no "+".
    assert_eq!(
        value("channel-options"),
        "\u{1F44D}\u{1F44E}\u{2764}\u{FE0F}\u{1F602}\u{1F641}",
        "a channel's quick reactions are not the five the core takes there. {context}"
    );
    assert_eq!(
        value("channel-more"),
        "false",
        "a channel's menu offers every other emoji, which the core refuses there. {context}"
    );
    // Row centred over its slots: spare one would push five off centre.
    assert_eq!(
        (value("slots"), value("channel-slots")),
        ("7".to_string(), "5".to_string()),
        "the row is not laid out for six reactions and '+', or a channel's five. {context}"
    );
    assert_eq!(
        value("channel-raised"),
        "menu:7:\u{1F641}",
        "picking in a channel did not name the message and the emoji. {context}"
    );
}
