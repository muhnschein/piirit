//! QR code page: this profile's invite as code on one side of the switch, scanner on the other.
//!
//! Headless against stub Silica and recording double. Invite arrives: code drawn, picture
//! from file. Switch brings scanner up from its own file. Link panel link opens a chat
//! replacing this page above its opener. Nothing pushed: scanner is a side of this page.

// Qt harness: `unsafe` `env::set_var` before Qt starts (`unused_unsafe`: unsafe only from
// edition 2024), `borrow_as_ptr` for engine pointer.
#![allow(
    unsafe_code,
    unused_unsafe,
    clippy::borrow_as_ptr,
    clippy::expect_used,
    // qt_method! params match dispatcher; derive transmutes a QVariant field.
    clippy::needless_pass_by_value,
    clippy::useless_transmute
)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Silica `pageStack`, recorded not performed.
///
/// `camelCase`: Silica's own API.
#[allow(non_snake_case)]
#[derive(QObject, Default)]
struct PageStackProbe {
    base: qt_base_class!(trait QObject),
    /// `replaceAbove:ConversationPage.qml|...`
    log: qt_property!(QString; NOTIFY log_changed),
    log_changed: qt_signal!(),

    push: qt_method!(fn(&mut self, page: QString) -> QVariant),
    replaceAbove:
        qt_method!(fn(&mut self, target: QVariant, page: QString, properties: QVariantMap)),
    previousPage: qt_method!(fn(&mut self, page: QVariant) -> QVariant),
}

#[allow(non_snake_case)]
impl PageStackProbe {
    fn note(&mut self, action: &str, page: &QString) {
        let page = page.to_string();
        let name = page.rsplit('/').next().unwrap_or(&page).to_string();
        let current = self.log.to_string();
        self.log = format!("{current}{action}:{name}|").into();
        self.log_changed();
    }

    fn push(&mut self, page: QString) -> QVariant {
        self.note("push", &page);
        QVariant::default()
    }

    fn replaceAbove(&mut self, _target: QVariant, page: QString, _properties: QVariantMap) {
        self.note("replaceAbove", &page);
    }

    /// Page below, not modelled here. `&mut self` is what `qt_method!` dispatches to.
    #[allow(clippy::unused_self)]
    fn previousPage(&mut self, _page: QVariant) -> QVariant {
        QVariant::default()
    }
}

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader }
        function load(url) {
            // In front, as the app is when the reader is showing a code.
            loader.setSource(url, { accountId: 1, appActive: true })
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
            if (node.contentItem && node.contentItem !== node) {
                return findIn(node.contentItem, name)
            }
            return null
        }
        function get(name, property) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        function pageProperty(property) { return '' + loader.item[property] }
        // The app sent to the background, or the screen turned off, and
        // brought back: Silica leaves the page's status as it was.
        function background(away) { loader.item.appActive = !away; return 'ok' }
        // The profile row's avatar, for whose code this is.
        function profileColor() {
            var row = findIn(loader.item, 'profileRow')
            if (!row) { return 'missing:profileRow' }
            var avatar = findIn(row, 'contactAvatar')
            return avatar ? '' + avatar.ownColor : 'missing:contactAvatar'
        }
        function click(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        function setText(name, value) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.text = value
            return 'ok'
        }
    }
";

const TYPED: &str = "https://i.delta.chat/#FEDCBA9876543210&a=typed%40example.org&n=Typed";

/// What the fake core's `check_qr` calls plain text: no invite.
const REFUSED: &str = "milk, eggs";

const OWN: &str = "https://i.delta.chat/#ABCDEF&a=me%40example.org&n=Me";

