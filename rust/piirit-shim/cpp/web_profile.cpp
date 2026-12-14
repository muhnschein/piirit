// Engine profile at `path` (UTF-8), engine started on next event loop turn. Built only with
// feature `sailfish-webengine` (SDK has the header); see `src/web_profile.rs`.
#include <QtCore/QFile>
#include <QtCore/QStandardPaths>
#include <QtCore/QString>
#include <libsailfishwebengine/webengine.h>

extern "C" void piirit_web_profile(const char *path, bool fresh)
{
    // Plugin's once-only prefs (pixel ratio, ...) skipped while its marker stands; marker from
    // old tmpfs profile would keep them out of new one. Same lookup as `webenginesettings.cpp`.
    if (fresh) {
        QFile::remove(QStandardPaths::writableLocation(QStandardPaths::AppDataLocation)
                      + QStringLiteral("/__PREFS_WRITTEN__"));
    }
    // First call wins: plugins' later calls with `CacheLocation` do nothing.
    SailfishOS::WebEngine::initialize(QString::fromUtf8(path), true);
}
