//! Window lets web apps' live channels rest a minute after Piirit left the screen, not in a call,
//! and joins them again on return. Core's part: `webxdc_realtime.rs`.

mod common;
use common::probe::{call, Probe};
use common::webxdc_app::App;
use qmetaobject::QString;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        id: probe
        property QtObject pageStack: QtObject {
            property var currentPage: null
            property int depth: 0
            property bool busy: false
            function find(func) { return null }
            function push() { return callPage.createObject(probe) }
        }
        Component { id: callPage; Item { } }
        Loader { id: loader }
        WebxdcApp { id: game; account_id: 1; message_id: 1 }
        function load(url) {
            loader.setSource(url, {})
            game.start()
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function url() { return game.url }
        function named(name) {
            var kids = loader.item.data
            for (var i = 0; i < kids.length; i++) {
                if (kids[i].objectName === name) { return kids[i] }
            }
            return null
        }
        function front(yes) { loader.item.appActive = yes; return wait() }
        function wait() { return named('liveRest').running + '|' + named('liveRest').interval }
        function minuteOver() { named('liveRest').triggered(); return wait() }
        function placeCall() { loader.item.placeCall(1, 1, false); return wait() }
        function hangUp() { named('callCenter').decline(); return wait() }
    }
";

#[test]
fn live_channels_rest_while_piirit_is_off_screen() {
    // `EnterKey` has no stub; window reaches pages using it.
    let tree = common::qml_tree_without_enter_key();
    common::register_cover_enum();
    common::register_dbus_enum();
    let probe = Probe::new("live-rest");
    let caches = (probe.temp().join("cache"), probe.temp().join("data"));
    let mut probe = probe
        .env("XDG_CACHE_HOME", caches.0)
        .env("XDG_DATA_HOME", caches.1)
        .core()
        .stubs()
        .start();
    probe.qml().engine().set_property(
        "rpcServerPath".into(),
        QString::from(env!("CARGO_BIN_EXE_fake-core-server")).into(),
    );
    let mut probe = probe.load(PROBE_QML);
    let window = format!("file://{}", tree.join("piirit.qml").display());
    probe.until(1, 20, |qml, _| common::ready(qml.core()));
    probe.after(0, move |qml| {
        qml.record("load", call!(qml, "load", window));
        // Call ends the rest: restart still to come would cut into it.
        call!(qml, "front", false);
        qml.record("away", call!(qml, "minuteOver"));
        call!(qml, "placeCall");
        qml.record("called-away", call!(qml, "hangUp"));
        qml.record("front", call!(qml, "front", true));
    });
    probe.after(0, |qml| {
        qml.record("join", App::open(&call!(qml, "url")).post("join", &[]));
    });
    // Step of its own: join is answered before core is told, away first makes it none.
    probe.after(0, |qml| {
        qml.record("left", call!(qml, "front", false));
        qml.record("in-a-call", call!(qml, "placeCall"));
        qml.record("call-over", call!(qml, "hangUp"));
        qml.record("resting", call!(qml, "minuteOver"));
    });
    probe.after(0, |qml| {
        qml.record("back", call!(qml, "front", true));
    });
    probe.settle(0);
    probe.run();
    for (label, wanted) in [
        ("load", "ok"),
        ("away", "false|60000"),
        ("called-away", "true|60000"),
        ("front", "false|60000"),
        ("join", "204 No Content"),
        ("left", "true|60000"),
        ("in-a-call", "false|60000"),
        ("call-over", "true|60000"),
        ("resting", "false|60000"),
        ("back", "false|60000"),
    ] {
        assert_eq!(probe.value(label), wanted, "{label}: {:?}", probe.steps());
    }
    let mut asked = probe.methods();
    asked.retain(|method| method.contains("realtime") || method.ends_with("_io"));
    assert_eq!(
        asked,
        [
            "send_webxdc_realtime_advertisement",
            "leave_webxdc_realtime",
            "stop_io",
            "start_io",
            "send_webxdc_realtime_advertisement",
        ]
    );
}
