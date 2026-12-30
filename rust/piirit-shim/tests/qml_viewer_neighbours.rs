//! Viewer opened on a chat's newest picture reads pictures beside it first, shows a spinner on one
//! not read yet, and stops reading once closed (#573).

// Qt harness: see qml_gallery.rs.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: viewer; width: 540; height: 960 }
        function open(url, newest) {
            viewer.setSource(url, { accountId: 1, chatId: 2, messageId: newest, viewType: 'Image',
                fileUrl: 'file:///tmp/piirit-fake/arrived.jpg', previewWidth: 300, status: 2 })
            return 'ok'
        }
        function slides() {
            var kids = viewer.item.data
            for (var i = 0; i < kids.length; i++) {
                if (kids[i].objectName === 'slides') { return kids[i] }
            }
        }
        /// Whether slide on screen shows its spinner.
        function waits() {
            var kids = slides().currentItem.data
            for (var i = 0; i < kids.length; i++) {
                if (kids[i].objectName === 'slideBusy') { return kids[i].running }
            }
        }
        /// One picture back; file viewer now has to draw.
        function swipe() {
            slides().currentIndex -= 1
            return [viewer.item.shownId, viewer.item.shownFile(), waits()].join(' ')
        }
        /// Oldest picture, read last.
        function leap() {
            slides().currentIndex = 0
            return [viewer.item.shownFile(), waits()].join(' ')
        }
        function close() { viewer.setSource('', {}); return 'closed' }
    }
";

/// `get_messages` calls of more than one id: first and last id of each.
fn pages(journal: &std::path::Path) -> Vec<(u64, u64)> {
    let asked = common::calls(journal)
        .into_iter()
        .filter(|(name, _)| name == "get_messages");
    asked
        .map(|(_, params)| serde_json::from_value(params[1].clone()).expect("ids"))
        .filter(|ids: &Vec<u64>| ids.len() > 1)
        .map(|ids| (ids[0], ids[ids.len() - 1]))
        .collect()
}

/// Chat of 300 pictures (ids 101 to 400), viewer opened on 400; `step` once third page is asked
/// for. Its answer, and pages read in the end.
fn with_viewer(step: &'static str) -> (String, Vec<(u64, u64)>) {
    let temp = common::temp_tree(&format!("viewer-{step}"));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    std::fs::write(temp.join("arrivals"), "quiet\n".repeat(300)).expect("write arrivals");
    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_FAKE_ARRIVALS", temp.join("arrivals"));
        std::env::set_var("PIIRIT_FAKE_PAGE_DELAY_MS", "300");
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
    }
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut plan = common::Plan::default();
    plan.after(1, move || unsafe {
        let page = QString::from(common::page_url("GalleryPage.qml"));
        (*engine_ptr).invoke_method("open".into(), &[page.into(), 400.into()]);
    });
    let asked = journal.clone();
    plan.poll(std::time::Duration::from_millis(20), 1500, move |_| {
        pages(&asked).len() >= 3
    });
    let answer: common::Steps = std::rc::Rc::default();
    let said = answer.clone();
    plan.after_busy(0, move || unsafe {
        let value = (*engine_ptr).invoke_method(step.into(), &[]);
        common::record(
            &said,
            step,
            QString::from_qvariant(value).unwrap_or_default(),
        );
    });
    // Reading that goes on gets to the oldest pictures.
    let asked = journal.clone();
    plan.until(1, 5, move |_| pages(&asked).len() >= 6);
    plan.after(0, move || unsafe { (*engine_ptr).quit() });
    plan.run();
    engine.exec();
    let answer = common::value_of(&answer.borrow(), step).to_string();
    (answer, pages(&journal))
}

#[test]
fn a_swipe_from_the_tapped_picture_finds_the_next_one() {
    let (shown, pages) = with_viewer("swipe");
    assert_eq!(
        shown, "399 file:///tmp/piirit-fake/arrived-399.jpg false",
        "message and file on screen after \
        one swipe from 400, third page being read; pages, in order: {pages:?}"
    );
}

#[test]
fn a_picture_not_read_yet_shows_a_spinner() {
    let (shown, pages) = with_viewer("leap");
    assert_eq!(shown, " true", "{pages:?}");
}

#[test]
fn a_closed_viewer_stops_reading() {
    let (_, pages) = with_viewer("close");
    assert!(
        pages.len() <= 3,
        "closed during page 3, the viewer still read all {}",
        pages.len()
    );
}
