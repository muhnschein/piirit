//! Enter in chat-list search closes keyboard, keeps search. Field drops focus via
//! `page.dismissKeyboard()`; query and results stay, as page's `onActiveFocusChanged` closes search
//! only when field is empty.
//!
//! QML key events not delivered in this harness, so wiring checked against source:
//! `chatSearchField` must pass `Keys.onReturnPressed` and `Keys.onEnterPressed` to
//! `page.dismissKeyboard()`. The function itself is exercised via probe.

#![allow(clippy::expect_used, clippy::arithmetic_side_effects)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;
use std::path::PathBuf;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import QtQuick.Window 2.0
    // A shown window, so the page's field can hold active focus. Without
    // one, an item has focus but never active focus.
    Window {
        visible: true
        width: 480
        height: 800
        Loader { id: loader; anchors.fill: parent }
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
        function focus(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.forceActiveFocus()
            return 'ok'
        }
        function dismiss() {
            if (!loader.item) { return 'no-page' }
            loader.item.dismissKeyboard()
            return 'ok'
        }
        function page(property) {
            if (!loader.item) { return 'no-page' }
            return '' + loader.item[property]
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
    }
";

#[test]
fn enter_closes_the_keyboard_and_keeps_the_search() {
    let temp =
        std::env::temp_dir().join(format!("piirit-chat-search-enter-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    // Software scene graph: no GL needed (CI has no display).
    std::env::set_var("QT_QUICK_BACKEND", "software");
    std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_handle = engine.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }

    let mut plan = common::Plan::default();

    plan.after(1, move || {
        steps_handle.push((
            "load",
            call!(
                "load",
                QString::from(common::page_url("ChatListPage.qml")),
                1,
                false
            ),
        ));
    });

    // Text in field; field holds keyboard.
    plan.after(2, move || {
        steps_handle.push((
            "typed",
            call!(
                "setText",
                QString::from("chatSearchField"),
                QString::from("chat 2")
            ),
        ));
        steps_handle.push(("focused", call!("focus", QString::from("chatSearchField"))));
    });

    // Past 250ms debounce; Enter pressed; result read after.
    plan.after(2, move || {
        steps_handle.push((
            "focus-before",
            call!(
                "get",
                QString::from("chatSearchField"),
                QString::from("activeFocus")
            ),
        ));
        steps_handle.push(("dismiss", call!("dismiss")));
        steps_handle.push((
            "focus-after",
            call!(
                "get",
                QString::from("chatSearchField"),
                QString::from("activeFocus")
            ),
        ));
        steps_handle.push((
            "text-after",
            call!(
                "get",
                QString::from("chatSearchField"),
                QString::from("text")
            ),
        ));
        steps_handle.push((
            "search-open-after",
            call!("page", QString::from("searchOpen")),
        ));
        steps_handle.push((
            "query-after",
            call!("get", QString::from("search"), QString::from("query")),
        ));
    });

    plan.after(1, move || {
        engine_handle.quit();
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

    assert_outcome(&steps);
    assert_source_wires_enter();
}

/// Enter closes keyboard; search stays open.
fn assert_outcome(steps: &[(&str, String)]) {
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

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
        value("focused"),
        "ok",
        "the search field could not take focus. {context}"
    );
    assert_eq!(
        value("focus-before"),
        "true",
        "the search field did not hold focus before Enter, so the test proves \
         nothing about closing the keyboard. {context}"
    );
    assert_eq!(
        value("dismiss"),
        "ok",
        "dismissKeyboard could not be called on the page. {context}"
    );
    assert_eq!(
        value("focus-after"),
        "false",
        "Enter did not close the keyboard: the search field still has focus. {context}"
    );
    assert_eq!(
        value("text-after"),
        "chat 2",
        "closing the keyboard cleared the query. {context}"
    );
    assert_eq!(
        value("search-open-after"),
        "true",
        "closing the keyboard closed the search. {context}"
    );
    assert_eq!(
        value("query-after"),
        "chat 2",
        "closing the keyboard dropped the query the results are for. {context}"
    );
}

/// Field's block passes both Enter keys to `page.dismissKeyboard()`, and page defines it.
fn assert_source_wires_enter() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/pages/ChatListPage.qml");
    let source = std::fs::read_to_string(&path).expect("read ChatListPage.qml");

    assert!(
        source.contains("function dismissKeyboard() {"),
        "ChatListPage.qml does not define dismissKeyboard()"
    );

    let marker = source
        .find("objectName: \"chatSearchField\"")
        .expect("chatSearchField is not in ChatListPage.qml");
    let open = source
        .match_indices("SearchField {")
        .map(|(at, _)| at)
        .take_while(|at| *at < marker)
        .last()
        .expect("no SearchField { opens the chatSearchField block");
    let (_, field) = source.split_at(open);
    let mut depth = 0usize;
    let mut end = None;
    for (offset, byte) in field.bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(offset);
                    break;
                }
            }
            _ => {}
        }
    }
    let (block, _) = field.split_at(end.expect("chatSearchField block closes"));

    for handler in [
        "Keys.onReturnPressed: page.dismissKeyboard()",
        "Keys.onEnterPressed: page.dismissKeyboard()",
    ] {
        assert!(
            block.contains(handler),
            "the chatSearchField block lacks `{handler}`, so Enter leaves the keyboard up"
        );
    }
}
