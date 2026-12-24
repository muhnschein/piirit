//! Group made, but core refused a member or the picture: the chat that opens says which, and says
//! it until tapped away. The page that made the group is gone by then.

// Qt harness: see qml_group_page.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        property string handed: ''
        property QtObject pageStack: QtObject {
            function replaceAbove(target, page, properties) {
                handed = 'opened: ' + properties.madeWithout
            }
            function previousPage(page) { return null }
            function find(matches) { return null }
            function nextPage(page) { return page }
        }
        Loader { id: loader }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node
                   ? findIn(node.contentItem, name) : null
        }
        function make(url) {
            handed = ''
            loader.setSource('', {})
            loader.setSource(url, { accountId: 1, status: PageStatus.Active })
            return 'ok'
        }
        /// Rows in: names known.
        function ready() { return '' + (findIn(loader.item, 'contacts').count > 1) }
        function create(picture) {
            findIn(loader.item, 'nameField').text = 'Hikers'
            loader.item.pendingGroup.add_members([10, 11])
            loader.item.picturePath = picture
            findIn(loader.item, 'createButton').clicked()
            return 'ok'
        }
        function outcome() { return handed }
        function chat(url, words) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: 1, chatId: 2, chatName: 'Hikers',
                                    madeWithout: words })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function said() {
            var banner = findIn(loader.item, 'errorBanner')
            var timer = [].filter.call(banner.data, function (part) {
                return part.interval !== undefined
            })[0]
            return [banner.text, banner.timeout, timer.running].join('/')
        }
        function fail(words) { loader.item.errorMessage = words; return 'ok' }
        function tap() { findIn(loader.item, 'errorBanner').dismissed(); return 'ok' }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn the_chat_of_a_group_made_in_part_says_what_is_missing() {
    let temp = common::temp_tree("new-group-partly");
    let journal = common::fresh_journal(&temp);
    let refuse = temp.join("refuse");
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_FAIL_ONCE", &refuse);
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(common::stubs_dir().to_string_lossy().into_owned().into());
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    let tree = common::qml_tree_without_enter_key();
    core_box
        .pinned()
        .borrow_mut()
        .start(env!("CARGO_BIN_EXE_fake-core-server").into());

    let core_ptr = std::ptr::addr_of!(core_box);
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let call = move |name: &str, args: &[&str]| -> String {
        let args: Vec<QVariant> = args.iter().map(|arg| QString::from(*arg).into()).collect();
        // SAFETY: called only while `engine.exec()` runs below; engine outlives it.
        let result = unsafe { (*engine_ptr).invoke_method(name.into(), &args) };
        QString::from_qvariant(result)
            .unwrap_or_default()
            .to_string()
    };
    let seen = common::Steps::default();
    let mut plan = common::Plan::default();
    // SAFETY: as `call`.
    plan.until(1, 30, move |_| unsafe { common::ready(&*core_ptr) });
    for (label, refused, picture) in [
        ("member", r#""add_contact_to_chat""#, ""),
        ("picture", r#""set_chat_profile_image""#, "/tmp/hikers.png"),
        ("whole", "", "/tmp/hikers.png"),
    ] {
        plan.after(0, move || {
            call("make", &[&common::page_url("NewGroupPage.qml")]);
        });
        plan.until(1, 30, move |_| call("ready", &[]) == "true");
        let refuse = refuse.clone();
        plan.after(0, move || {
            if !refused.is_empty() {
                std::fs::write(&refuse, refused).expect("arm the refusal");
            }
            call("create", &[picture]);
        });
        let at = seen.clone();
        plan.until(1, 30, move |last| {
            let outcome = call("outcome", &[]);
            let done = !outcome.is_empty() || last;
            if done {
                common::record(&at, label, outcome.into());
            }
            done
        });
    }
    let at = seen.clone();
    let chat = common::page_url_in(&tree, "ConversationPage.qml");
    plan.after(1, move || {
        common::record(&at, "chat", call("chat", &[&chat, "Without Ada."]).into());
        common::record(&at, "said", call("said", &[]).into());
        // Later failure on top, for its 8 seconds; then the first again.
        call("fail", &["not sent"]);
        common::record(&at, "failed", call("said", &[]).into());
        call("tap", &[]);
        common::record(&at, "again", call("said", &[]).into());
        call("tap", &[]);
        common::record(&at, "tapped", call("said", &[]).into());
        // SAFETY: as `call`.
        unsafe { (*engine_ptr).quit() };
    });
    plan.run();
    engine.exec();

    let steps = seen.borrow().clone();
    let value = |label: &str| common::value_of(&steps, label).to_string();
    let named = value("member");
    assert!(
        named.starts_with("opened: The group was created without ") && !named.contains("picture"),
        "a refused member is not named in the chat. {steps:?}"
    );
    assert!(
        named.contains("ada") != named.contains("grace"),
        "one of two was refused, not {named:?}. {steps:?}"
    );
    assert_eq!(
        value("picture"),
        "opened: The picture could not be set.",
        "a refused picture goes unsaid, or is blamed on members. {steps:?}"
    );
    assert_eq!(value("whole"), "opened: ", "nothing refused. {steps:?}");
    assert_eq!(value("chat"), "ok", "the chat did not load. {steps:?}");
    assert_eq!(
        [
            value("said"),
            value("failed"),
            value("again"),
            value("tapped")
        ],
        [
            "Without Ada./0/false",
            "not sent/8/true",
            "Without Ada./0/false",
            "/0/false"
        ],
        "what is missing does not stay until tapped away (words/seconds/clock). {steps:?}"
    );
}
