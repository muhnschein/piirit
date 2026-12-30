//! Typing in chat-list search reaches a model: grouped search (chats, contacts, messages); chat
//! list underneath left as is, so clearing costs nothing.
//!
//! Field lives in list's `header` (Component property, own scope): page timer reading
//! `searchField.text` threw `ReferenceError` per keystroke, query never set -- field looked live,
//! did nothing.

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        function load(url, accountId, archived) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: accountId, archived: archived })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        // `data` rather than `children`: the model is a plain QObject, so
        // it is not among an Item's visual children at all.
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            // A list's header and delegates hang off contentItem.
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            return null
        }
        function setText(name, value) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.text = value
            return 'ok'
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
    }
";

#[test]
fn typing_in_the_search_field_reaches_the_model() {
    let mut probe = Probe::new("chat-search")
        .core()
        .stubs()
        .load(PROBE_QML)
        .start();

    probe.after(1, move |qml| {
        qml.record(
            "load",
            call!(qml, "load", common::page_url("ChatListPage.qml"), 1, false),
        );
    });

    // Both chats there before typing.
    probe.after(2, move |qml| {
        qml.record("before", call!(qml, "get", "chats", "count"));
        qml.record("typed", call!(qml, "setText", "chatSearchField", "chat 2"));
    });

    // Past 250ms debounce and round trip.
    probe.after(2, move |qml| {
        qml.record("query", call!(qml, "get", "search", "query"));
        qml.record("after", call!(qml, "get", "search", "count"));
        qml.record("list-untouched", call!(qml, "get", "chats", "count"));
    });

    probe.run();

    assert_outcome(&probe);
}

/// Field drives model.
fn assert_outcome(probe: &Probe) {
    let value = |label: &str| probe.value(label);
    let context = format!("steps: {:?}", probe.steps());

    assert_eq!(
        value("load"),
        "ok",
        "the chat list page did not load. {context}"
    );
    assert_eq!(
        value("typed"),
        "ok",
        "the search field was not found on the page. {context}"
    );
    assert_eq!(
        value("before"),
        "2",
        "the unfiltered list did not hold both seeded chats. {context}"
    );
    assert_eq!(
        value("query"),
        "chat 2",
        "what was typed never reached the model, so the search does nothing. {context}"
    );
    assert_eq!(
        value("after"),
        "1",
        "the query reached the model but nothing was found for it. {context}"
    );
    assert_eq!(
        value("list-untouched"),
        "2",
        "searching refetched the chat list underneath, which is a round trip \
         per keystroke for a list nobody is looking at. {context}"
    );
}
