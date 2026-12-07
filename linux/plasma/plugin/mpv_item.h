#pragma once

#include <QQuickFramebufferObject>
#include <QRectF>
#include <QString>
#include <atomic>
#include <memory>

struct mpv_handle;

class MpvWallpaperItem : public QQuickFramebufferObject {
    Q_OBJECT
    Q_PROPERTY(QString source READ source WRITE setSource NOTIFY sourceChanged)
    Q_PROPERTY(bool paused READ paused WRITE setPaused NOTIFY pausedChanged)
    Q_PROPERTY(bool released READ released WRITE setReleased NOTIFY releasedChanged)
    Q_PROPERTY(QString fit READ fit WRITE setFit NOTIFY fitChanged)
    Q_PROPERTY(double speed READ speed WRITE setSpeed NOTIFY speedChanged)
    Q_PROPERTY(int fpsCap READ fpsCap WRITE setFpsCap NOTIFY fpsCapChanged)
    Q_PROPERTY(int brightness READ brightness WRITE setBrightness NOTIFY brightnessChanged)
    Q_PROPERTY(int contrast READ contrast WRITE setContrast NOTIFY contrastChanged)
    Q_PROPERTY(int saturation READ saturation WRITE setSaturation NOTIFY saturationChanged)
    Q_PROPERTY(int hue READ hue WRITE setHue NOTIFY hueChanged)
    Q_PROPERTY(int sharpness READ sharpness WRITE setSharpness NOTIFY sharpnessChanged)
    Q_PROPERTY(bool muted READ muted WRITE setMuted NOTIFY mutedChanged)
    Q_PROPERTY(int volume READ volume WRITE setVolume NOTIFY volumeChanged)
    Q_PROPERTY(QRectF spanCrop READ spanCrop WRITE setSpanCrop NOTIFY spanCropChanged)
    Q_PROPERTY(QString hwdec READ hwdec WRITE setHwdec NOTIFY hwdecChanged)
    Q_PROPERTY(QString activeHwdec READ activeHwdec NOTIFY activeHwdecChanged)
    Q_PROPERTY(quint64 framesRendered READ framesRendered NOTIFY framesRenderedChanged)
    Q_PROPERTY(QString lastError READ lastError NOTIFY lastErrorChanged)
    Q_PROPERTY(bool playing READ playing NOTIFY playingChanged)

public:
    struct MpvOwner {
        mpv_handle *handle = nullptr;
        std::atomic<quint64> renderedFrames{0};
        ~MpvOwner();
    };

    explicit MpvWallpaperItem(QQuickItem *parent = nullptr);
    ~MpvWallpaperItem() override;

    Renderer *createRenderer() const override;

    QString source() const { return m_source; }
    void setSource(const QString &source);

    bool paused() const { return m_paused; }
    void setPaused(bool paused);

    bool released() const { return m_released; }
    void setReleased(bool released);

    QString fit() const { return m_fit; }
    void setFit(const QString &fit);

    double speed() const { return m_speed; }
    void setSpeed(double speed);

    int fpsCap() const { return m_fpsCap; }
    void setFpsCap(int fpsCap);

    int brightness() const { return m_brightness; }
    void setBrightness(int brightness);

    int contrast() const { return m_contrast; }
    void setContrast(int contrast);

    int saturation() const { return m_saturation; }
    void setSaturation(int saturation);

    int hue() const { return m_hue; }
    void setHue(int hue);

    int sharpness() const { return m_sharpness; }
    void setSharpness(int sharpness);

    bool muted() const { return m_muted; }
    void setMuted(bool muted);

    int volume() const { return m_volume; }
    void setVolume(int volume);

    QRectF spanCrop() const { return m_spanCrop; }
    void setSpanCrop(const QRectF &spanCrop);

    QString hwdec() const { return m_hwdec; }
    void setHwdec(const QString &hwdec);

    QString activeHwdec() const { return m_activeHwdec; }
    quint64 framesRendered() const { return m_framesRendered; }
    QString lastError() const { return m_lastError; }
    bool playing() const { return m_playing; }

    std::shared_ptr<MpvOwner> owner() const { return m_owner; }
    void syncFramesFromRenderer(quint64 frames);
    void setRenderErrorFromRenderer(const QString &error);

public slots:
    void onMpvUpdate();
    void processMpvEvents();
    void onRenderContextReady();

signals:
    void sourceChanged();
    void pausedChanged();
    void releasedChanged();
    void fitChanged();
    void speedChanged();
    void fpsCapChanged();
    void brightnessChanged();
    void contrastChanged();
    void saturationChanged();
    void hueChanged();
    void sharpnessChanged();
    void mutedChanged();
    void volumeChanged();
    void spanCropChanged();
    void hwdecChanged();
    void activeHwdecChanged();
    void framesRenderedChanged();
    void lastErrorChanged();
    void playingChanged();

private:
    bool ensureMpv();
    void releaseMpv();
    void loadCurrentSource();
    void applyFit();
    void applyCropAndFilters();
    void applyColorGrades();
    void applyAudio();
    void applySpeed();
    void applyPause();
    void applyHwdec();
    void setLastError(const QString &error);
    void setActiveHwdec(const QString &hwdecName);
    void setPlaying(bool isPlaying);

    std::shared_ptr<MpvOwner> m_owner;
    QString m_source;
    QString m_loadedSource;
    bool m_paused = false;
    bool m_released = false;
    QString m_fit = QStringLiteral("fill");
    double m_speed = 1.0;
    int m_fpsCap = 0;
    int m_brightness = 0;
    int m_contrast = 0;
    int m_saturation = 0;
    int m_hue = 0;
    int m_sharpness = 0;
    bool m_muted = true;
    int m_volume = 50;
    QRectF m_spanCrop = QRectF(0.0, 0.0, 1.0, 1.0);
    QString m_hwdec = QStringLiteral("auto-safe");
    QString m_activeHwdec = QStringLiteral("none");
    quint64 m_framesRendered = 0;
    QString m_lastError;
    bool m_playing = false;
    bool m_hwdecFallbackTried = false;
    bool m_renderCtxReady = false;
    qint64 m_lastFrameMs = 0;
};
