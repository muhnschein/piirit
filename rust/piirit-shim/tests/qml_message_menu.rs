//! Message menu (#506): words in one order, emoji above, icons below, each as message allows.
//! Emoji and icons are picked as words are: tap, or hold, slide, let go.
//!
//! Finger comes from stub `ContextMenu`, modelled on Silica's; real one only on a phone.

// Qt harness: `unsafe` `env::set_var` pre-Qt (`unused_unsafe`: unsafe only from edition
// 2024), `borrow_as_ptr` for engine pointer.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        width: 540
        height: 900
        property string raised: ''
        ListModel { id: rows }
        Loader { id: list; width: 540; height: 900 }
        // Press that opened menu, on a part of the row: picture, chip.
        Item {
            id: held
            x: 130
            width: 200
            height: 80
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
        /// Menu of message `id` (ids are rows from the top).
        function menuOf(id) {
            var found = findAll(list.item, 'messageRow', [])
            var seen = found.filter(function(row, at) { return found.indexOf(row) === at })
            seen.sort(function(a, b) { return a.y - b.y })
            return seen[id - 1].menu
        }
        /// Entries shown, top to bottom; a strip's cells left to right in brackets.
        function menuText(id) {
            var out = []
            var entries = findIn(menuOf(id), 'reactionPicker').parent.children
            for (var i = 0; i < entries.length; i++) {
                var entry = entries[i]
                if (!entry.visible) { continue }
                if (entry.objectName === 'reactionPicker') {
                    out.push('[' + entry.count + ' emoji]')
                } else if (entry.objectName === 'actionRow') {
                    var cells = []
                    for (var k = 0; k < entry.children.length; k++) {
                        if (/Item$/.test(entry.children[k].objectName)) {
                            cells.push(entry.children[k])
                        }
                    }
                    cells.sort(function(a, b) { return a.x - b.x })
                    out.push('[' + cells.map(function(cell) {
                        return ('' + cell.source).split('?file=').pop().split(/[?&]/)[0]
                            .split('/').pop().replace('.svg', '')
                    }).join(' ') + ']')
                } else {
                    out.push(entry.text)
                }
            }
            return out.join(' ')
        }
        function tap(id, name, nth) {
            raised = ''
            var menu = menuOf(id)
            menu.tap(findAll(menu, name, [])[nth])
            return raised
        }
        /// Lit now: cell under finger by strip's mark, or not; menu's own bar; image cell's ink.
        function lit(menu, cell) {
            var strip = cell.parent
            var bar = menu.highlightColor.a === 0 ? 'nobar' : 'bar'
            if (strip.current === undefined) { return 'word ' + bar }
            var mark = findIn(strip, 'stripMark')
            var middle = cell.x + cell.width / 2
            var on = mark.visible && mark.x < middle && middle < mark.x + mark.width
                     && mark.width < 540 / 2
            var inked = cell.source === undefined || ('' + cell.source).indexOf('80c0ff') > 0
            return (on && inked ? 'cell ' : 'none ') + bar
        }
        /// Finger slid over `path` ('name' or 'name/nth'), let go on last: what lit on the way,
        /// what was asked, cells lit after. `how`: 'held' since before menu opened, 'pressed' on
        /// open menu, 'scrolled' held while list scrolled under it.
        function slide(id, how, path) {
            raised = ''
            var menu = menuOf(id)
            var out = []
            menu.hold(held)
            menu._flickableMoved = how === 'scrolled'
            path.split(' ').forEach(function(step, at) {
                var target = findAll(menu, step.split('/')[0], [])[+(step.split('/')[1] || 0)]
                if (how === 'pressed' && at === 0) {
                    menu.press(target)
                } else {
                    menu.moveTo(target)
                }
                out.push(lit(menu, target))
            })
            menu.letGo()
            out.push(raised)
            out.push(findIn(menu, 'actionRow').current + ','
                     + findIn(menu, 'reactionPicker').current)
            return out.join('|')
        }
        /// Finger `x` px into menu, at height of `name` strip, let go.
        function letGoAt(id, name, x) {
            raised = ''
            var menu = menuOf(id)
            menu.mouseX = x
            menu.pressed = true
            menu.highlight(findIn(menu, name))
            menu.letGo()
            return raised
        }
        /// Hold and let go without reaching an entry.
        function letGoNowhere(id) {
            raised = ''
            var menu = menuOf(id)
            menu.hold(held)
            held.mouseX = 20
            held.positionChanged({ x: 20, y: 5 })
            menu.letGo()
            return 'asked:' + raised
        }
        /// Slid to bin, letting go went unheeded (list moved): bin stays lit. Then tap on first
        /// icon.
        function tapAfterUnheeded(id) {
            raised = ''
            var menu = menuOf(id)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'deleteItem'))
            menu._flickableMoved = true
            menu.letGo()
            menu.tap(findIn(menu, 'saveMessageItem'))
            return raised
        }
        /// Finger off strip, no entry under it: bar fades from what it was.
        function barAfterLeaving(id) {
            var menu = menuOf(id)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'deleteItem'))
            menu.leave()
            return menu.highlightColor.a === 0 ? 'nobar' : 'bar'
        }
        /// Pin goes (send failed) under a resting finger: lit cell, and what letting go asks.
        function pinGoes(id) {
            raised = ''
            var menu = menuOf(id)
            menu.hold(held)
            menu.moveTo(findIn(menu, 'deleteItem'))
            rows.setProperty(id - 1, 'state', 24)
            var strip = findIn(menu, 'actionRow')
            var lit = strip.current + '/' + strip.count
            menu.letGo()
            return lit + ' ' + raised
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn every_choice_in_a_message_menu_is_picked_by_tap_and_by_slide() {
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
    let steps = common::Steps::default();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            QString::from_qvariant((*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            ))
            .unwrap_or_default()
        }};
    }

    let mut plan = common::Plan::default();
    let recorded = steps.clone();
    plan.after(1, move || unsafe {
        let url = QString::from(common::component_url("ConversationList.qml"));
        common::record(&recorded, "load", call!("load", url));
    });
    let recorded = steps.clone();
    plan.after(1, move || unsafe {
        for (label, id) in [
            ("theirs", 1),
            ("own", 2),
            ("picture", 3),
            ("failed", 4),
            ("saved-pinned", 5),
            ("notice", 6),
            ("file", 7),
        ] {
            common::record(&recorded, label, call!("menuText", id));
        }
        for (label, id, name, nth) in [
            ("tap-emoji", 1, "reactionOption", 1),
            ("tap-more", 1, "reactionMore", 0),
            ("tap-reply", 1, "replyItem", 0),
            ("tap-keep", 1, "saveMessageItem", 0),
            ("tap-unkeep", 5, "unsaveMessageItem", 0),
            ("tap-file", 3, "saveItem", 0),
            ("tap-pin", 1, "pinItem", 0),
            ("tap-unpin", 5, "unpinItem", 0),
            ("tap-delete", 1, "deleteItem", 0),
            ("tap-delete-own", 2, "deleteItem", 0),
        ] {
            common::record(&recorded, label, call!("tap", id, QString::from(name), nth));
        }
        for (label, id, how, path) in [
            (
                "slide-emoji",
                1,
                "held",
                "reactionOption/0 reactionOption/5",
            ),
            ("slide-more", 1, "held", "reactionOption/0 reactionMore"),
            (
                "slide-pressed",
                1,
                "pressed",
                "saveMessageItem pinItem deleteItem",
            ),
            (
                "slide-scrolled",
                1,
                "scrolled",
                "saveMessageItem pinItem deleteItem",
            ),
            ("rest-scrolled", 5, "scrolled", "deleteItem deleteItem"),
            (
                "slide-icons",
                3,
                "held",
                "saveMessageItem saveItem pinItem deleteItem",
            ),
            ("slide-back", 3, "held", "deleteItem saveMessageItem"),
            (
                "slide-through",
                1,
                "held",
                "reactionOption/3 replyItem deleteItem",
            ),
            (
                "slide-word",
                1,
                "held",
                "deleteItem reactionOption/2 replyItem",
            ),
        ] {
            common::record(
                &recorded,
                label,
                call!("slide", id, QString::from(how), QString::from(path)),
            );
        }
        for (label, name, x) in [
            ("edge-emoji-left", "reactionPicker", 0),
            ("edge-emoji-right", "reactionPicker", 539),
            ("edge-icon-left", "actionRow", 0),
            ("edge-icon-right", "actionRow", 539),
        ] {
            common::record(
                &recorded,
                label,
                call!("letGoAt", 1, QString::from(name), x),
            );
        }
        common::record(&recorded, "nowhere", call!("letGoNowhere", 1));
        common::record(
            &recorded,
            "tap-after-hold",
            call!("tap", 1, QString::from("deleteItem"), 0),
        );
        for (label, name, id) in [
            ("tap-after-unheeded", "tapAfterUnheeded", 1),
            ("bar-after-leaving", "barAfterLeaving", 1),
            ("pin-goes", "pinGoes", 2),
        ] {
            common::record(&recorded, label, call!(name, id));
        }
        (*engine_ptr).quit();
    });
    plan.run();
    engine.exec();

    let steps = steps.borrow();
    let context = format!("steps: {steps:?}");
    for (label, expected, why) in [
        ("load", "ok", "the list did not load"),
        (
            "theirs",
            "[7 emoji] Reply Forward Copy [bookmark pin icon-m-delete]",
            "someone's text message",
        ),
        (
            "own",
            "[7 emoji] Reply Forward Edit Copy [bookmark pin icon-m-delete]",
            "own text message",
        ),
        (
            "picture",
            "[7 emoji] Reply Forward [bookmark icon-m-downloads pin icon-m-delete]",
            "a picture is kept from its menu, as any file",
        ),
        (
            "failed",
            "[7 emoji] Reply Forward Edit Copy Send again [bookmark icon-m-delete]",
            "core refuses to pin a message that failed to send",
        ),
        (
            "saved-pinned",
            "[7 emoji] Reply Forward Copy [bookmark-on pin-on icon-m-delete]",
            "saved and pinned show filled",
        ),
        ("notice", "Copy [icon-m-delete]", "a core notice"),
        (
            "file",
            "[7 emoji] Reply Forward Copy Open Download \
             [bookmark icon-m-downloads pin icon-m-delete]",
            "a file",
        ),
        ("tap-emoji", "react:1:❤️;", "tap on an emoji"),
        ("tap-more", "more:1;", "tap on +"),
        ("tap-reply", "reply:1;", "tap on a word"),
        ("tap-keep", "keep:1;", "tap on the bookmark"),
        ("tap-unkeep", "unkeep:5;", "tap on the filled bookmark"),
        (
            "tap-file",
            "file:file:///tmp/piirit-menu/a b.jpg:sea.jpg;",
            "tap on the tray",
        ),
        ("tap-pin", "pin:1:true;", "tap on the pin"),
        ("tap-unpin", "pin:5:false;", "tap on the filled pin"),
        ("tap-delete", "delete:1:false;", "tap on the bin"),
        (
            "tap-delete-own",
            "delete:2:true;",
            "tap on the bin, own message",
        ),
        (
            "slide-emoji",
            "cell nobar|cell nobar|react:1:🙏;|-1,-1",
            "slide along the emoji",
        ),
        (
            "slide-more",
            "cell nobar|cell nobar|more:1;|-1,-1",
            "slide to +",
        ),
        (
            "slide-pressed",
            "cell nobar|cell nobar|cell nobar|delete:1:false;|-1,-1",
            "press on an icon of the open menu, slide to another",
        ),
        (
            "slide-scrolled",
            "none nobar|cell nobar|cell nobar|delete:1:false;|-1,-1",
            "slide sideways only, after the list scrolled to fit the menu",
        ),
        (
            "rest-scrolled",
            "none nobar|none nobar||-1,-1",
            "a finger that rests while the list scrolls picks nothing",
        ),
        (
            "slide-icons",
            "cell nobar|cell nobar|cell nobar|cell nobar|delete:3:false;|-1,-1",
            "slide along the icons",
        ),
        (
            "slide-back",
            "cell nobar|cell nobar|keep:3;|-1,-1",
            "slide back along the icons",
        ),
        (
            "slide-through",
            "cell nobar|word bar|cell nobar|delete:1:false;|-1,-1",
            "slide from emoji over a word to an icon",
        ),
        (
            "slide-word",
            "cell nobar|cell nobar|word bar|reply:1;|-1,-1",
            "slide over strips to a word",
        ),
        // Words take whole width; so do strips.
        ("edge-emoji-left", "react:1:👍;", "left of the emoji"),
        ("edge-emoji-right", "more:1;", "right of +"),
        ("edge-icon-left", "keep:1;", "left of the icons"),
        ("edge-icon-right", "delete:1:false;", "right of the icons"),
        ("nowhere", "asked:", "let go short of the menu"),
        (
            "tap-after-hold",
            "delete:1:false;",
            "tap on the menu a hold left open",
        ),
        (
            "tap-after-unheeded",
            "keep:1;",
            "a tap runs the cell lit before, not the one tapped",
        ),
        (
            "bar-after-leaving",
            "nobar",
            "menu's bar flashes as the finger leaves a strip",
        ),
        (
            "pin-goes",
            "1/2 delete:2:true;",
            "an icon that goes under a resting finger leaves another action lit than is run",
        ),
    ] {
        assert_eq!(
            common::value_of(&steps, label),
            expected,
            "{label}: {why}. {context}"
        );
    }
}
