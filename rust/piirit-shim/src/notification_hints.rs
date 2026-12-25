//! Hints of a `Nemo.Notifications` notification QML can't set: class has `setHintValue` in C++
//! only. Piirit's one: `x-nemo-feedback`, which sounds and vibration home screen plays.
//!
//! Looked up, not linked: QML plugin brings library; phone whose library lacks it keeps what
//! notification's category asks for.

// `cpp!` is FFI: `unsafe`. Allowed here only: docs/BUILDING.md.
#![allow(unsafe_code)]

use cpp::cpp;
use qmetaobject::*;

cpp! {{
    #include <cstdio>
    #include <dlfcn.h>
    #include <QtCore/QByteArray>
    #include <QtCore/QMetaObject>
    #include <QtCore/QObject>
    #include <QtCore/QString>
    #include <QtCore/QVariant>

    // `Notification::setHintValue(const QString &, const QVariant &)`, nemonotifications-qt5 1.x.
    typedef void (*PiiritSetHint)(QObject *, const QString &, const QVariant &);

    static PiiritSetHint piirit_set_hint()
    {
        void *lib = dlopen("libnemonotifications-qt5.so.1", RTLD_LAZY | RTLD_LOCAL | RTLD_NOLOAD);
        void *set = lib ? dlsym(lib, "_ZN12Notification12setHintValueERK7QStringRK8QVariant")
                        : nullptr;
        if (!set) {
            const char *why = dlerror();
            std::fprintf(stderr, "piirit: notification hints: %s\n",
                         why ? why : "library not loaded");
        }
        return reinterpret_cast<PiiritSetHint>(set);
    }

    static bool piirit_is_notification(const QObject *object)
    {
        const QMetaObject *type = object->metaObject();
        while (type && qstrcmp(type->className(), "Notification") != 0) {
            type = type->superClass();
        }
        return type;
    }
}}

/// QML type `NotificationHints`.
#[derive(Default, QObject)]
pub struct NotificationHints {
    base: qt_base_class!(trait QObject),
    /// Hint `name` of `note` from its next publish on.
    set: qt_method!(fn(&self, note: QVariant, name: QString, value: QString)),
    /// Delete one `Notification.notifications()` made: it has a C++ parent, QML can't. Others
    /// left to their owner.
    release: qt_method!(fn(&self, note: QVariant)),
}

impl NotificationHints {
    #[allow(clippy::unused_self)] // Called from QML.
    fn release(&self, note: QVariant) {
        // SAFETY: live object or null; deleted from event loop, no caller holds it then.
        cpp!(unsafe [note as "QVariant"] {
            QObject *object = note.value<QObject *>();
            if (object && object->metaObject()->className() == QByteArray("Notification")) {
                object->deleteLater();
            }
        });
    }

    #[allow(clippy::unused_self)] // Called from QML.
    fn set(&self, note: QVariant, name: QString, value: QString) {
        // SAFETY: called on `Notification` itself only (class name checked; single inheritance
        // from QObject, so same address), with symbol above, of that signature; it copies both.
        cpp!(unsafe [note as "QVariant", name as "QString", value as "QString"] {
            QObject *object = note.value<QObject *>();
            if (!object) {
                return;
            }
            // Tests' stub; class too, should it become callable from QML.
            if (object->metaObject()->indexOfMethod("setHintValue(QVariant,QVariant)") >= 0) {
                QMetaObject::invokeMethod(object, "setHintValue", Qt::DirectConnection,
                                          Q_ARG(QVariant, QVariant(name)),
                                          Q_ARG(QVariant, QVariant(value)));
            } else if (piirit_is_notification(object)) {
                static PiiritSetHint set = piirit_set_hint();
                if (set) {
                    set(object, name, QVariant(value));
                }
            }
        });
    }
}
