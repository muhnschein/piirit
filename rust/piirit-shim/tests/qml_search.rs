//! Chat list search: chats, contacts, messages, under counted headings. Failed one leaves no
//! earlier query's rows, and is no "Nothing found".

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        property var searchModel: null

        function load(url, accountId) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: accountId, archived: false })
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
        // The rows are only reachable through the model the page owns.
        function bind() {
            var model = findIn(loader.item, 'search')
            if (!model) { return 'missing:search' }
            searchModel = model.rows
            return 'ok'
        }
        Repeater {
            id: rows
            model: searchModel
            Item {
                property string kind: model.kind
                property string title: model.title
                property string subtitle: model.subtitle
            }
        }
        /// Every row as `kind:title`, in the order the list shows them.
        function listed() {
            var out = ''
            for (var i = 0; i < rows.count; i++) {
                out += rows.itemAt(i).kind + ':' + rows.itemAt(i).title + ','
            }
            return out
        }
        function subtitles(wanted) {
            var out = ''
            for (var i = 0; i < rows.count; i++) {
                if (rows.itemAt(i).kind === wanted) {
                    out += rows.itemAt(i).subtitle + ','
                }
            }
            return out
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_search_finds_chats_contacts_and_messages_separately() {
    let temp = std::env::temp_dir().join(format!("piirit-search-{}", std::process::id()));
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    let fail = temp.join("fail-once");
    let exit = temp.join("exit-once");
    let hold = temp.join("hold");
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_FAIL_ONCE", &fail);
        std::env::set_var("PIIRIT_FAKE_EXIT_ONCE", &exit);
        std::env::set_var("PIIRIT_FAKE_HOLD", &hold);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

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
    macro_rules! get {
        ($name:expr, $property:expr) => {
            call!("get", QString::from($name), QString::from($property))
        };
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }

    // SAFETY: as every block here.
    let type_in = move |text: &str| unsafe {
        call!(
            "setText",
            QString::from("chatSearchField"),
            QString::from(text)
        );
    };

    let core_ptr = std::ptr::addr_of!(core_box);
    let mut plan = common::Plan::default();

    plan.after(1, move || unsafe {
        record!(
            "load",
            call!(
                "load",
                QString::from(common::page_url("ChatListPage.qml")),
                1
            )
        );
    });

    // "a" is in every seeded chat name, both contact addresses and word "message": one
    // query reaches all three groups.
    plan.after(2, move || unsafe {
        record!("bind", call!("bind"));
        record!(
            "typed",
            call!(
                "setText",
                QString::from("chatSearchField"),
                QString::from("a")
            )
        );
    });

    plan.after(3, move || unsafe {
        record!("rows", call!("listed"));
        record!(
            "message-subtitles",
            call!("subtitles", QString::from("message"))
        );
        record!("chats", get!("search", "chat_count"));
        record!("contacts", get!("search", "contact_count"));
        record!("messages", get!("search", "message_count"));
        record!("total", get!("search", "message_total"));
        record!("results-shown", get!("searchResults", "visible"));
        record!("list-shown", get!("chatList", "visible"));
        record!(
            "cleared",
            call!(
                "setText",
                QString::from("chatSearchField"),
                QString::from("")
            )
        );
    });

    plan.after(3, move || unsafe {
        record!("after-clearing", call!("listed"));
        record!("list-back", get!("chatList", "visible"));
        type_in("a");
    });

    // Failure after a hit, then after an answered miss.
    let failing = fail.clone();
    plan.after(1, move || unsafe {
        record!("rows-again", call!("listed"));
        std::fs::write(&failing, "search_messages").expect("drop fail-once file");
        type_in("ch");
    });
    plan.after(1, move || unsafe {
        record!("failed-rows", call!("listed"));
        record!("failed-count", get!("search", "count"));
        record!("failed-total", get!("search", "message_total"));
        record!("failed-nothing", get!("noResultsPlaceholder", "enabled"));
        record!("failed-says", get!("errorBanner", "text"));
        type_in("zzz");
    });
    plan.after(1, move || unsafe {
        record!("missed-nothing", get!("noResultsPlaceholder", "enabled"));
        std::fs::write(&fail, "search_messages").expect("drop fail-once file");
        type_in("zzzz");
        record!("typed-nothing", get!("noResultsPlaceholder", "enabled"));
    });
    plan.after(1, move || unsafe {
        record!("miss-failed", get!("noResultsPlaceholder", "enabled"));
        type_in("a");
    });
    // Answer held: rows of the query before stay in sight, but are not to be tapped.
    let release = hold.clone();
    plan.after(1, move || unsafe {
        record!("rows-tappable", get!("searchResult", "enabled"));
        std::fs::write(&hold, "search_messages").expect("drop hold file");
        type_in("ch");
        // Not asked yet: `searchDebounce` runs.
        record!("typed-tappable", get!("searchResult", "enabled"));
    });
    plan.after(1, move || unsafe {
        record!("held-rows", call!("listed"));
        record!("held-tappable", get!("searchResult", "enabled"));
        record!("held-nothing", get!("noResultsPlaceholder", "enabled"));
        std::fs::remove_file(&release).expect("let answer go");
        type_in("a");
    });
    // Core away: nothing searched, nothing left of the query before.
    plan.after(1, move || unsafe {
        record!("rows-before-away", call!("listed"));
        std::fs::write(&exit, "").expect("drop exit-once file");
        (*core_ptr).pinned().borrow_mut().check_health();
    });
    plan.poll(
        std::time::Duration::from_millis(50),
        100,
        move |last| unsafe {
            let away = (*core_ptr).pinned().borrow().status.to_string() == "reconnecting";
            if !away && !last {
                return false;
            }
            record!("away", away.to_string());
            type_in("ch");
            true
        },
    );
    // Before the core is back and answers.
    plan.poll(
        std::time::Duration::from_millis(50),
        100,
        move |last| unsafe {
            let rows = call!("listed");
            if !rows.is_empty() && !last {
                return false;
            }
            record!("away-rows", rows);
            record!("away-count", get!("search", "count"));
            (*engine_ptr).quit();
            true
        },
    );

    plan.run();
    engine.exec();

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
        value("bind"),
        "ok",
        "the page has no search model. {context}"
    );

    // Grouped in reference clients' order: chats, contacts, messages. Order is what makes
    // `section` give three headings, not three per row.
    assert_eq!(
        value("rows"),
        "chat:chat 1,chat:chat 2,chat:chat 3,\
         contact:ada,contact:grace,\
         message:chat 1,message:chat 1,message:chat 2,message:chat 3,",
        "the results are not grouped the way the headings claim. {context}"
    );
    // Message result names its chat and shows matched text: without chat name it is a line
    // from nowhere.
    assert_eq!(
        value("message-subtitles"),
        "message 1,message 2,message 10,message 30,",
        "message results do not show what matched. {context}"
    );

    assert_eq!(value("chats"), "3", "wrong chat count. {context}");
    assert_eq!(
        value("typed-nothing"),
        "false",
        "the miss before is shown for words not asked yet. {context}"
    );
    assert_eq!(value("contacts"), "2", "wrong contact count. {context}");
    assert_eq!(value("messages"), "4", "wrong message count. {context}");
    assert_eq!(
        value("total"),
        "4",
        "the total is what the heading says when the list is cut short. {context}"
    );

    // Swaps whole list: no mix-up with chat list.
    assert_eq!(
        value("results-shown"),
        "true",
        "results stayed hidden. {context}"
    );
    assert_eq!(
        value("list-shown"),
        "false",
        "the chat list stayed up. {context}"
    );

    // Clearing restores chat list.
    assert_eq!(
        value("after-clearing"),
        "",
        "clearing the field left the results behind. {context}"
    );
    assert_eq!(
        value("list-back"),
        "true",
        "clearing the field did not bring the chat list back. {context}"
    );

    assert_ne!(value("rows-again"), "", "{context}");
    assert_ne!(
        value("failed-says"),
        "",
        "the search did not fail. {context}"
    );
    assert_eq!(
        (
            value("failed-rows").as_str(),
            value("failed-count").as_str(),
            value("failed-total").as_str(),
            value("failed-nothing").as_str()
        ),
        ("", "0", "0", "false"),
        "a failed search left the earlier query's results to tap, or says \
         nothing was found. {context}"
    );
    assert_eq!(value("missed-nothing"), "true", "{context}");
    assert_eq!(
        value("miss-failed"),
        "false",
        "a failed search after an empty one still says nothing was found. {context}"
    );
    assert_ne!(value("held-rows"), "", "{context}");
    assert_eq!(
        (
            value("rows-tappable").as_str(),
            value("typed-tappable").as_str(),
            value("held-tappable").as_str(),
            value("held-nothing").as_str()
        ),
        ("true", "false", "false", "false"),
        "a result of the query before could be tapped under the new one. {context}"
    );
    assert_ne!(value("rows-before-away"), "", "{context}");
    assert_eq!(value("away"), "true", "the core did not go away. {context}");
    assert_eq!(
        (value("away-rows").as_str(), value("away-count").as_str()),
        ("", "0"),
        "with the core away, the query before left its results under the new one. {context}"
    );
}
