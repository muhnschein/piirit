//! `NotificationHints.set` reaches `Notification::setHintValue` of phone's library by symbol, on
//! a real `Notification` only.
//!
//! Stand-in library built here, preloaded into a child, as phone's QML plugin brings its own.
//! Real library's symbol, what home screen makes of the hint: phone only.

#![allow(unsafe_code, unused_unsafe, clippy::expect_used)]

use std::process::Command;

use qmetaobject::*;

mod common;

/// Set in child: runs QML, prints nothing.
const CHILD: &str = "PIIRIT_TEST_NOTIFICATION_HINTS_CHILD";

const STAND_IN: &str = r#"
    #include <QtCore/QObject>
    #include <QtCore/QString>
    #include <QtCore/QVariant>
    #include <cstdio>

    class Notification { public: void setHintValue(const QString &hint, const QVariant &value); };
    void Notification::setHintValue(const QString &hint, const QVariant &value)
    {
        QObject *object = reinterpret_cast<QObject *>(this);
        std::fprintf(stderr, "stand-in: %s %s=%s\n", qPrintable(object->objectName()),
                     qPrintable(hint), qPrintable(value.toString()));
    }
"#;

/// Class name is what counts.
#[derive(Default, QObject)]
struct Notification {
    base: qt_base_class!(trait QObject),
}

/// Run by the test below only.
#[test]
#[ignore = "child of the other test"]
fn child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    // SAFETY: single-threaded; set pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }
    piirit_shim::register_qml_types();
    let uri = std::ffi::CStr::from_bytes_with_nul(b"Test\0").expect("uri");
    let name = std::ffi::CStr::from_bytes_with_nul(b"Notification\0").expect("name");
    qml_register_type::<Notification>(uri, 1, 0, name);
    let mut engine = QmlEngine::new();
    engine.load_data(QByteArray::from(
        r"
        import QtQuick 2.0
        import Piirit 1.0
        import Test 1.0
        Item {
            NotificationHints { id: hints }
            Notification { id: note; objectName: 'note' }
            Item { id: other; objectName: 'other' }
            function run() {
                hints.set(note, 'x-nemo-feedback', 'chat')
                hints.set(note, 'x-nemo-feedback', '')
                hints.set(other, 'x-nemo-feedback', 'chat')
                hints.set(null, 'x-nemo-feedback', 'chat')
            }
        }
    ",
    ));
    engine.invoke_method("run".into(), &[]);
}

fn run_child(preload: Option<&std::path::Path>) -> String {
    let mut child = Command::new(std::env::current_exe().expect("test binary"));
    child
        .args(["child", "--exact", "--ignored", "--nocapture"])
        .env(CHILD, "1");
    if let Some(library) = preload {
        child.env("LD_PRELOAD", library);
    }
    let output = child.output().expect("child would not run");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "child failed: {stderr}");
    stderr
}

#[test]
fn a_hint_reaches_the_phones_notification_library() {
    let scratch = common::temp_tree("notification-hints");
    std::fs::create_dir_all(&*scratch).expect("scratch dir");
    let library = scratch.join("libnemonotifications-qt5.so.1");
    let source = scratch.join("stand-in.cpp");
    std::fs::write(&source, STAND_IN).expect("stand-in source");
    let headers = env!("PIIRIT_QT_INCLUDE_PATH");
    let mut compile = Command::new("c++");
    compile
        .args(["-shared", "-fPIC", "-std=c++11", "-o"])
        .arg(&library)
        .arg(&source)
        .arg("-Wl,-soname,libnemonotifications-qt5.so.1")
        .arg(format!("-I{headers}"))
        .arg(format!("-I{headers}/QtCore"));
    let libs = env!("PIIRIT_QT_LIBRARY_PATH");
    if !libs.is_empty() {
        compile.arg(format!("-L{libs}"));
    }
    let output = compile
        .arg("-lQt5Core")
        .output()
        .expect("C++ compiler (shim's build needs one)");
    assert!(
        output.status.success(),
        "stand-in did not build: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let said = run_child(Some(&library));
    let calls: Vec<&str> = said
        .lines()
        .filter(|line| line.starts_with("stand-in: "))
        .collect();
    assert_eq!(
        calls,
        [
            "stand-in: note x-nemo-feedback=chat",
            "stand-in: note x-nemo-feedback="
        ],
        "{said}"
    );

    let said = run_child(None);
    assert!(
        said.contains("piirit: notification hints: "),
        "a phone without the library is not told of: {said}"
    );
}
