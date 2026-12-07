#pragma once

#include <QByteArray>
#include <QFileSystemWatcher>
#include <QObject>
#include <QString>
#include <QVariantList>
#include <QVariantMap>

class LiteWallBridge : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool active READ active NOTIFY stateChanged)
    Q_PROPERTY(QString monitorMode READ monitorMode NOTIFY stateChanged)
    Q_PROPERTY(QVariantList outputs READ outputs NOTIFY stateChanged)
    Q_PROPERTY(QString statePath READ statePath CONSTANT)
    Q_PROPERTY(QString bootStatePath READ bootStatePath CONSTANT)
    Q_PROPERTY(int reloadCount READ reloadCount NOTIFY stateChanged)

public:
    explicit LiteWallBridge(QObject *parent = nullptr);

    bool active() const { return m_active; }
    QString monitorMode() const { return m_monitorMode; }
    QVariantList outputs() const { return m_outputs; }
    QString statePath() const { return m_statePath; }
    QString bootStatePath() const { return m_bootStatePath; }
    int reloadCount() const { return m_reloadCount; }

    Q_INVOKABLE QVariantMap outputForScreen(const QString &screenName, int screenIndex = -1) const;
    Q_INVOKABLE void reload();

signals:
    void stateChanged();

private slots:
    void onWatchedChanged(const QString &path);

private:
    void refreshWatches();
    void loadBestState();
    bool tryLoadFromPath(const QString &path, bool treatMissingAsFallback);

    QFileSystemWatcher m_watcher;
    QString m_statePath;
    QString m_stateDir;
    QString m_runtimeRoot;
    QString m_bootStatePath;
    QString m_bootStateDir;
    QByteArray m_lastRaw;
    bool m_active = false;
    QString m_monitorMode = QStringLiteral("per-monitor");
    QVariantList m_outputs;
    int m_reloadCount = 0;
};