#[test]
#[allow(clippy::too_many_lines)]
fn the_page_shows_the_invite_and_follows_one_entered_on_the_scanner_side() {
    let temp = std::env::temp_dir().join(format!("piirit-qr-page-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", &temp);
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let stack_box = QObjectBox::new(PageStackProbe::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.set_object_property("pageStack".into(), stack_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let stack_ptr: *const QObjectBox<PageStackProbe> = std::ptr::addr_of!(stack_box);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! get {
        ($name:expr, $property:expr) => {
            call!("get", QString::from($name), QString::from($property))
        };
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    plan.after(2, move || unsafe {
        record!(
            "load",
            call!("load", QString::from(common::page_url("QrPage.qml")))
        );
    });

    plan.after(2, move || unsafe {
        // Code side up first; invite arrived and drawn.
        record!("mode", call!("pageProperty", QString::from("mode")));
        record!("code-side", get!("codeView", "visible"));
        record!("scan-side", get!("scanArea", "visible"));
        // Whose code: profile, own colour, above it.
        record!("profile-row", get!("profileRow", "visible"));
        record!("profile-color", call!("profileColor"));
        record!("invite", get!("myInviteLabel", "text"));
        record!("code-size", get!("qr", "size"));
        record!("code-shown", get!("inviteQr", "visible"));
        record!("code-image", get!("inviteQr", "source"));
        // Nothing to paste into here: field is the scanner's.
        record!("field-before", get!("linkField", "visible"));
        // Switch: scanner side, from own file.
        record!("switch", call!("click", QString::from("viewOption1")));
        record!("mode-after", call!("pageProperty", QString::from("mode")));
        record!("code-side-after", get!("codeView", "visible"));
        record!("scan-side-after", get!("scanArea", "visible"));
        record!("scanner-loaded", get!("scanLoader", "status"));
        record!("viewfinder", get!("viewfinder", "visible"));
        // Camera runs on this side, not in background.
        record!("scan-camera", get!("camera", "running"));
        record!("away", call!("background", true));
        record!("away-camera", get!("camera", "running"));
        record!("away-grabbing", get!("grabber", "running"));
        record!("back", call!("background", false));
        record!("back-camera", get!("camera", "running"));
        // Link entered under viewfinder, followed.
        record!("panel-before", get!("linkPanel", "visible"));
        record!("button", get!("typeLinkButton", "visible"));
        record!("open", call!("click", QString::from("typeLinkButton")));
        record!("panel-open", get!("linkPanel", "visible"));
        record!("button-after", get!("typeLinkButton", "visible"));
        record!(
            "typed",
            call!("setText", QString::from("linkField"), QString::from(TYPED))
        );
        record!("connect", call!("click", QString::from("followButton")));
        record!("acting", get!("acting", "running"));
    });

    plan.after(3, move || unsafe {
        record!("navigation", (*stack_ptr).pinned().borrow().log.to_string());
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    assert_page(&steps, &common::methods(&journal));
}

/// Refused link (#323): error said, scanner usable again (camera on, panel back with the text),
/// not left on its spinner.
#[test]
#[allow(clippy::too_many_lines)]
fn a_refused_link_leaves_the_scanner_ready_for_another_try() {
    let temp = std::env::temp_dir().join(format!("piirit-qr-refused-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");

    // SAFETY: single-threaded; set before Qt and server start.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("XDG_CACHE_HOME", &temp);
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let stack_box = QObjectBox::new(PageStackProbe::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.set_object_property("pageStack".into(), stack_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let stack_ptr: *const QObjectBox<PageStackProbe> = std::ptr::addr_of!(stack_box);
    let mut steps: Vec<(&str, String)> = Vec::new();
    let steps_ptr: *mut Vec<(&str, String)> = std::ptr::addr_of_mut!(steps);

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! get {
        ($name:expr, $property:expr) => {
            call!("get", QString::from($name), QString::from($property))
        };
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            (*steps_ptr).push(($label, $value))
        };
    }

    let mut plan = common::Plan::default();

    plan.after(2, move || unsafe {
        record!(
            "load",
            call!("load", QString::from(common::page_url("QrPage.qml")))
        );
    });

    plan.after(2, move || unsafe {
        record!("switch", call!("click", QString::from("viewOption1")));
        record!("open", call!("click", QString::from("typeLinkButton")));
        // Not an invite: core's `check_qr` calls it text.
        record!(
            "typed",
            call!(
                "setText",
                QString::from("linkField"),
                QString::from(REFUSED)
            )
        );
        record!("connect", call!("click", QString::from("followButton")));
        record!("acting", get!("acting", "running"));
        record!("camera-acting", get!("camera", "running"));
    });

    // Core's answer: page has its words.
    plan.until(1, 30, move |_| unsafe {
        !call!("pageProperty", QString::from("errorMessage")).is_empty()
    });

    plan.after(1, move || unsafe {
        record!(
            "error",
            call!("pageProperty", QString::from("errorMessage"))
        );
        record!("joining", call!("pageProperty", QString::from("joining")));
        record!("acting-after", get!("acting", "running"));
        record!("camera-after", get!("camera", "running"));
        record!("grabbing-after", get!("grabber", "running"));
        record!("panel-after", get!("linkPanel", "visible"));
        record!("field-after", get!("linkField", "text"));
        // This profile's own invite.
        call!("setText", QString::from("linkField"), QString::from(OWN));
        call!("click", QString::from("followButton"));
    });
    plan.until(1, 30, move |_| unsafe {
        !call!("pageProperty", QString::from("errorMessage")).is_empty()
    });
    plan.after(0, move || unsafe {
        record!("own", call!("pageProperty", QString::from("errorMessage")));
        record!(
            "own-joining",
            call!("pageProperty", QString::from("joining"))
        );
        record!("navigation", (*stack_ptr).pinned().borrow().log.to_string());
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let context = format!("steps: {steps:?}");
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    for label in ["load", "switch", "open", "typed", "connect"] {
        assert_eq!(value(label), "ok", "step {label} failed. {context}");
    }
    assert_eq!(
        [value("acting"), value("camera-acting")],
        ["true", "false"],
        "while the link is checked the scanner is not busy with its camera off. {context}"
    );
    assert!(
        !value("error").is_empty() && value("joining") == "false",
        "the refusal was not said. {context}"
    );
    assert_eq!(
        value("acting-after"),
        "false",
        "the scanner stays on its spinner after the link was refused. {context}"
    );
    assert_eq!(
        [value("camera-after"), value("grabbing-after")],
        ["true", "true"],
        "the camera did not come back after the link was refused. {context}"
    );
    assert_eq!(
        [value("panel-after"), value("field-after")],
        ["true", REFUSED],
        "the refused link is not back in its panel to be corrected. {context}"
    );
    assert_eq!(
        [value("own"), value("own-joining")],
        ["This is your own invite link.", "false"],
        "an own invite was not named as such. {context}"
    );
    assert_eq!(
        value("navigation"),
        "",
        "a refused link moved the page. {context}"
    );
}

/// Code is the invite; switch brings scanner up; link entered there opens a chat over this page.
#[allow(clippy::too_many_lines)]
fn assert_page(steps: &[(&str, String)], calls: &[String]) {
    let context = format!("steps: {steps:?}\ncalls: {calls:?}");
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };

    for label in ["load", "switch", "open", "typed", "connect"] {
        assert_eq!(value(label), "ok", "step {label} failed. {context}");
    }
    assert_eq!(
        value("mode"),
        "0",
        "the page did not open on the code. {context}"
    );
    assert_eq!(
        value("code-side"),
        "true",
        "the code side is not showing at first. {context}"
    );
    assert_eq!(
        value("scan-side"),
        "false",
        "the scanner side is showing beside the code. {context}"
    );
    assert_eq!(
        value("profile-row"),
        "true",
        "the code side does not say whose code it is. {context}"
    );
    assert_eq!(
        value("profile-color"),
        "#00875a",
        "the profile row is not drawn in the colour the core gives the \
         reader's own contact. {context}"
    );
    assert!(
        value("invite").starts_with("https://i.delta.chat/"),
        "the invite never arrived. {context}"
    );
    let size: u32 = value("code-size").parse().unwrap_or(0);
    assert!(
        size >= 21,
        "the invite was not encoded as a code of at least version 1. {context}"
    );
    assert_eq!(
        value("code-shown"),
        "true",
        "the code is not shown once there is one. {context}"
    );
    let image = value("code-image");
    assert!(
        image.starts_with("file://")
            && std::path::Path::new(&image)
                .extension()
                .is_some_and(|ext| ext == "pgm"),
        "the code is not shown from a file the shim wrote: {image:?}. {context}"
    );
    assert_eq!(
        value("field-before"),
        "missing:linkField",
        "the code side has a field to paste a link into; that is the \
         scanner's. {context}"
    );
    assert_eq!(
        value("mode-after"),
        "1",
        "the switch did not switch. {context}"
    );
    assert_eq!(
        value("code-side-after"),
        "false",
        "the code is still showing under the scanner. {context}"
    );
    assert_eq!(
        value("scan-side-after"),
        "true",
        "the scanner side did not come up. {context}"
    );
    // Loader.Ready.
    assert_eq!(
        value("scanner-loaded"),
        "1",
        "the scanner did not load from its own file. {context}"
    );
    assert_eq!(
        value("viewfinder"),
        "true",
        "the scanner side has no viewfinder. {context}"
    );
    assert_eq!(
        value("scan-camera"),
        "true",
        "the camera is not running on the scanner side. {context}"
    );
    assert_eq!(
        [value("away"), value("away-camera"), value("away-grabbing")],
        ["ok", "false", "false"],
        "the camera, or the grabbing of its frames, carried on with the \
         app in the background. {context}"
    );
    assert_eq!(
        [value("back"), value("back-camera")],
        ["ok", "true"],
        "the camera did not come back with the app. {context}"
    );
    assert_eq!(
        value("panel-before"),
        "false",
        "the link panel is up before anyone asked for it. {context}"
    );
    assert_eq!(
        value("button"),
        "true",
        "the way to a typed link is not a button under the viewfinder. {context}"
    );
    assert_eq!(
        value("panel-open"),
        "true",
        "the button did not open the link panel. {context}"
    );
    assert_eq!(
        value("button-after"),
        "false",
        "the button stays up over the panel it opened. {context}"
    );
    assert_eq!(
        value("acting"),
        "true",
        "the scanner does not show that the link is being acted on. {context}"
    );
    assert!(
        calls.iter().any(|name| name == "secure_join"),
        "the entered link was not followed. {context}"
    );
    // Chat replaces this page, above the page below it; nothing pushed: scanner is a side of
    // this page.
    assert_eq!(
        value("navigation"),
        "replaceAbove:ConversationPage.qml|",
        "following the link did not open the chat over this page. {context}"
    );
}
