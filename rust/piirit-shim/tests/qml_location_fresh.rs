//! Share location dialog sends the place it checked, or none: one it refused never goes out, nor
//! one gone old (#466). Synthetic places only.

// Qt harness: see qml_pages.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: loader }
        property string sent: ''
        property var source: null
        property var phone: null
        function named(node, name) {
            for (var i = 0; i < node.data.length; i++) {
                if (node.data[i].objectName === name) { return node.data[i] }
                if (node.data[i].place !== undefined) { source = node.data[i] }
            }
            return null
        }
        function load(url) {
            loader.setSource(url, { sharing: true })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.locationPicked.connect(function (latitude, longitude) {
                sent += latitude + ',' + longitude + ' '
            })
            loader.item.sharingPicked.connect(function (seconds) { sent += seconds + 's ' })
            named(loader.item, 'none')
            phone = named(source, 'position')
            return phone ? 'ok' : 'no-source'
        }
        function report(latitude, longitude, age) {
            phone.report(latitude, longitude, 5, age)
            return can()
        }
        function lose() { phone.forget(); return can() }
        // A minute goes by, phone asleep.
        function sleep() { source.place.at -= 60001; return can() }
        function back() { source.appActive = !source.appActive; return can() }
        function choose(what) { loader.item.choose(what); return can() }
        function can() { return '' + loader.item.canAccept }
        function accept() {
            sent = ''
            loader.item.accept()
            return sent
        }
    }
";

#[test]
fn only_a_place_that_is_fresh_now_goes_out() {
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    piirit_shim::register_qml_types();
    let mut engine = QmlEngine::new();
    engine.add_import_path(common::stubs_dir().to_string_lossy().into_owned().into());
    engine.load_data(QByteArray::from(PROBE_QML));
    let mut ask = |name: &str, args: &[QVariant]| -> String {
        let answer = engine.invoke_method(name.into(), args);
        QString::from_qvariant(answer)
            .unwrap_or_default()
            .to_string()
    };
    let word = |value: &str| QVariant::from(QString::from(value));
    let place = |latitude: i32, age: i32| [latitude.into(), 2.into(), age.into()];
    let page = common::page_url("LocationShareDialog.qml");
    assert_eq!(ask("load", &[word(&page)]), "ok");

    ask("choose", &[word("now")]);
    assert_eq!(ask("report", &place(1, 0)), "true");
    assert_eq!(ask("accept", &[]), "1,2 ");
    // Two minutes old, then none at all, just after a good one: that one stands.
    assert_eq!(ask("report", &place(3, 120_000)), "true");
    assert_eq!(ask("accept", &[]), "1,2 ");
    assert_eq!(ask("lose", &[]), "true");
    assert_eq!(ask("accept", &[]), "1,2 ");

    // Too old by now, nothing new from phone: it slept.
    assert_eq!(ask("report", &place(5, 0)), "true");
    ask("sleep", &[]);
    assert_eq!(ask("back", &[]), "false");
    assert_eq!(ask("report", &place(6, 0)), "true");
    ask("sleep", &[]);
    assert_eq!(ask("accept", &[]), "");

    // Stopping needs no place.
    assert_eq!(ask("choose", &[word("stop")]), "true");
    assert_eq!(ask("accept", &[]), "0s ");
}
