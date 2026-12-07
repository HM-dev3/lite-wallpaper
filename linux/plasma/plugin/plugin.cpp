#include "plugin.h"

#include "bridge.h"
#include "mpv_item.h"

#include <qqml.h>

void LiteWallPlugin::registerTypes(const char *uri) {
    qmlRegisterType<MpvWallpaperItem>(uri, 1, 0, "MpvWallpaperItem");
    qmlRegisterType<LiteWallBridge>(uri, 1, 0, "LiteWallBridge");
}
