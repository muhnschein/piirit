//! Webxdc page's frame scripts, run against stand-ins for Gecko's frame-script globals: WebRTC
//! guard (`qml/webxdc/guard.js`), links out (`links.js`). Proves what each does with what it is
//! handed; that Gecko hands over every window (iframes too) before app code, and every tap, is
//! phone-only.

#![allow(clippy::expect_used)]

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
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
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

const LINKS_QML: &str = r"
    import QtQuick 2.0
    Item {
        function run(source) {
            var heard = null
            var options = null
            var untrusted = false
            var opened = null
            var sent = []
            new Function('addEventListener', 'sendAsyncMessage', 'content', source)(
                function (name, handler, how, all) {
                    if (name === 'click') { heard = handler; options = how; untrusted = all }
                    if (name === 'piirit:open' && how.mozSystemGroup && all) { opened = handler }
                },
                function (name, data) { sent.push(name + ' ' + data.url) },
                { location: { host: 'acc1-msg5.localhost:20001' }, URL: Url })
            if (!heard) { return 'no-handler' }
            // Engine's own, as far as needed here.
            function Url(href, base) {
                var whole = href.trim()
                if (whole.indexOf('//') === 0) { whole = base.split('//')[0] + whole }
                if (whole[0] === '/') { whole = base.split('/').slice(0, 3).join('/') + whole }
                this.href = whole
                this.protocol = whole.split(':')[0].toLowerCase() + ':'
                this.host = whole.indexOf('//') > 0 ? whole.split('/')[2] : ''
                if (whole === 'https://') { throw new Error('no host') }
            }
            function link(href, name, up) {
                return { localName: name || 'a', href: href, flattenedTreeParentNode: up || null,
                         baseURI: 'http://acc1-msg5.localhost:20001/index.html',
                         ownerDocument: { hasValidTransientUserGestureActivation: false } }
            }
            function tap(target, more) {
                var event = { target: target, isTrusted: true, defaultPrevented: false, stopped: false }
                event.preventDefault = function () { event.stopped = true }
                for (var key in more || {}) { event[key] = more[key] }
                sent = []
                heard(event)
                return sent.join(',') + (event.stopped ? '|stopped' : '|left')
            }
            var out = ['system=' + options.mozSystemGroup + ' ' + options.capture + ' ' + untrusted]
            var web = link('https://example.org/a?b#c')
            out.push('web=' + tap(web))
            out.push('area=' + tap(link('http://example.org/', 'area')))
            out.push('mail=' + tap(link('mailto:ada@example.org')))
            out.push('inside=' + tap({ localName: 'b', flattenedTreeParentNode: { localName: 'i', flattenedTreeParentNode: web } }))
            // Shadow root: event names its host, tap was on link within. Engine's parent crosses
            // root and slot.
            out.push('shadow=' + tap({ localName: 'x-app', flattenedTreeParentNode: null },
                                     { composedTarget: { localName: 'b', flattenedTreeParentNode: web } }))
            out.push('empty=' + tap(link('', 'a', link({ baseVal: '' }, 'a', web))))
            var edited = link('https://example.org/')
            edited.isContentEditable = true
            out.push('editing=' + tap(edited))
            out.push('broken=' + tap(link('https://')))
            out.push('own=' + tap(link('http://acc1-msg5.localhost:20001/b.html')))
            out.push('script=' + tap(link('javascript:void(0)')))
            out.push('file=' + tap(link('file:///etc/passwd')))
            // SVG link: `href` is an object.
            out.push('svg=' + tap(link({ baseVal: ' https://example.org/a?b#c' })))
            out.push('svg-short=' + tap(link({ baseVal: '//example.org/' })))
            out.push('svg-own=' + tap(link({ baseVal: '/b.html' })))
            out.push('none=' + tap({ localName: 'p', flattenedTreeParentNode: null }))
            // Script's own click: nobody asked, but engine must not go there either.
            out.push('faked=' + tap(web, { isTrusted: false }))
            web.ownerDocument.hasValidTransientUserGestureActivation = true
            out.push('button=' + tap(web, { isTrusted: false }))
            out.push('taken=' + tap(web, { defaultPrevented: true }))
            function open(url, fresh) {
                sent = []
                opened({ isTrusted: false, detail: url,
                         target: { document: { hasValidTransientUserGestureActivation: fresh } } })
                return sent.join(',')
            }
            out.push('open=' + open('https://example.org/a?b#c', true))
            out.push('open-unasked=' + open('https://example.org/', false))
            out.push('open-odd=' + open('javascript:void(0)', true))
            return out.join(';')
        }
    }
";

#[test]
fn a_tapped_link_out_of_an_app_goes_to_the_page_not_the_engine() {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = std::fs::read_to_string(root.join("qml/webxdc/links.js")).expect("read links.js");
    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(LINKS_QML));
    let said = QString::from_qvariant(
        engine.invoke_method("run".into(), &[QString::from(source.as_str()).into()]),
    )
    .map(|value| value.to_string())
    .unwrap_or_default();
    let told = "piirit:link https://example.org/a?b#c|stopped";
    assert_eq!(
        said.split(';').collect::<Vec<_>>(),
        [
            "system=true true true",
            format!("web={told}").as_str(),
            "area=piirit:link http://example.org/|stopped",
            "mail=piirit:link mailto:ada@example.org|stopped",
            format!("inside={told}").as_str(),
            format!("shadow={told}").as_str(),
            format!("empty={told}").as_str(),
            "editing=|left",
            "broken=|left",
            "own=|left",
            "script=|left",
            "file=|left",
            format!("svg={told}").as_str(),
            "svg-short=piirit:link http://example.org/|stopped",
            "svg-own=|left",
            "none=|left",
            "faked=|stopped",
            format!("button={told}").as_str(),
            "taken=|left",
            "open=piirit:link https://example.org/a?b#c",
            "open-unasked=",
            "open-odd=",
        ]
    );
}
