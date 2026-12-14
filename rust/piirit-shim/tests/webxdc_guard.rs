//! Webxdc page's WebRTC guard (`qml/webxdc/guard.js`), run against stand-ins for Gecko's
//! frame-script globals. Proves what script does to each window it is handed; that Gecko hands
//! it every window (iframes too) before app code is phone-only.

// Qt harness: see qml_pages.rs.
#![allow(unsafe_code, unused_unsafe, clippy::expect_used)]

use qmetaobject::*;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        function run(source) {
            var handlers = {}
            var sent = []
            var add = function (name, handler, capture) {
                handlers[name] = { handler: handler, capture: capture }
            }
            var send = function (name) { sent.push(name) }
            var asks = {}
            var listen = function (name, handler) { asks[name] = handler }
            new Function('addEventListener', 'sendAsyncMessage', 'addMessageListener', source)(
                add, send, listen)
            // Nothing unasked: engine adds page's listener only after script ran.
            var out = ['loaded=' + sent.join(',')]
            if (!asks['piirit:guard']) { return out.concat(['no-ask']).join(';') }
            asks['piirit:guard']({ data: {} })
            out.push('asked=' + sent.join(','))
            var created = handlers['DOMWindowCreated']
            if (!created) { return out.concat(['no-handler']).join(';') }
            out.push('capture=' + created.capture)
            // Engine's own events with no window (image document, say): no throw.
            created.handler({ target: { defaultView: null } })
            var names = ['RTCPeerConnection', 'webkitRTCPeerConnection',
                         'mozRTCPeerConnection']
            // Top page and an iframe, each a window of its own.
            for (var frame = 0; frame < 2; frame++) {
                var page = {}
                for (var i = 0; i < names.length; i++) {
                    page[names[i]] = function () {}
                }
                created.handler({ target: { defaultView: { wrappedJSObject: page } } })
                for (var j = 0; j < names.length; j++) {
                    var name = names[j]
                    // App wins it back: plain assignment, then redefinition.
                    page[name] = function () {}
                    var redefined = 'refused'
                    try {
                        Object.defineProperty(page, name, { value: function () {} })
                        redefined = 'allowed'
                    } catch (err) {}
                    out.push(frame + ':' + name + '=' + typeof page[name] + '/' + redefined)
                }
            }
            out.push('after-two=' + sent.join(','))
            // Window engine won't let go of it (frozen here): page must hear.
            var stuck = { RTCPeerConnection: function () {} }
            Object.freeze(stuck)
            created.handler({ target: { defaultView: { wrappedJSObject: stuck } } })
            out.push('after-stuck=' + sent.join(','))
            return out.join(';')
        }
    }
";

#[test]
fn every_window_loses_webrtc_for_good_and_the_page_is_told() {
    // SAFETY: single-threaded; set before Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = std::fs::read_to_string(root.join("qml/webxdc/guard.js")).expect("read guard.js");
    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(PROBE_QML));
    let said = QString::from_qvariant(
        engine.invoke_method("run".into(), &[QString::from(source.as_str()).into()]),
    )
    .map(|value| value.to_string())
    .unwrap_or_default();

    assert!(
        said.starts_with("loaded=;asked=piirit:guarded;"),
        "the guard spoke unasked, or did not answer the page's ask: {said}"
    );
    assert!(
        said.contains(";after-two=piirit:guarded;")
            && said.ends_with(";after-stuck=piirit:guarded,piirit:unguarded"),
        "a window that kept WebRTC was not reported, or a guarded one was: \
         {said}"
    );
    for frame in 0..2 {
        for name in [
            "RTCPeerConnection",
            "webkitRTCPeerConnection",
            "mozRTCPeerConnection",
        ] {
            assert!(
                said.contains(&format!("{frame}:{name}=undefined/refused")),
                "window {frame} kept {name}, or the app could put it back: {said}"
            );
        }
    }
}
