//! `window.webxdc` itself (`webxdc.js`), run against a stand-in for page's window: realtime
//! channel's rules and order of its requests, file import, calls older apps start with. Engine's
//! own picker and sockets are phone-only.

#![allow(clippy::expect_used)]

mod common;
use common::probe::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        id: root
        property string log: ''
        property var page
        property var asked: []
        property var inputs: []
        function note(text) { log += text + ';' }
        function get() { return log }
        function filter() {
            return { extensions: ['.ics', '.txt'], mimeTypes: ['text/calendar'], multiple: true }
        }
        function open(source) {
            var timers = {
                setTimeout: function (then) { note('retry'); root.retry = then },
                location: { host: 'here:1' },
                open: function (url) { note('engine opens ' + url); return 'window' },
                HTMLAnchorElement: function () {},
                CustomEvent: function (name, how) { this.said = name + ' ' + how.detail },
                dispatchEvent: function (event) { note(event.said) }
            }
            var make = function () {
                var request = {
                    open: function (method, path) { request.path = method + ' ' + path },
                    setRequestHeader: function () {},
                    send: function (body) { request.body = body; asked.push(request) },
                    abort: function () {}
                }
                return request
            }
            var document = {
                documentElement: { appendChild: function () {} },
                createElement: function (name) {
                    var input = { name: name, style: {}, files: [], on: {}, there: true }
                    input.addEventListener = function (what, then) { input.on[what] = then }
                    input.remove = function () { input.there = false }
                    input.click = function () { note('picker') }
                    // Link, as engine fills it.
                    Object.defineProperty(input, 'host', { get: function () {
                        return ('' + input.href).split('/')[2]
                    } })
                    inputs.push(input)
                    return input
                }
            }
            timers.HTMLAnchorElement.prototype.click = function () { note('clicked ' + this.href) }
            new Function('window', 'XMLHttpRequest', 'document', source)(timers, make, document)
            page = timers.webxdc
            root.opener = timers.open
            root.linkClick = timers.HTMLAnchorElement.prototype.click
        }
        property var retry: null
        property var opener
        property var linkClick
        function window(url) { return '' + opener(url) }
        function click(url, connected) {
            linkClick.call({ href: url, host: url.split('/')[2], isConnected: connected })
        }
        // Requests open now, and answer to the oldest whose path ends in `which`.
        function pending() {
            return asked.map(function (request) {
                return request.path.split('/').pop()
                       + (request.body instanceof Uint8Array
                          ? ':' + Array.prototype.join.call(request.body, '.') : '')
            }).join(' ')
        }
        function answer(which, status, text) {
            for (var i = 0; i < asked.length; i++) {
                if (asked[i].path.slice(-which.length) === which) {
                    var request = asked.splice(i, 1)[0]
                    request.status = status
                    request.responseText = text
                    request.onload()
                    return 'answered'
                }
            }
            return 'nothing asked ' + which
        }
        function again() { var then = root.retry; root.retry = null; then(); return pending() }
        function thrown(what) {
            try { what() } catch (err) { return 'threw' }
            return 'quiet'
        }
        property var channel
        function realtime() {
            var bytes = new Uint8Array([1, 2])
            channel = page.joinRealtimeChannel()
            channel.setListener(function (data) {
                note('heard ' + (data instanceof Uint8Array) + ' '
                     + Array.prototype.join.call(data, '.'))
                if (data[0] === 66) { throw new Error('app broke') }
            })
            channel.send(bytes)
            // App fills its array anew: what was sent stays.
            bytes[0] = 9
            channel.send(bytes)
            note('twice ' + thrown(page.joinRealtimeChannel))
            note('list ' + thrown(function () { channel.send([1]) }))
            note('big ' + thrown(function () { channel.send(new Uint8Array(6)) }))
            note('most ' + thrown(function () { channel.send(new Uint8Array(5)) }))
            return pending()
        }
        function leave() {
            channel.leave()
            channel.leave()
            note('left ' + thrown(function () { channel.send(new Uint8Array(1)) }))
            page.joinRealtimeChannel()
            return pending()
        }
        // Host slow: 300 sends wait, 320 bytes stay, newest, small ones counted as 1.25; join's
        // place kept.
        function flood(size) {
            channel = channel || page.joinRealtimeChannel()
            for (var i = 0; i < 300; i++) {
                channel.send(new Uint8Array(size === 1 ? [i & 255] : [i >> 8, i & 255]))
            }
            answer('/join', 204, '')
            var first = pending().replace('receive ', '')
            var count = 0
            while (answer('/send', 204, '') === 'answered') { count++ }
            return first + ' ' + count
        }
        function pick(filter) {
            page.importFiles(filter === 'none' ? undefined : filter).then(function (files) {
                note('files ' + files.length + ' ' + (files instanceof Array))
            })
            var input = inputs[inputs.length - 1]
            return [input.name, input.type, input.accept, input.multiple, input.style.display].join('|')
        }
        function picked(how, files) {
            var input = inputs[inputs.length - 1]
            input.files = files > 0 ? { 0: 'a', 1: 'b', length: files } : { length: 0 }
            input.on[how]()
            return '' + input.there
        }
        function older() {
            page.getAllUpdates().then(function (all) { note('all ' + all.length) })
            return page.isAppSender + ' ' + page.isBroadcast
        }
    }
";

