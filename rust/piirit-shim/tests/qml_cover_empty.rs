//! Cover with only self and device chats (chats, not people): empty circles, no pill, not reader's
//! own face drawn again and again.
//! Seeded via fake core, so own binary.

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        function load(url) {
            loader.setSource(url, { width: 240, height: 360 })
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
            return null
        }
        function countIn(node, name) {
            if (!node) { return 0 }
            var total = node.objectName === name && node.visible ? 1 : 0
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                total += countIn(kids[i], name)
            }
            return total
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        function count(name) {
            return '' + countIn(loader.item, name)
        }
        function rows() {
            return '' + findIn(loader.item, 'coverChats').count
        }
        // How many cells hold someone rather than an empty circle.
        function faces() {
            var cells = loader.item.cells
            var total = 0
            for (var i = 0; i < cells.length; i++) {
                if (cells[i].person) { total += 1 }
            }
            return '' + total
        }
    }
";

#[test]
fn a_cover_with_only_oneself_and_the_device_is_a_grid_of_empty_circles() {
    common::register_cover_enum();
    let mut probe = Probe::new("qml-cover-empty")
        .env("PIIRIT_FAKE_ACCOUNTS", "1")
        .env("PIIRIT_FAKE_SELF_TALK", "1")
        .env("PIIRIT_FAKE_DEVICE_TALK", "2")
        .core()
        .stubs()
        .load(PROBE_QML)
        .start();

    probe.after(1, move |qml| {
        let url = format!(
            "file://{}",
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../qml/cover/CoverPage.qml")
                .display()
        );
        qml.record("load", call!(qml, "load", url));
    });

    probe.after(3, move |qml| {
        qml.record("rows", call!(qml, "rows"));
        qml.record("grid", call!(qml, "count", "gridCell"));
        qml.record("faces", call!(qml, "faces"));
        qml.record("pill-shown", call!(qml, "get", "unreadPill", "visible"));
    });

    probe.run();

    let value = |label: &str| probe.value(label);
    let context = format!("steps: {:?}", probe.steps());

    assert_eq!(value("load"), "ok", "the cover did not load. {context}");
    assert_eq!(
        value("rows"),
        "2",
        "the two chats did not load, so this proves nothing. {context}"
    );
    let grid: u32 = value("grid").parse().unwrap_or(0);
    assert!(
        grid >= 7,
        "the grid of empty circles is not drawn with nobody there. {context}"
    );
    assert_eq!(
        value("faces"),
        "0",
        "a face is drawn from chats that are nobody. {context}"
    );
    assert_eq!(
        value("pill-shown"),
        "false",
        "the pill is drawn with nobody there and nothing new. {context}"
    );
}
