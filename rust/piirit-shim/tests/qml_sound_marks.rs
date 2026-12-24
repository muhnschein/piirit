//! What the phone knows of a sound reaches app's rows: window's player has it, a deleted message
//! ends its sound, Audio page marks received voice messages not played yet.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        id: appWindow
        width: 540; height: 960
        property QtObject transcriber: null
        property QtObject sounds: player.item
        property string asked: ''
        QtObject {
            id: facts
            signal known(int account_id, int message_id, string bars, int duration_ms, bool heard)
            signal gone(int account_id, int message_id)
            function look(accountId, messageId, path, sent) {
                asked += accountId + '/' + messageId + ' ' + (sent > 1000000000) + ';'
                known(accountId, messageId, 'o', 7000, false)
            }
            function mark_heard(accountId, messageId) {}
        }
        Loader { id: player }
        Loader { id: loader; width: 540; height: 960 }
        function run(script) { return '' + eval(script) }
        function find(node, name) {
            if (!node || node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = find(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node ? find(node.contentItem, name) : null
        }
    }
";

/// Runs `first`, then each script till it answers its text; what they last said.
fn answers(
    first: String,
    server: &str,
    temp: &std::path::Path,
    wanted: &[(&'static str, &'static str)],
) -> Vec<String> {
    std::fs::create_dir_all(temp.join("accounts")).expect("create accounts dir");
    // SAFETY: single-threaded; set before Qt starts and before server inherits env.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", common::fresh_journal(temp));
        std::env::set_var("PIIRIT_FAKE_MEDIA", "1");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();
    common::register_dbus_enum();
    let core = QObjectBox::new(DeltaChatCore::default());
    let stack = QObjectBox::new(StackProbe::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(&*common::stubs_dir().to_string_lossy()));
    engine.set_object_property("core".into(), core.pinned());
    engine.set_object_property("pageStack".into(), stack.pinned());
    engine.set_property(
        "rpcServerPath".into(),
        QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    engine.load_data(QByteArray::from(PROBE_QML));
    if !server.is_empty() {
        core.pinned().borrow_mut().start(QString::from(server));
    }
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    // SAFETY: runs inside `exec()`; `engine` outlives it.
    let run = move |script: &str| unsafe {
        let answer = (*engine_ptr).invoke_method("run".into(), &[QString::from(script).into()]);
        QString::from_qvariant(answer)
            .unwrap_or_default()
            .to_string()
    };
    let said: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
    let mut plan = common::Plan::default();
    plan.after(1, move || {
        run(&first);
    });
    for (script, wanted) in wanted.iter().copied() {
        let said = said.clone();
        plan.poll(std::time::Duration::from_millis(100), 200, move |last| {
            let now = run(script);
            let done = now == wanted;
            if done || last {
                said.borrow_mut().push(now);
            }
            done
        });
    }
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    let said = said.borrow().clone();
    said
}

/// Silica's `pageStack`; see `network_hint.rs`. Never navigated.
#[derive(QObject, Default)]
struct StackProbe {
    base: qt_base_class!(trait QObject),
}

#[test]
fn a_voice_message_not_played_yet_is_marked_on_the_audio_page() {
    let temp = common::temp_tree("sound-marks-page");
    let page = common::page_url("ChatMediaPage.qml");
    let player = common::component_url("SoundPlayer.qml");
    let first = format!(
        "player.setSource('{player}', {{ facts: facts }});
         loader.setSource('{page}', {{ accountId: 1, chatId: 2, kind: 'audio' }})"
    );
    let wanted = [(
        "var dot = find(loader.item, 'unheardDot'); (dot ? dot.visible : 'no row') + ' ' + asked",
        "true 1/13 true;",
    )];
    let said = answers(
        first,
        env!("CARGO_BIN_EXE_fake-core-server"),
        &temp,
        &wanted,
    );
    assert_eq!(said, [wanted[0].1]);
}

#[test]
fn the_window_gives_its_player_what_the_phone_knows() {
    let temp = common::temp_tree("sound-marks-window");
    let tree = common::qml_tree_without_enter_key();
    let window = format!("file://{}", tree.join("piirit.qml").display());
    let wanted = [
        ("!!loader.item && loader.item.sounds.facts !== null", "true"),
        // Deleted by its sender: core says so, sound ends.
        (
            "loader.item.sounds.toggle(1, 13, 'file:///nowhere/13.aac', null);
             core.core_event(1, 'MsgDeleted', '{\"chatId\": 2, \"msgId\": 14}');
             loader.item.sounds.key",
            "1/13/file:///nowhere/13.aac",
        ),
        (
            "core.core_event(1, 'MsgDeleted', '{\"chatId\": 2, \"msgId\": 13}');
             loader.item.sounds.key",
            "",
        ),
    ];
    let said = answers(format!("loader.setSource('{window}')"), "", &temp, &wanted);
    assert_eq!(said, wanted.map(|(_, answer)| answer));
}
