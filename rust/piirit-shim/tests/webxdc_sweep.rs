//! Deleted apps' storage sweep (`qml/webxdc/sweep.js`), run against stand-ins for Gecko's
//! frame-script globals. Proves what script asks of engine and reports back; that Gecko's
//! clear-data service reaches a frame script and empties the app's storage is phone-only.

// Qt harness: see qml_pages.rs.
#![allow(unsafe_code, unused_unsafe, clippy::expect_used)]

use qmetaobject::*;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        function run(source) {
            var handlers = {}
            var sent = []
            var asked = []
            var add = function (name, handler) { handlers[name] = handler }
            var send = function (name, data) { sent.push(name + ' ' + JSON.stringify(data)) }
            var components = { interfaces: { nsIClearDataService: {
                CLEAR_ALL: 0xFFFFFFFF, CLEAR_COOKIES: 1, CLEAR_DOM_QUOTA: 128,
                CLEAR_NETWORK_CACHE: 2, CLEAR_PERMISSIONS: 16384 } } }
            var services = { clearData: { deleteDataFromHost: function (host, user, flags, done) {
                asked.push(host + '/' + user + '/' + flags)
                if (host === 'acc9-msg9.localhost') { throw new Error('engine said no') }
                done.onDataDeleted(host === 'acc2-msg3.localhost' ? 8 : 0)
            } } }
            new Function('addMessageListener', 'sendAsyncMessage', 'Components', 'Services',
                         source)(add, send, components, services)
            var clear = handlers['piirit:clear']
            if (!clear) { return 'no-handler' }
            clear({ data: null })
            clear({ data: { hosts: ['acc1-msg5.localhost', 'acc2-msg3.localhost',
                                    'acc9-msg9.localhost'] } })
            return 'asked=' + asked.join(',') + '|sent=' + sent.join(',')
        }
    }
";

#[test]
fn each_deleted_apps_host_is_cleared_whole_and_reported_with_how_it_went() {
    // SAFETY: single-threaded; set before Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = std::fs::read_to_string(root.join("qml/webxdc/sweep.js")).expect("read sweep.js");
    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(PROBE_QML));
    let said = QString::from_qvariant(
        engine.invoke_method("run".into(), &[QString::from(source.as_str()).into()]),
    )
    .map(|value| value.to_string())
    .unwrap_or_default();

    assert!(
        said.starts_with(
            "asked=acc1-msg5.localhost/false/16515,acc2-msg3.localhost/false/16515,\
             acc9-msg9.localhost/false/16515|"
        ),
        "the engine was not asked to clear each host of its cookies, storage, cache and permissions only: {said}"
    );
    assert!(
        said.contains(r#"piirit:cleared {"host":"acc1-msg5.localhost","failed":0}"#)
            && said.contains(r#"piirit:cleared {"host":"acc2-msg3.localhost","failed":8}"#)
            && said.contains(r#""host":"acc9-msg9.localhost","failed":-1"#),
        "the page was not told per host whether its storage went: {said}"
    );
}
