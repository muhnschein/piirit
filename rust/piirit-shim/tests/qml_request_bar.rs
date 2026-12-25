//! Contact request's bar, in the message field's place: says why, offers turn-down and Accept.
//!
//! One-to-one turns down with Block (sender named), group with Delete. Bar only reports taps;
//! page acts (`chat_contact_request.rs` covers model side). Hidden bar takes no room.

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        property string heard: ''
        function load(url) {
            loader.setSource(url, { width: 540, chatName: 'Mira Kallio', shown: true })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.acceptClicked.connect(function () { heard += 'accept;' })
            loader.item.declineClicked.connect(function () { heard += 'decline;' })
            return 'ok'
        }
        function set(property, value) {
            loader.item[property] = value
            return 'ok'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        function own(property) { return '' + loader.item[property] }
        function tap(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        function heardSoFar() { return heard }
    }
";

#[test]
fn a_request_bar_names_who_wrote_and_offers_the_right_turn_down() {
    let mut probe = Probe::new("request-bar").stubs().load(PROBE_QML);

    probe.after(1, move |qml| {
        qml.record(
            "load",
            call!(qml, "load", common::component_url("RequestBar.qml")),
        );
    });

    probe.after(1, move |qml| {
        qml.record("single-text", call!(qml, "get", "requestText", "text"));
        qml.record("single-decline", call!(qml, "get", "declineButton", "text"));
        qml.record("accept", call!(qml, "get", "acceptButton", "text"));
        qml.record("height", call!(qml, "own", "height"));
        qml.record("tap-decline", call!(qml, "tap", "declineButton"));
        qml.record("tap-accept", call!(qml, "tap", "acceptButton"));
        call!(qml, "set", "isGroup", true);
    });

    probe.after(1, move |qml| {
        qml.record("group-text", call!(qml, "get", "requestText", "text"));
        qml.record("group-decline", call!(qml, "get", "declineButton", "text"));
        qml.record("heard", call!(qml, "heardSoFar"));
        call!(qml, "set", "shown", false);
    });

    probe.after(1, move |qml| {
        qml.record("hidden-height", call!(qml, "own", "height"));
        qml.record("hidden", call!(qml, "own", "visible"));
    });

    probe.run();

    assert_outcome(&probe);
}

/// What the bar says and reports.
fn assert_outcome(probe: &Probe) {
    let value = |label: &str| probe.value(label);
    let context = format!("steps: {:?}", probe.steps());

    assert_eq!(value("load"), "ok", "the bar did not load. {context}");
    assert!(
        value("single-text").starts_with("Mira Kallio isn't in your contacts"),
        "a one-to-one request does not say who wrote. {context}"
    );
    assert!(
        value("single-text").contains("won't be told that you've read"),
        "the bar does not say reading sends no read receipt. {context}"
    );
    assert_eq!(
        value("single-decline"),
        "Block",
        "a one-to-one request is not turned down by blocking. {context}"
    );
    assert_eq!(value("accept"), "Accept", "no way to accept. {context}");
    assert!(
        value("height").parse::<f64>().unwrap_or_default() > 0.0,
        "the shown bar takes no room. {context}"
    );
    assert_eq!(
        value("group-decline"),
        "Delete",
        "a group request offers blocking a whole group. {context}"
    );
    assert!(
        value("group-text").contains("added you to this group"),
        "a group request does not say the reader was added. {context}"
    );
    assert_eq!(
        value("heard"),
        "decline;accept;",
        "the bar's buttons do not report their taps. {context}"
    );
    assert_eq!(
        value("hidden"),
        "false",
        "the bar stays up once the request is answered. {context}"
    );
    assert_eq!(
        value("hidden-height"),
        "0",
        "the hidden bar still pushes the message field up. {context}"
    );
}
