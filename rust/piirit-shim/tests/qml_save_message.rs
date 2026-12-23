//! Save message on the row menu, and the mark a saved message wears.
//!
//! As reference clients: Save on any message but core notices, not inside Saved Messages; Unsave
//! once saved; in Saved Messages, a copy offers the way to its original while core still has one.
//! Star in footer on both ends, beside a pinned message's 📌. Core side: `save_message.rs`.

// Qt harness: see qml_reactions.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        width: 540
        height: 900

        property string raised: ''

        ListModel { id: rows }
        Loader { id: list; width: 540; height: 900 }
        Loader { id: single }
        function row(id, extra) {
            var base = {
                message_id: id, text: 'words ' + id, styled_text: '',
                is_outgoing: false, is_info: false,
                state: 16, timestamp: 1700000000 + id, day_number: 19675,
                sender_name: 'Ada', sender_color: '#00875a',
                is_forwarded: false, quote_text: '', quote_author: '',
                file_path: '', file_name: '', file_mime: '', file_bytes: 0,
                view_type: 'Text', image_width: 0, image_height: 0,
                is_new: false, has_html: false, is_edited: false,
                download_state: 'Done', vcard_name: '', vcard_addr: '',
                vcard_color: '', webxdc_name: '', webxdc_document: '',
                webxdc_summary: '', webxdc_icon: '', reactions: '',
                my_reaction: '', loaded: true,
                saved_message_id: 0, original_message_id: 0
            }
            for (var key in extra) { base[key] = extra[key] }
            rows.append(base)
        }
        function load(url) {
            // See-through, as on phones.
            Theme.secondaryColor = '#99a0a0a0'
            row(1, {})
            // Saved before: copy 55 sits in Saved Messages.
            row(2, { saved_message_id: 55 })
            // Core's own notice.
            row(3, { is_info: true })
            // As Saved Messages lists them: copy of message 40, and one whose original is gone.
            row(4, { original_message_id: 40 })
            row(5, {})
            list.setSource(url, { model: rows })
            if (list.status !== Loader.Ready) { return 'load-failed' }
            list.item.saveMessageRequested.connect(function(messageId) {
                raised += 'save:' + messageId + ';'
            })
            list.item.unsaveMessageRequested.connect(function(messageId) {
                raised += 'unsave:' + messageId + ';'
            })
            list.item.originalRequested.connect(function(originalId) {
                raised += 'original:' + originalId + ';'
            })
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
        function rowsInOrder() {
            var found = findAll(list.item, 'messageRow', [])
            var seen = []
            for (var i = 0; i < found.length; i++) {
                if (seen.indexOf(found[i]) === -1) { seen.push(found[i]) }
            }
            seen.sort(function(a, b) { return a.y - b.y })
            return seen
        }
        /// Save, Unsave, Show in chat, bookmark: as offered on one row.
        function offers(index) {
            var rows = rowsInOrder()
            if (index >= rows.length) { return 'missing:row' }
            var names = ['saveMessageItem', 'unsaveMessageItem', 'originalItem']
            var out = []
            for (var i = 0; i < names.length; i++) {
                var item = findIn(rows[index].menu, names[i])
                out.push('' + (item !== null && item.visible))
            }
            var mark = findIn(rows[index], 'savedMark')
            out.push(mark ? '' + mark.visible : 'missing')
            return out.join(' ')
        }
        /// Words of Show in chat; drawing on saved row's mark.
        function shown() {
            var rows = rowsInOrder()
            return findIn(rows[0].menu, 'originalItem').text + '|'
                   + ('' + findIn(rows[1], 'savedMark').source).split('?file=')[1]
                       .split('/').pop()
        }
        function pick(index, name) {
            var rows = rowsInOrder()
            if (index >= rows.length) { return 'missing:row' }
            var item = findIn(rows[index].menu, name)
            if (!item) { return 'missing:' + name }
            rows[index].menu.tap(item)
            return 'ok'
        }
        function raisedSignals() { return raised }
        /// Pin on offer on a row, chat taking pins.
        function pinOffer(index) {
            list.item.canPin = true
            return '' + (findIn(rowsInOrder()[index].menu, 'pinItem') !== null)
        }
        function setSelfTalk(on) { list.item.selfTalk = on; return 'ok' }

        /// One bubble alone: 'room made for bookmark / bookmark inside bubble, clear of the time'.
        /// Pinned: '/ 📌 still leads footer text'.
        function markFits(url, saved, pinned) {
            single.source = ''
            single.setSource(url, {
                width: 540, messageText: 'k', isEdited: true, isOutgoing: true,
                deliveryState: 28, sentAt: 1700000000, isSaved: saved, isPinned: pinned
            })
            if (single.status !== Loader.Ready) { return 'load-failed' }
            var bubble = single.item
            var footer = findIn(bubble, 'footerLabel')
            var mark = findIn(bubble, 'savedMark')
            if (!footer || !mark) { return 'missing' }
            var textStart = footer.x + footer.width - footer.contentWidth
            return (bubble.bodyWidth >= footer.contentWidth + bubble.savedMarkWidth) + ' '
                   + (mark.visible === saved) + ' '
                   + (!saved || (mark.x >= footer.x && mark.x + mark.width <= textStart))
                   + ' ' + (footer.contentWidth > 60)
                   + (pinned ? ' ' + (footer.text.indexOf('📌') === 0) : '')
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_message_offers_save_then_unsave_and_a_saved_copy_leads_to_its_original() {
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
        let list = QString::from(common::component_url("ConversationList.qml"));
        common::record(&recorded, "load", call!("load", list));
    });
    let recorded = steps.clone();
    plan.after(1, move || unsafe {
        common::record(&recorded, "shown", call!("shown"));
        common::record(&recorded, "plain", call!("offers", 0));
        common::record(&recorded, "saved", call!("offers", 1));
        common::record(&recorded, "notice", call!("offers", 2));
        common::record(&recorded, "copy-elsewhere", call!("offers", 3));
        common::record(&recorded, "saved-pin", call!("pinOffer", 1));
        call!("pick", 0, QString::from("saveMessageItem"));
        call!("pick", 1, QString::from("unsaveMessageItem"));
        call!("setSelfTalk", true);
    });
    let recorded = steps.clone();
    plan.after(1, move || unsafe {
        common::record(&recorded, "copy", call!("offers", 3));
        common::record(&recorded, "orphan", call!("offers", 4));
        call!("pick", 3, QString::from("originalItem"));
        common::record(&recorded, "raised", call!("raisedSignals"));
        let bubble = QString::from(common::component_url("MessageDelegate.qml"));
        common::record(
            &recorded,
            "mark",
            call!("markFits", bubble.clone(), true, false),
        );
        common::record(
            &recorded,
            "no-mark",
            call!("markFits", bubble.clone(), false, false),
        );
        common::record(&recorded, "mark-pin", call!("markFits", bubble, true, true));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let steps = steps.borrow();
    let value = |label: &str| common::value_of(&steps, label);
    let context = format!("steps: {steps:?}");

    assert_eq!(value("load"), "ok", "the list did not load. {context}");
    assert_eq!(
        value("shown"),
        "Show in chat|bookmark-on.svg&ink=%2399a0a0a0&lit=%2399a0a0a0&inkStrength=0.6&litStrength=0.6",
        "the way to the original changed its words, or the saved mark its drawing. {context}"
    );
    // Save, Unsave, Show in chat, bookmark.
    assert_eq!(
        value("plain"),
        "true false false false",
        "an unsaved message offers Save only, and wears no bookmark. {context}"
    );
    assert_eq!(
        value("saved"),
        "false true false true",
        "a saved message offers Unsave in Save's place, and wears the bookmark. {context}"
    );
    assert_eq!(
        value("notice"),
        "false false false false",
        "a core notice cannot be saved (reference clients: out of context it confuses). {context}"
    );
    assert_eq!(
        value("copy-elsewhere"),
        "true false false true",
        "the way to an original is offered outside Saved Messages. {context}"
    );
    assert_eq!(
        value("saved-pin"),
        "true",
        "a saved message must still offer Pin: save and pin are separate. {context}"
    );
    assert_eq!(
        value("copy"),
        "false false true true",
        "in Saved Messages a copy offers its original, not another save. {context}"
    );
    assert_eq!(
        value("orphan"),
        "false false false false",
        "a Saved Messages row with no original left offered one, or a save. {context}"
    );
    assert_eq!(
        value("raised"),
        "save:1;unsave:2;original:40;",
        "each item names its message; the way back names the original, not the copy. {context}"
    );
    assert_eq!(
        value("mark"),
        "true true true true",
        "the bookmark does not fit: room in bubble / shown / inside bubble before the time / footer \
         wider than the narrowest bubble, else this proves nothing. {context}"
    );
    assert_eq!(
        value("no-mark"),
        "true true true true",
        "an unsaved bubble drew the bookmark or lost its footer. {context}"
    );
    assert_eq!(
        value("mark-pin"),
        "true true true true true",
        "saved and pinned: bookmark must sit before 📌 and time, with room for both. {context}"
    );
}
