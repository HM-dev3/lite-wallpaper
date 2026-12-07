#include "bridge.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStandardPaths>

namespace {

QString resolveRuntimeStatePath() {
    QString base = qEnvironmentVariable("XDG_RUNTIME_DIR").trimmed();
    if (base.isEmpty()) {
        base = QStringLiteral("/tmp");
    }
    return QDir(base).filePath(QStringLiteral("lite-wallpaper/wallpaper-state.json"));
}

QString resolveBootStatePath() {
    QString base = qEnvironmentVariable("XDG_CONFIG_HOME").trimmed();
    if (base.isEmpty()) {
        base = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
    }
    if (base.isEmpty()) {
        base = QDir::home().filePath(QStringLiteral(".config"));
    }
    return QDir(base).filePath(QStringLiteral("lite-wallpaper/last-state.json"));
}

QVariantMap jsonOutputToMap(const QJsonObject &obj) {
    QVariantMap m = obj.toVariantMap();
    if (!m.contains(QStringLiteral("span")) || m.value(QStringLiteral("span")).typeId() != QMetaType::QVariantMap) {
        QVariantMap span;
        span.insert(QStringLiteral("x"), 0.0);
        span.insert(QStringLiteral("y"), 0.0);
        span.insert(QStringLiteral("w"), 1.0);
        span.insert(QStringLiteral("h"), 1.0);
        m.insert(QStringLiteral("span"), span);
    }
    m.insert(QStringLiteral("active"), true);
    return m;
}

} // namespace

LiteWallBridge::LiteWallBridge(QObject *parent)
    : QObject(parent),
      m_statePath(resolveRuntimeStatePath()),
      m_stateDir(QFileInfo(m_statePath).absolutePath()),
      m_runtimeRoot(QFileInfo(m_stateDir).absolutePath()),
      m_bootStatePath(resolveBootStatePath()),
      m_bootStateDir(QFileInfo(m_bootStatePath).absolutePath()) {
    connect(&m_watcher, &QFileSystemWatcher::fileChanged, this, &LiteWallBridge::onWatchedChanged);
    connect(&m_watcher, &QFileSystemWatcher::directoryChanged, this, &LiteWallBridge::onWatchedChanged);
    refreshWatches();
    loadBestState();
}

void LiteWallBridge::reload() {
    refreshWatches();
    loadBestState();
}

void LiteWallBridge::onWatchedChanged(const QString & /*path*/) {
    refreshWatches();
    loadBestState();
}

void LiteWallBridge::refreshWatches() {
    const QStringList candidates = {
        m_statePath,
        m_stateDir,
        m_runtimeRoot,
        m_bootStatePath,
        m_bootStateDir
    };
    for (const QString &candidate : candidates) {
        if (!candidate.isEmpty() && QFileInfo::exists(candidate)) {
            if (!m_watcher.files().contains(candidate) && !m_watcher.directories().contains(candidate)) {
                m_watcher.addPath(candidate);
            }
        }
    }
}

void LiteWallBridge::loadBestState() {
    if (tryLoadFromPath(m_statePath, false)) {
        return;
    }
    if (tryLoadFromPath(m_bootStatePath, false)) {
        return;
    }
    if (m_active || !m_outputs.isEmpty() || !m_lastRaw.isEmpty()) {
        m_lastRaw.clear();
        m_active = false;
        m_outputs.clear();
        ++m_reloadCount;
        emit stateChanged();
    }
}

bool LiteWallBridge::tryLoadFromPath(const QString &path, bool treatMissingAsFallback) {
    Q_UNUSED(treatMissingAsFallback);
    QFile file(path);
    if (!file.exists() || !file.open(QIODevice::ReadOnly)) {
        return false;
    }
    const QByteArray raw = file.readAll();
    if (raw.isEmpty()) {
        return false;
    }
    if (raw == m_lastRaw) {
        return true;
    }

    QJsonParseError err;
    const QJsonDocument doc = QJsonDocument::fromJson(raw, &err);
    if (err.error != QJsonParseError::NoError || !doc.isObject()) {
        return false;
    }

    const QJsonObject root = doc.object();
    const bool nextActive = root.value(QStringLiteral("active")).toBool(false);
    const QString nextMode = root.value(QStringLiteral("monitor_mode")).toString(QStringLiteral("per-monitor"));
    QVariantList nextOutputs;
    const QJsonArray arr = root.value(QStringLiteral("outputs")).toArray();
    nextOutputs.reserve(arr.size());
    for (const QJsonValue &val : arr) {
        if (val.isObject()) {
            nextOutputs.append(jsonOutputToMap(val.toObject()));
        }
    }

    m_lastRaw = raw;
    m_active = nextActive && !nextOutputs.isEmpty();
    m_monitorMode = nextMode;
    m_outputs = nextOutputs;
    ++m_reloadCount;
    emit stateChanged();
    return true;
}

QVariantMap LiteWallBridge::outputForScreen(const QString &screenName, int screenIndex) const {
    QVariantMap inactive;
    inactive.insert(QStringLiteral("active"), false);
    if (!m_active || m_outputs.isEmpty()) {
        return inactive;
    }

    const QString needle = screenName.trimmed();
    for (const QVariant &entryVar : m_outputs) {
        const QVariantMap entry = entryVar.toMap();
        const QString monitor = entry.value(QStringLiteral("monitor")).toString().trimmed();
        if (!needle.isEmpty() && monitor.compare(needle, Qt::CaseInsensitive) == 0) {
            return entry;
        }
    }

    for (const QVariant &entryVar : m_outputs) {
        const QVariantMap entry = entryVar.toMap();
        const QString monitor = entry.value(QStringLiteral("monitor")).toString().trimmed();
        if (monitor == QLatin1String("*")) {
            return entry;
        }
        if (monitor.compare(QStringLiteral("primary"), Qt::CaseInsensitive) == 0 &&
            (screenIndex == 0 || m_outputs.size() == 1)) {
            return entry;
        }
    }

    if (m_monitorMode == QLatin1String("duplicate") ||
        m_monitorMode == QLatin1String("same") ||
        m_monitorMode == QLatin1String("span")) {
        return m_outputs.first().toMap();
    }

    if (screenIndex == 0) {
        for (const QVariant &entryVar : m_outputs) {
            const QVariantMap entry = entryVar.toMap();
            if (entry.value(QStringLiteral("primary")).toBool()) {
                return entry;
            }
        }
    }

    return inactive;
}
