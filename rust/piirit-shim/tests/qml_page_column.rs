//! Page keeps its place under another page (#113): Silica hides it, value buttons lose their
//! height, column shrinks and flickable would go to the top. Height told to it stays.

#![allow(clippy::expect_used)]

use qmetaobject::*;

mod common;

// Positioner lays out only in a window: test sets column's height itself.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        id: probe
        Item {
            id: container
            visible: false
            Flickable {
                id: flick
                width: 100
                height: 400
                contentHeight: loader.item ? loader.item.pageHeight : 0
                Loader { id: loader }
            }
        }
        function load(url) {
            loader.setSource(url)
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function rows(height) { loader.item.height = height; return at() }
        function show(on) { container.visible = on; return at() }
        function scroll(y) { flick.contentY = y; return at() }
        function at() { return flick.contentHeight + '@' + flick.contentY }
    }
";

#[test]
fn a_covered_page_keeps_its_height_and_place() {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_handle = engine.handle();
    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();
    let mut plan = common::Plan::default();
    plan.after(0, move || {
        let page = QString::from(common::component_url("PageColumn.qml"));
        steps_handle.push(("load", call!("load", page)));
        steps_handle.push(("filled before shown", call!("rows", 1000)));
        steps_handle.push(("shown", call!("show", true)));
        steps_handle.push(("rows added", call!("rows", 1200)));
        steps_handle.push(("scrolled", call!("scroll", 700)));
        call!("show", false);
        steps_handle.push(("covered", call!("rows", 300)));
        // Dark screen lays nothing out: rows still without height.
        steps_handle.push(("shown, not laid out", call!("show", true)));
        steps_handle.push(("back", call!("rows", 1200)));
        // Row gone meanwhile.
        call!("show", false);
        call!("rows", 300);
        call!("show", true);
        steps_handle.push(("shorter meanwhile", call!("rows", 900)));
        engine_handle.quit();
    });
    plan.run();
    engine.exec();
    let steps = steps.take();

    let seen: Vec<(&str, &str)> = steps
        .iter()
        .map(|(at, value)| (*at, value.as_str()))
        .collect();
    let expected = [
        ("load", "ok"),
        ("filled before shown", "1000@0"),
        ("shown", "1000@0"),
        ("rows added", "1200@0"),
        ("scrolled", "1200@700"),
        ("covered", "1200@700"),
        ("shown, not laid out", "1200@700"),
        ("back", "1200@700"),
        ("shorter meanwhile", "900@500"),
    ];
    assert_eq!(seen, expected);
}