/// Bridge as host fills it, for data of at most five bytes.
fn bridge() -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/webxdc.js");
    let mut source = std::fs::read_to_string(path).expect("read webxdc.js");
    for (name, value) in [
        ("__API__", "\"/webxdc-api/t\""),
        ("__SELF_ADDR__", "\"me\""),
        ("__SELF_NAME__", "\"Me\""),
        ("__IS_APP_SENDER__", "true"),
        ("__IS_BROADCAST__", "false"),
        ("__MAX_SIZE__", "1000"),
        ("__MAX_REALTIME__", "5"),
        ("__INTERVAL__", "1000"),
        ("__RETRY__", "300"),
    ] {
        source = source.replace(name, value);
    }
    source
}

#[test]
fn a_realtime_channel_keeps_its_order_and_its_rules() {
    let mut probe = Probe::new("webxdc-bridge-realtime").load(PROBE_QML);
    probe.after(0, |qml| {
        call!(qml, "open", bridge());
        qml.record("joined", call!(qml, "realtime"));
        qml.record("join-done", call!(qml, "answer", "/join", 204, ""));
        qml.record("listening", call!(qml, "pending"));
        // Refused send: next one goes all the same.
        call!(qml, "answer", "/send", 502, "");
        qml.record("second", call!(qml, "pending"));
        // Handler throws on first: second heard, asked again.
        call!(qml, "answer", "/receive", 200, "[[66,1],[7]]");
        qml.record("heard", call!(qml, "pending"));
        call!(qml, "answer", "/receive", 404, "");
        qml.record("after-failure", call!(qml, "again"));
        call!(qml, "answer", "/receive", 200, "not a list");
        qml.record("after-nonsense", call!(qml, "again"));
        qml.record("left", call!(qml, "leave"));
        for _ in 0..2 {
            call!(qml, "answer", "/send", 204, "");
        }
        qml.record("left-in-turn", call!(qml, "pending"));
        call!(qml, "answer", "/leave", 204, "");
        qml.record("joined-again", call!(qml, "pending"));
        qml.record("log", call!(qml, "get"));
    });
    probe.run();
    let context = format!("steps: {:?}", probe.steps());
    for (label, wanted) in [
        ("joined", "join"),
        ("join-done", "answered"),
        ("listening", "receive send:1.2"),
        ("second", "receive send:9.2"),
        ("heard", "send:9.2 receive"),
        ("after-failure", "send:9.2 receive"),
        ("after-nonsense", "send:9.2 receive"),
        ("left", "send:9.2 receive"),
        ("left-in-turn", "receive leave"),
        ("joined-again", "receive join"),
        (
            "log",
            "twice threw;list threw;big threw;most quiet;heard true 66.1;heard true 7;retry;retry;left threw;",
        ),
    ] {
        assert_eq!(probe.value(label), wanted, "{label}. {context}");
    }
}

#[test]
fn a_flood_of_sends_keeps_the_newest() {
    let mut probe = Probe::new("webxdc-bridge-flood").load(PROBE_QML);
    probe.after(0, |qml| {
        call!(qml, "open", bridge());
        qml.record("flood", call!(qml, "flood", 2));
        // All gone: room again. First goes at once, rest waits.
        qml.record("again", call!(qml, "flood", 2));
        qml.record("small", call!(qml, "flood", 1));
    });
    probe.run();
    for (label, wanted) in [
        ("flood", "send:0.140 160"),
        ("again", "send:0.0 161"),
        ("small", "send:0 257"),
    ] {
        assert_eq!(probe.value(label), wanted, "{label}");
    }
}

#[test]
fn files_come_through_the_engines_picker_and_older_apps_start() {
    let mut probe = Probe::new("webxdc-bridge-files").load(PROBE_QML);
    probe.after(0, |qml| {
        call!(qml, "open", bridge());
        qml.record("older", call!(qml, "older"));
        let filter = qml.ask("filter", &[]);
        qml.record("input", call!(qml, "pick", filter));
        qml.record("gone", call!(qml, "picked", "change", 2));
    });
    probe.after(0, |qml| {
        qml.record("bare", call!(qml, "pick", "none"));
        call!(qml, "picked", "cancel", 0);
    });
    probe.after(0, |qml| qml.record("log", call!(qml, "get")));
    probe.run();
    let context = format!("steps: {:?}", probe.steps());
    for (label, wanted) in [
        ("older", "true false"),
        ("input", "input|file|.ics,.txt,text/calendar|true|none"),
        ("gone", "false"),
        ("bare", "input|file||false|none"),
        ("log", "picker;all 0;files 2 true;picker;files 0 true;"),
    ] {
        assert_eq!(probe.value(label), wanted, "{label}. {context}");
    }
}

#[test]
fn a_way_out_by_script_is_told_to_the_page() {
    let mut probe = Probe::new("webxdc-bridge-window").load(PROBE_QML);
    probe.after(0, |qml| {
        call!(qml, "open", bridge());
        qml.record("out", call!(qml, "window", "https://example.org/a"));
        qml.record("own", call!(qml, "window", "http://here:1/b.html"));
        qml.record("script", call!(qml, "window", "javascript:void(0)"));
        call!(qml, "click", "https://example.org/c", false);
        call!(qml, "click", "https://example.org/d", true);
        call!(qml, "click", "blob:http://here:1/e", false);
        qml.record("log", call!(qml, "get"));
    });
    probe.run();
    for (label, wanted) in [
        ("out", "null"),
        ("own", "window"),
        ("script", "window"),
        (
            "log",
            "piirit:open https://example.org/a;engine opens http://here:1/b.html;\
             engine opens javascript:void(0);piirit:open https://example.org/c;\
             clicked https://example.org/d;clicked blob:http://here:1/e;",
        ),
    ] {
        assert_eq!(probe.value(label), wanted, "{label}");
    }
}
