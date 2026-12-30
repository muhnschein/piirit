//! Recording sizes QML `Camera` offers in video mode. QML exposes only viewfinder sizes, and on
//! E4504 those include sizes recording fails at; recorder's own list is C++ only.

// `cpp!` is FFI: `unsafe`. Allowed here only: docs/BUILDING.md.
#![allow(unsafe_code)]

use cpp::cpp;
use qmetaobject::*;

cpp! {{
    #include <QtCore/QSize>
    #include <QtCore/QVariant>
    #include <QtMultimedia/QCamera>
    #include <QtMultimedia/QMediaService>
    #include <QtMultimedia/QVideoEncoderSettingsControl>
}}

/// Sizes `camera` (QML `Camera`, loaded) records at, as `size` values; empty if not a camera or
/// backend lists none.
pub(crate) fn of(camera: &QVariant) -> QVariantList {
    // SAFETY: `camera` is borrowed for the call; every pointer from it is checked before use.
    cpp!(unsafe [camera as "const QVariant*"] -> QVariantList as "QVariantList" {
        QVariantList sizes;
        QObject *item = camera->value<QObject *>();
        QCamera *media = item ? qobject_cast<QCamera *>(item->property("mediaObject").value<QObject *>())
                              : nullptr;
        QMediaService *service = media ? media->service() : nullptr;
        QVideoEncoderSettingsControl *control =
                service ? service->requestControl<QVideoEncoderSettingsControl *>() : nullptr;
        if (!control) {
            return sizes;
        }
        bool continuous = false;
        const QList<QSize> offered = control->supportedResolutions(QVideoEncoderSettings(), &continuous);
        for (const QSize &size : offered) {
            sizes.append(QVariant(size));
        }
        service->releaseControl(control);
        return sizes;
    })
}
