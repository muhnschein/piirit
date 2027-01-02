//! Window, call over: notification only if app is away and reader doesn't know; "Call again" from
//! it; next call past an ended one's page under others; sound keeps its way out.

#![allow(clippy::expect_used)]

mod common;

use common::http::{api_of, authority_of, post};
use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Nemo.DBus 2.0
    import 'file://__COMPONENTS__'
    Item {
        id: probe
        property var pages: []
        Component {
            id: screen
            Item {
                property bool leaving: false
                property bool spent: false
                property int retired: 0
                function retire() { retired += 1 }
            }
        }
        QtObject {
            id: stack
            property bool busy: false
            function push(url, props) {
                var page = screen.createObject(probe)
                probe.pages.push(page)
                return page
            }
        }
        Loader { id: holder }
        function named(name) {
            for (var i = 0; i < holder.item.data.length; i++) {
                if (holder.item.data[i].objectName === name) { return holder.item.data[i] }
            }
            return null
        }
        function load(url) {
            holder.setSource(url, { stack: stack, away: false })
            return holder.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function choose(on, detail) {
            Settings.notificationsEnabled = on
            Settings.notificationDetail = detail
            return 'ok'
        }
        function away(yes) { holder.item.away = yes; return note() }
        function place(video) { return '' + holder.item.place(1, 1, video) }
        function turnedDown() {
            var call = holder.item.call
            call.handle_event(1, 'CallEnded', JSON.stringify({
                kind: 'CallEnded', msg_id: call.message_id, chat_id: 1
            }))
            return note()
        }
        function film(on) { holder.item.call.set_camera(on); return films() }
        function films() { return holder.item.call.has_video + ' ' + holder.item.call.camera }
        function hangUp() { holder.item.call.hang_up(); return note() }
        function url() { return holder.item.call.url }
        function state() { return holder.item.call.state + ' ' + holder.item.call.has_video }
        function awake() {
            return [named('callKeepAlive').enabled, named('callAudio').talking].join()
        }
        function note() {
            var it = named('overNote')
            return it.isPublished ? it.summary + '/' + it.body : 'none'
        }
        // What the button, or the tap, does on the bus.
        function press(index) {
            var it = named('overNote').remoteActions[index]
            var args = it['arguments']
            StubBus.objects[it.path][it.method](args[0], args[1], args[2], args[3])
            return it.name
        }
        // Covered by a page: on its way off first, as Silica says it.
        function spend() {
            pages[pages.length - 1].leaving = true
            pages[pages.length - 1].spent = true
            return 'ok'
        }
        function someoneElse() {
            holder.item.call.handle_event(1, 'IncomingCall', JSON.stringify({
                kind: 'IncomingCall', msg_id: 9100, chat_id: 2,
                place_call_info: 'v=0', has_video: false
            }))
            return 'ok'
        }
        function shown() {
            return pages.map(function (page) { return page.retired }).join()
        }
    }
";

fn ready(name: &str) -> Probe {
    let components =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../qml/components");
    let qml = PROBE_QML.replace("__COMPONENTS__", &components.display().to_string());
    let mut probe = Probe::new(name).core().start().stubs();
    common::register_dbus_enum();
    probe.until(1, 30, |qml, last| common::ready(qml.core()) || last);
    probe.after(0, move |it| {
        it.load(&qml);
        let center = common::component_url("CallCenter.qml");
        assert_eq!(call!(it, "load", center), "ok");
        call!(it, "choose", true, 0);
    });
    probe
}

/// Call placed already, its offer made: `step` once core has it.
fn once_calling(probe: &mut Probe, step: impl FnOnce(&Qml) + 'static) {
    probe.until(1, 30, |qml, last| {
        let url = call!(qml, "url");
        if url.is_empty() && !last {
            return false;
        }
        post(
            &authority_of(&url),
            &format!("{}/start", api_of(&url)),
            "v=0",
        );
        true
    });
    probe.until(1, 30, |qml, last| {
        call!(qml, "state").starts_with("calling") || last
    });
    probe.after(0, move |qml| {
        assert!(call!(qml, "state").starts_with("calling"));
        step(qml);
    });
}

fn in_call(probe: &mut Probe, step: impl FnOnce(&Qml) + 'static) {
    probe.after(0, |qml| assert_eq!(call!(qml, "place", true), "true"));
    once_calling(probe, step);
}

const DECLINED: &str = "\u{1f4de} Declined call";

#[test]
fn a_call_over_while_the_app_is_away_is_told() {
    let mut probe = ready("call-over-note");
    in_call(&mut probe, |qml| {
        assert_eq!(call!(qml, "awake"), "true,true");
        assert_eq!(call!(qml, "turnedDown"), "none", "reader looks at it");
        assert_eq!(call!(qml, "awake"), "true,true", "sound cut off");
        call!(qml, "away", true);
    });
    probe.after(3, |qml| assert_eq!(call!(qml, "awake"), "false,false"));
    in_call(&mut probe, |qml| {
        assert_eq!(call!(qml, "turnedDown"), format!("chat 1/{DECLINED}"));
        assert_eq!(call!(qml, "press", 1), "callAgain");
    });
    once_calling(&mut probe, |qml| {
        assert_eq!(call!(qml, "state"), "calling true", "camera forgotten");
        assert_eq!(call!(qml, "note"), "none", "told during the next call");
        assert_eq!(call!(qml, "hangUp"), "none", "reader did that");
        // No names.
        call!(qml, "choose", true, 2);
    });
    in_call(&mut probe, |qml| {
        assert_eq!(call!(qml, "turnedDown"), format!("{DECLINED}/"));
        assert_eq!(call!(qml, "away", false), "none", "call screen says it");
        call!(qml, "away", true);
        call!(qml, "choose", false, 0);
    });
    in_call(&mut probe, |qml| {
        assert_eq!(call!(qml, "turnedDown"), "none", "switched off");
        qml.record("done", "yes");
    });
    probe.run();
    assert_eq!(probe.value("done"), "yes");
}

#[test]
fn called_again_from_there_the_camera_is_as_it_was_left() {
    for (name, on) in [("call-over-film", true), ("call-over-dark", false)] {
        let mut probe = ready(name);
        in_call(&mut probe, move |qml| {
            assert_eq!(call!(qml, "film", on), format!("true {on}"));
            call!(qml, "away", true);
            call!(qml, "turnedDown");
            assert_eq!(call!(qml, "press", 1), "callAgain");
            // Window comes forward.
            call!(qml, "away", false);
        });
        once_calling(&mut probe, move |qml| {
            assert_eq!(call!(qml, "films"), format!("true {on}"));
            let dark = call!(qml, "url").contains("noOutgoingVideoInitially");
            assert_eq!(dark, !on, "camera opened with the page");
            qml.record("done", "yes");
        });
        probe.run();
        assert_eq!(probe.value("done"), "yes");
    }
}

#[test]
fn the_next_call_gets_its_own_page_past_an_ended_ones() {
    let mut probe = ready("call-over-pages");
    in_call(&mut probe, |qml| {
        call!(qml, "turnedDown");
        assert_eq!(call!(qml, "shown"), "0");
    });
    // On screen still: takes next call itself.
    in_call(&mut probe, |qml| {
        call!(qml, "turnedDown");
        assert_eq!(call!(qml, "shown"), "0");
        call!(qml, "spend");
    });
    in_call(&mut probe, |qml| {
        assert_eq!(call!(qml, "shown"), "1,0");
        // Someone else rings straight after: why this one broke off is told beside.
        call!(qml, "someoneElse");
        assert_eq!(call!(qml, "turnedDown"), format!("chat 1/{DECLINED}"));
        qml.record("done", "yes");
    });
    probe.run();
    assert_eq!(probe.value("done"), "yes");
}
