//! Bus name taken only once every path of ours is up, also when share target is built at once:
//! without an incubation controller (tests; app's view has one) Qt builds an asynchronous
//! Loader's item inside window's own creation if its file is compiled already.

mod common;

use common::probe::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Nemo.DBus 2.0
    Item {
        id: probe
        property QtObject pageStack: QtObject {
            property var currentPage: null
            property int depth: 0
            function find(func) { return null }
        }
        // Held, so Qt keeps what it compiled.
        property var compiled: null
        function compile(url) {
            compiled = Qt.createComponent(url)
            return compiled.status === Component.Ready ? 'ok' : compiled.errorString()
        }
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, {})
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            var kids = loader.item.data
            for (var i = 0; i < kids.length; i++) {
                if (kids[i].objectName === 'shareTarget') {
                    return kids[i].status === Loader.Ready ? 'share target up' : 'not yet'
                }
            }
            return 'no share target'
        }
        function claims() { return StubBus.claims.join(';') }
    }
";

#[test]
fn the_bus_name_waits_for_calls_when_the_share_target_is_up_at_once() {
    // `EnterKey` has no stub; see common::qml_tree_without_enter_key.
    let tree = common::qml_tree_without_enter_key();
    let url = |file: &str| format!("file://{}", tree.join(file).display());
    let (share, window) = (url("share/ShareTarget.qml"), url("piirit.qml"));

    let mut probe = Probe::new("qml-bus-name").core().stubs();
    common::register_cover_enum();
    common::register_dbus_enum();
    probe.qml().engine().set_property(
        "rpcServerPath".into(),
        qmetaobject::QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    let mut probe = probe.load(PROBE_QML);
    probe.after(0, move |qml| {
        qml.record("compile", call!(qml, "compile", &share));
        qml.record("load", call!(qml, "load", &window));
        qml.record("claims", call!(qml, "claims"));
    });
    probe.run();

    let context = format!("steps: {:?}", probe.steps());
    assert_eq!(probe.value("compile"), "ok", "{context}");
    assert_eq!(
        probe.value("load"),
        "share target up",
        "the share target was not built with the window, so this run proves nothing. {context}"
    );
    assert_eq!(
        probe.value("claims"),
        "piirit.piirit with /,/call,/share/files,/share/text",
        "the window took its bus name before all its objects were on the bus, or took it twice. \
         {context}"
    );
}
