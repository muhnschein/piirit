//! Webxdc page: link tapped in app shows its address, with a warning, before browser opens it;
//! app's connections to other phones rest a while after Piirit left the screen. Frame script's
//! part: `webxdc_guard.rs`; core's: `webxdc_realtime.rs`.

mod common;
use common::probe::{call, Probe};
use common::webxdc_app::App;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        id: root
        property var pushed: null
        // Silica's `pageStack`, recorded.
        property QtObject pageStack: QtObject {
            function push(page, properties) {
                root.pushed = { page: '' + page, properties: properties }
                return null
            }
        }
        Loader { id: loader }
        Loader { id: dialog }
        function load(url) {
            loader.setSource(url, { accountId: 1, messageId: 5 })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return node.contentItem && node.contentItem !== node ? findIn(node.contentItem, name) : null
        }
        function view() { return findIn(loader.item, 'webxdcView') }
        function scripts() { return view().frameScripts + view().listeners }
        function tap(url) {
            root.pushed = null
            view().recvAsyncMessage('piirit:link', { url: url })
            return root.pushed ? root.pushed.page.split('/').pop() : 'nothing'
        }
        function asked() { return root.pushed ? root.pushed.page.split('/').pop() : 'nothing' }
        function url() { return findIn(loader.item, 'app').url }
        function away(yes) { loader.item.away = yes }
        function cover(yes) { loader.item.status = yes ? PageStatus.Inactive : PageStatus.Active }
        // Dialog as page asked for it.
        function ask() {
            dialog.setSource(root.pushed.page, root.pushed.properties)
            var warning = findIn(dialog.item, 'openLinkWarning')
            return [findIn(dialog.item, 'openLinkAddress').text, dialog.item.host,
                    warning.visible, warning.text.length > 0].join('|')
        }
        // As a message's link asks.
        function askPlain() {
            dialog.setSource(root.pushed.page, { url: 'https://example.org/' })
            return '' + findIn(dialog.item, 'openLinkWarning').visible
        }
        function block() { view().recvAsyncMessage('piirit:unguarded', {}) }
        function wait() {
            var timer = findIn(loader.item, 'awayWait')
            return timer.running + '|' + timer.interval + '|' + timer.repeat + '|' + loader.item.inFront
        }
        // Minute over, then reader back, gone again for less.
        function rest() {
            var told = []
            var timer = findIn(loader.item, 'awayWait')
            // Real minute must not end in test.
            timer.interval = 3600000
            loader.item.awayChanged.connect(function () { told.push(loader.item.away) })
            timer.triggered()
            loader.item.inFront = true
            told.push(timer.running)
            loader.item.inFront = false
            return told.join('|')
        }
    }
";

/// Realtime methods core was asked.
fn channel_calls(journal: &std::path::Path) -> Vec<String> {
    let mut asked = common::methods(journal);
    asked.retain(|method| method.contains("realtime"));
    asked
}

#[test]
fn a_link_out_of_an_app_is_shown_before_it_opens() {
    let probe = Probe::new("webxdc-links");
    let caches = (probe.temp().join("cache"), probe.temp().join("data"));
    let mut probe = probe
        .env("XDG_CACHE_HOME", caches.0)
        .env("XDG_DATA_HOME", caches.1)
        .core()
        .stubs()
        .start()
        .load(PROBE_QML);
    probe.after(0, |qml| {
        qml.record(
            "load",
            call!(qml, "load", common::page_url("WebxdcPage.qml")),
        );
        qml.record("scripts", call!(qml, "scripts"));
        qml.record("tap", call!(qml, "tap", "https://example.org/a?b"));
        qml.record("ask", call!(qml, "ask"));
        qml.record("ask-plain", call!(qml, "askPlain"));
        call!(qml, "tap", "mailto:ada@example.org");
        qml.record("ask-mail", call!(qml, "ask"));
        // Dialog already over app: second tap adds none.
        call!(qml, "cover", true);
        qml.record("covered", call!(qml, "tap", "https://example.org/"));
        call!(qml, "cover", false);
        // Offscreen Qt is never in front: as Piirit in background.
        qml.record("wait", call!(qml, "wait"));
        qml.record("rest", call!(qml, "rest"));
        // Invite: as from a message, core asked what it is.
        qml.record(
            "invite",
            call!(qml, "tap", "https://i.delta.chat/#AB&i=c&s=d"),
        );
        // Gone before app is served: nobody connects.
        qml.record("early", call!(qml, "url"));
        call!(qml, "away", true);
    });
    // Page's word reaches core.
    let journal = probe.journal().to_owned();
    probe.after(0, |qml| {
        let joined = App::open(&call!(qml, "url")).post("join", &[]);
        qml.record("join", joined);
    });
    probe.after(0, move |qml| {
        qml.record("asleep", channel_calls(&journal).join(" "));
    });
    for away in [false, true, false] {
        probe.after(0, move |qml| {
            call!(qml, "away", away);
        });
    }
    probe.after(0, |qml| {
        qml.record("invite-asked", call!(qml, "asked"));
        call!(qml, "block");
        qml.record("blocked", call!(qml, "tap", "https://example.org/"));
    });
    probe.run();
    let context = format!("steps: {:?}", probe.steps());
    let scripts = probe.value("scripts");
    assert!(
        scripts.contains("webxdc/links.js;") && scripts.contains("piirit:link;"),
        "{context}"
    );
    for (label, wanted) in [
        ("load", "ok"),
        ("tap", "OpenLinkDialog.qml"),
        ("ask", "https://example.org/a?b|example.org|true|true"),
        ("ask-plain", "false"),
        ("ask-mail", "mailto:ada@example.org||false|true"),
        ("covered", "nothing"),
        ("wait", "true|60000|false|false"),
        ("rest", "true|false|false"),
        ("invite", "nothing"),
        ("early", ""),
        ("join", "204 No Content"),
        ("asleep", ""),
        ("invite-asked", "InviteDialog.qml"),
        ("blocked", "nothing"),
    ] {
        assert_eq!(probe.value(label), wanted, "{label}. {context}");
    }
    let (join, leave) = (
        "send_webxdc_realtime_advertisement",
        "leave_webxdc_realtime",
    );
    assert_eq!(
        channel_calls(probe.journal()),
        [join, leave, join],
        "{context}"
    );
}
