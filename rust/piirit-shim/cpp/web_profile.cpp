// Engine profile at `path` (UTF-8), engine started on next event loop turn. Built only with
// feature `sailfish-webengine` (SDK has the header); see `src/web_profile.rs`.
#include <QtCore/QString>
#include <libsailfishwebengine/webengine.h>

extern "C" void piirit_web_profile(const char *path)
{
    // First call wins: plugins' later calls with `CacheLocation` do nothing.
    SailfishOS::WebEngine::initialize(QString::fromUtf8(path), true);
}
