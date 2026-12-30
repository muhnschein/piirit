//! WebP for Qt: Sailfish OS has no plugin for it, so every `Image`, avatar and thumbnail of one
//! failed (issue #557). Static image plugin over `piirit_video::webp`; still pictures only.

// `cpp!` is FFI: `unsafe`. Allowed here only: docs/BUILDING.md.
#![allow(unsafe_code)]

use cpp::cpp;

/// Most pixels decoded, 64 MB: as `pictures.rs`.
const MOST_PIXELS: u64 = 1 << 24;

/// [`piirit_video::webp_size`] of a picture worth decoding.
fn size_of(head: &[u8]) -> Option<(u32, u32)> {
    piirit_video::webp_size(head)
        .filter(|(width, height)| u64::from(*width).saturating_mul((*height).into()) <= MOST_PIXELS)
}

cpp! {{
    #include <QtCore/QJsonArray>
    #include <QtCore/QJsonDocument>
    #include <QtCore/QJsonObject>
    #include <QtCore/QVariant>
    #include <QtCore/QtPlugin>
    #include <QtGui/QImage>
    #include <QtGui/QImageIOHandler>

    class PiiritWebp : public QImageIOHandler {
    public:
        static QSize sizeOf(QIODevice *device) {
            QByteArray head = device ? device->peek(30) : QByteArray();
            const char *data = head.constData();
            int length = head.size();
            uint width = 0;
            uint height = 0;
            rust!(PiiritWebp_size [data: *const u8 as "const char *", length: i32 as "int", width: &mut u32 as "uint &", height: &mut u32 as "uint &"] {
                // SAFETY: `head`'s bytes, alive for this call; never null (QByteArray).
                let head = unsafe {
                    std::slice::from_raw_parts(data, usize::try_from(length).unwrap_or(0))
                };
                if let Some(size) = size_of(head) {
                    (*width, *height) = size;
                }
            });
            return QSize(int(width), int(height));
        }
        bool canRead() const override {
            return !sizeOf(device()).isEmpty();
        }
        bool supportsOption(ImageOption option) const override {
            return option == Size;
        }
        QVariant option(ImageOption option) const override {
            return option == Size ? QVariant(sizeOf(device())) : QVariant();
        }
        bool read(QImage *image) override {
            QSize size = sizeOf(device());
            QImage out(size, QImage::Format_ARGB32);
            if (size.isEmpty() || out.isNull()) {
                return false;
            }
            // Undecoded pixels are the most a file can need; a longer one is cut, not read whole.
            QByteArray file = device()->read(64 << 20);
            const char *data = file.constData();
            int length = file.size();
            uint *bits = reinterpret_cast<uint *>(out.bits());
            uint width = uint(size.width());
            uint height = uint(size.height());
            uint stride = uint(out.bytesPerLine()) / 4;
            bool done = rust!(PiiritWebp_read [data: *const u8 as "const char *", length: i32 as "int", bits: *mut u32 as "uint *", width: u32 as "uint", height: u32 as "uint", stride: u32 as "uint"] -> bool as "bool" {
                let length = usize::try_from(length).unwrap_or(0);
                let room = usize::try_from(u64::from(stride).saturating_mul(height.into())).unwrap_or(0);
                // SAFETY: `file`'s bytes, and `out`'s buffer of `height` lines of `stride` 32-bit
                // pixels, not null (checked); both alive for this call.
                let (file, pixels) = unsafe {
                    (
                        std::slice::from_raw_parts(data, length),
                        std::slice::from_raw_parts_mut(bits, room),
                    )
                };
                piirit_video::webp(file, pixels, width, height, stride)
            });
            if (done) {
                *image = out;
            }
            return done;
        }
    };

    class PiiritWebpPlugin : public QImageIOPlugin {
    public:
        Capabilities capabilities(QIODevice *device, const QByteArray &format) const override {
            bool ours = device ? !PiiritWebp::sizeOf(device).isEmpty() : format == "webp";
            return ours ? Capabilities(CanRead) : Capabilities();
        }
        QImageIOHandler *create(QIODevice *device, const QByteArray &) const override {
            QImageIOHandler *handler = new PiiritWebp;
            handler->setDevice(device);
            handler->setFormat("webp");
            return handler;
        }
    };

    static QObject *piirit_webp_instance() {
        static PiiritWebpPlugin *plugin = new PiiritWebpPlugin;
        return plugin;
    }

    #pragma GCC diagnostic push
    #pragma GCC diagnostic ignored "-Wdeprecated-declarations"
    // What moc writes for Q_PLUGIN_METADATA, in Qt 5.6's form; later Qt 5 reads it too.
    static const char *piirit_webp_metadata() {
        static const QByteArray data = [] {
            QJsonObject keys;
            keys.insert(QStringLiteral("Keys"), QJsonArray{QStringLiteral("webp")});
            keys.insert(QStringLiteral("MimeTypes"), QJsonArray{QStringLiteral("image/webp")});
            QJsonObject about;
            about.insert(QStringLiteral("IID"), QStringLiteral(QImageIOHandlerFactoryInterface_iid));
            about.insert(QStringLiteral("className"), QStringLiteral("PiiritWebpPlugin"));
            about.insert(QStringLiteral("version"), QT_VERSION);
            about.insert(QStringLiteral("debug"), false);
            about.insert(QStringLiteral("MetaData"), keys);
            return QByteArray("QTMETADATA  ") + QJsonDocument(about).toBinaryData();
        }();
        return data.constData();
    }
    #pragma GCC diagnostic pop
}}

/// Give Qt the plugin: before first picture, once.
pub(crate) fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: Qt copies `plugin`; both functions it points to are static.
        cpp!(unsafe [] {
            QStaticPlugin plugin;
            plugin.instance = piirit_webp_instance;
            plugin.rawMetaData = piirit_webp_metadata;
            qRegisterStaticPluginFunction(plugin);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::size_of;

    /// Start of a WebP that says its size, sides less one.
    fn head(width: [u8; 3], height: [u8; 3]) -> Vec<u8> {
        [
            b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".as_slice(),
            &width,
            &height,
        ]
        .concat()
    }

    #[test]
    fn a_picture_past_sixteen_million_pixels_is_not_decoded() {
        let side = [0xff, 0x0f, 0];
        assert_eq!(size_of(&head(side, side)), Some((4096, 4096)));
        assert_eq!(size_of(&head([0, 0x10, 0], side)), None);
    }
}
