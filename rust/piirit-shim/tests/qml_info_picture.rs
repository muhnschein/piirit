//! Tap on contact/group picture opens it larger. Ada has picture
//! (`PIIRIT_FAKE_CONTACT_PICTURE`): opens on that file. Group has none: tap opens
//! nothing until Edit group's pull-down sets one; removing it there waits out a countdown.

// Qt harness: see qml_chat_list.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

/// Ada's picture: space and `#` in name, kept only by per-segment encoding.
const ADA_PICTURE: &str = "ada #1.png";
const ADA_URL: &str = "ada%20%231.png";
const GROUP_PICTURE: &str = "hikers.png";
/// Drawable, but no picture anyone has of themselves.
const DRAWING: &str = "drawing";

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        Loader { id: loader }
        Loader { id: editLoader }
        // Silica's `pageStack`, recorded rather than performed: which page
        // each tap opens, and on which file. The pages find it by id, up
        // the loader's context.
        QtObject {
            id: pageStack
            /// `push:PicturePage.qml=file:///...|push:AttachPhotoPage.qml=|`
            property string log: ''
            function push(page, properties) {
                var name = String(page).split('/').pop()
                var file = properties && properties.fileUrl ? String(properties.fileUrl) : ''
                log += 'push:' + name + '=' + file + '|'
                return null
            }
        }
        function load(url, chatId) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: 1, chatId: chatId, chatName: 'from the list' })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        // `data` rather than `children`: the model is a plain QObject, so
        // it is not among an Item's visual children at all.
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
        function click(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        // A tap on a MouseArea: its clicked() carries the event, and QML
        // refuses to emit it without one. The signal itself, whether or
        // not the area is enabled: a tap that reaches the page anyway
        // must still open nothing when there is nothing to show.
        function tap(name) {
            var item = findIn(loader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked(null)
            return 'ok'
        }
        // Edit group page, as the group page's pulley opens it: on the page's own chat.
        function loadEdit(url) {
            editLoader.setSource('', {})
            editLoader.setSource(url, { chat: findIn(loader.item, 'chat') })
            return editLoader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function editGet(name, property) {
            var item = findIn(editLoader.item, name)
            if (!item) { return 'missing:' + name }
            return '' + item[property]
        }
        function editClick(name) {
            var item = findIn(editLoader.item, name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        // What the page stack has been asked for since the last look.
        function pushed() {
            var log = pageStack.log
            pageStack.log = ''
            return log
        }
        // What the gallery hands back once a picture is picked.
        function pick(path) {
            var chat = findIn(loader.item, 'chat')
            if (!chat) { return 'missing:chat' }
            chat.set_picture(path)
            return 'ok'
        }
    }
";

#[test]
#[allow(clippy::too_many_lines)]
fn a_tap_on_the_picture_shows_it_larger() {
    let temp = std::env::temp_dir().join(format!("piirit-info-picture-{}", std::process::id()));
    let journal = common::fresh_journal(&temp);
    std::fs::create_dir_all(temp.join("accounts")).expect("create temp dirs");
    let blob = |name: &str| temp.join(name).display().to_string();
    for name in [ADA_PICTURE, GROUP_PICTURE] {
        std::fs::copy(common::a_real_picture(), blob(name)).expect("put a picture there");
    }
    std::fs::write(
        blob(DRAWING),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"9\" height=\"9\"/>",
    )
    .expect("write a drawing");
    let (group_picture, drawing) = (blob(GROUP_PICTURE), blob(DRAWING));

    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
        std::env::set_var("PIIRIT_FAKE_JOURNAL", &journal);
        std::env::set_var("PIIRIT_ACCOUNTS_DIR", temp.join("accounts"));
        std::env::set_var("PIIRIT_FAKE_CONTACT_PICTURE", blob(ADA_PICTURE));
    }

    piirit_shim::register_qml_types();

    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    piirit_shim::install_pictures(&engine);
    engine.load_data(QByteArray::from(PROBE_QML));

    core_box
        .pinned()
        .borrow_mut()
        .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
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

    // Ada: chat 1, one member with picture.
    plan.after(1, move || unsafe {
        record!(
            "load-contact",
            call!(
                "load",
                QString::from(common::page_url("ContactPage.qml")),
                1
            )
        );
    });

    // Tap waits for the picture, loaded off main thread.
    plan.until(1, 30, move |last| unsafe {
        if get!("identityAvatar", "showsPicture") != "true" && !last {
            return false;
        }
        record!("contact-picture", get!("identityAvatar", "picturePath"));
        record!("contact-tappable", get!("pictureTap", "enabled"));
        record!("contact-tap", call!("tap", QString::from("pictureTap")));
        record!("contact-opened", call!("pushed"));
        // Group: chat 2, no picture yet.
        record!(
            "load-group",
            call!("load", QString::from(common::page_url("GroupPage.qml")), 2)
        );
        true
    });

    plan.after(2, move || unsafe {
        record!("group-loaded", get!("chat", "loaded"));
        record!("group-badge", get!("editBadge", "visible"));
        record!("group-tappable", get!("pictureTap", "enabled"));
        record!("group-tap", call!("tap", QString::from("pictureTap")));
        record!("group-opened-bare", call!("pushed"));
        // Picture change in Edit group's pull-down, opens gallery.
        record!(
            "load-edit",
            call!(
                "loadEdit",
                QString::from(common::page_url("EditGroupPage.qml"))
            )
        );
        record!(
            "change-offered",
            call!(
                "editGet",
                QString::from("changePicture"),
                QString::from("visible")
            )
        );
        record!(
            "remove-before",
            call!(
                "editGet",
                QString::from("removePicture"),
                QString::from("visible")
            )
        );
        record!("change", call!("editClick", QString::from("changePicture")));
        record!("change-opened", call!("pushed"));
        record!("drawing", call!("pick", QString::from(drawing.clone())));
    });

    // Tried and not drawn, rather than not there yet.
    plan.until(1, 30, move |last| unsafe {
        let given_up = get!("identityAvatar", "picturePath").ends_with(DRAWING)
            && get!("avatarImage", "status") == "3";
        if !given_up && !last {
            return false;
        }
        record!("drawing-given-up", given_up.to_string());
        record!("drawing-there", get!("identityAvatar", "picturePath"));
        record!("drawing-tappable", get!("pictureTap", "enabled"));
        record!("pick", call!("pick", QString::from(group_picture.clone())));
        true
    });

    plan.until(1, 30, move |last| unsafe {
        if get!("identityAvatar", "showsPicture") != "true" && !last {
            return false;
        }
        record!("group-picture", get!("identityAvatar", "picturePath"));
        record!("group-tappable-now", get!("pictureTap", "enabled"));
        record!("group-tap-now", call!("tap", QString::from("pictureTap")));
        record!("group-opened", call!("pushed"));
        record!(
            "remove-offered",
            call!(
                "editGet",
                QString::from("removePicture"),
                QString::from("visible")
            )
        );
        record!("remove", call!("editClick", QString::from("removePicture")));
        record!(
            "counting",
            call!(
                "editGet",
                QString::from("pictureRemorse"),
                QString::from("active")
            )
        );
        true
    });

    // Countdown (stub: 50 ms), then core clears it.
    plan.after(2, move || unsafe {
        record!("group-picture-gone", get!("identityAvatar", "picturePath"));
        // One-to-one chat has nothing to change.
        record!(
            "load-single",
            call!("load", QString::from(common::page_url("GroupPage.qml")), 1)
        );
    });

    plan.after(2, move || unsafe {
        record!("single-loaded", get!("chat", "loaded"));
        record!(
            "load-edit-single",
            call!(
                "loadEdit",
                QString::from(common::page_url("EditGroupPage.qml"))
            )
        );
        record!(
            "single-change",
            call!(
                "editGet",
                QString::from("pictureMenu"),
                QString::from("visible")
            )
        );
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    assert_taps(&steps, &temp);
}

#[allow(clippy::too_many_lines)]
fn assert_taps(steps: &[(&str, String)], temp: &std::path::Path) {
    let context = format!("steps: {steps:?}");
    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };

    for label in [
        "load-contact",
        "contact-tap",
        "load-group",
        "group-tap",
        "load-edit",
        "change",
        "pick",
        "group-tap-now",
        "remove",
        "load-single",
        "load-edit-single",
    ] {
        assert_eq!(value(label), "ok", "step {label} failed. {context}");
    }

    // Ada's picture: shown, tappable, opened large.
    assert_eq!(
        value("contact-picture"),
        temp.join(ADA_PICTURE).display().to_string(),
        "the contact page does not show Ada's picture. {context}"
    );
    assert_eq!(
        value("contact-tappable"),
        "true",
        "a contact's picture cannot be tapped. {context}"
    );
    assert_eq!(
        value("contact-opened"),
        format!("push:PicturePage.qml=file://{}/{ADA_URL}|", temp.display()),
        "a tap on a contact's picture does not open it large. {context}"
    );

    // Group, no picture: nothing to tap or open, no badge.
    assert_eq!(
        value("group-loaded"),
        "true",
        "the group never loaded. {context}"
    );
    assert_eq!(
        value("group-badge"),
        "missing:editBadge",
        "the group's picture still wears an edit badge. {context}"
    );
    assert_eq!(
        value("group-tappable"),
        "false",
        "a group with no picture offers a tap on its disc. {context}"
    );
    assert_eq!(
        value("group-opened-bare"),
        "",
        "a tap on a group with no picture opened something. {context}"
    );

    // Changing: pull-down, to gallery.
    assert_eq!(
        value("change-offered"),
        "true",
        "the pull-down does not offer to change the group's picture. {context}"
    );
    assert_eq!(
        value("remove-before"),
        "false",
        "Remove picture is offered for a group with no picture. {context}"
    );
    assert_eq!(
        value("change-opened"),
        "push:AttachPhotoPage.qml=|",
        "changing the picture does not open the gallery. {context}"
    );

    // Page behind the tap decodes the file itself, so only what the disc drew is opened.
    assert_eq!(
        (value("drawing"), value("drawing-there")),
        ("ok".to_string(), temp.join(DRAWING).display().to_string()),
        "the drawing did not reach the group. {context}"
    );
    assert_eq!(
        (value("drawing-given-up"), value("drawing-tappable")),
        ("true".to_string(), "false".to_string()),
        "what is not drawn as the group's picture opens large. {context}"
    );

    // Once set, tap shows it large, no gallery again.
    assert_eq!(
        value("group-picture"),
        temp.join(GROUP_PICTURE).display().to_string(),
        "the picked picture did not reach the group. {context}"
    );
    assert_eq!(
        value("group-tappable-now"),
        "true",
        "a group's picture cannot be tapped. {context}"
    );
    assert_eq!(
        value("group-opened"),
        format!(
            "push:PicturePage.qml=file://{}/{GROUP_PICTURE}|",
            temp.display()
        ),
        "a tap on a group's picture does not open it large. {context}"
    );

    assert_eq!(
        (
            value("remove-offered"),
            value("counting"),
            value("group-picture-gone")
        ),
        ("true".to_string(), "true".to_string(), String::new()),
        "Remove picture is not offered once there is one, or does not count \
         down before the core clears it. {context}"
    );
    assert_eq!(
        value("single-loaded"),
        "true",
        "the one-to-one chat never loaded. {context}"
    );
    assert_eq!(
        value("single-change"),
        "false",
        "a chat that is not a group offers to change its picture. {context}"
    );
}
