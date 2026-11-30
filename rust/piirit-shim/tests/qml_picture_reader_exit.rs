//! Engine teardown ends Qt's picture reader thread before window's objects go (#239).
//!
//! Reader (engine child) ended in its destructor: posted its thread's last event, then woke the
//! thread. Thread could take event, end, free its dispatcher before wake-up landed: SIGSEGV in
//! `QEventDispatcherGlib::wakeUp`, about 1 in 10,000 runs of a page with pictures. Vendored
//! `QmlEngineHolder` now ends it first (`third_party/qmetaobject.patch`). Race itself needs a
//! held wake-up; asserted here: reader gone by the time window's objects are destroyed.

// Qt harness: `unsafe` `set_var` pre-Qt; pointer into `engine` for the quit step.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

/// Qt names reader thread after class, cut to 15 bytes (Linux `comm`).
const READER: &str = "QQuickPixmapRea";

fn reader_running() -> bool {
    std::fs::read_dir("/proc/self/task")
        .expect("thread list")
        .filter_map(Result::ok)
        .any(|task| {
            std::fs::read_to_string(task.path().join("comm"))
                .is_ok_and(|name| name.trim() == READER)
        })
}

/// Called from QML: once with picture loaded, once from `Component.onDestruction`.
#[derive(QObject, Default)]
struct ThreadProbe {
    base: qt_base_class!(trait QObject),
    seen: Vec<String>,
    look: qt_method!(fn(&mut self, label: QString)),
}

impl ThreadProbe {
    // By value: `qt_method!` dispatch passes `QString` so.
    #[allow(clippy::needless_pass_by_value)]
    fn look(&mut self, label: QString) {
        // `QThread::wait` returns before OS thread exits: give it 2 s to leave `/proc`. Unfixed,
        // reader idles in its loop, never leaves.
        let mut tries = 200;
        while reader_running() && label.to_string() == "teardown" && tries > 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            tries -= 1;
        }
        let state = if reader_running() { "running" } else { "gone" };
        self.seen.push(format!("{label}:{state}"));
    }
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        // Asynchronous: loaded on reader thread, which starts it.
        Image { id: picture; asynchronous: true; source: 'file://__PICTURE__' }
        function status() { return picture.status }
        function look() { probe.look('loaded') }
        Component.onDestruction: probe.look('teardown')
    }
";

#[test]
fn the_picture_reader_has_ended_before_the_window_goes() {
    // SAFETY: single-threaded; set before Qt starts.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }

    let probe = QObjectBox::new(ThreadProbe::default());
    let mut engine = QmlEngine::new();
    engine.set_object_property("probe".into(), probe.pinned());
    let qml = PROBE_QML.replace("__PICTURE__", &common::a_real_picture());
    engine.load_data(QByteArray::from(qml.as_str()));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let mut plan = common::Plan::default();
    // SAFETY: fires only inside `exec()` on this thread; `engine` outlives it.
    plan.until(1, 30, move |last| unsafe {
        let status = QString::from_qvariant((*engine_ptr).invoke_method("status".into(), &[]))
            .map(|value| value.to_string())
            .unwrap_or_default();
        // `Image.Ready` is 1.
        if status != "1" && !last {
            return false;
        }
        (*engine_ptr).invoke_method("look".into(), &[]);
        (*engine_ptr).quit();
        true
    });
    plan.run();
    engine.exec();
    drop(engine);

    assert_eq!(
        probe.pinned().borrow().seen,
        ["loaded:running", "teardown:gone"],
        "picture reader thread still running when window's objects were destroyed: engine teardown \
         ends it later, among engine's children, where its last wake-up can hit a freed dispatcher \
         (or picture never loaded, or onDestruction never ran)"
    );
}
