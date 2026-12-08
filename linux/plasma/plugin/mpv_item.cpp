#include "mpv_item.h"

#include <QByteArray>
#include <QDateTime>
#include <QMetaObject>
#include <QOpenGLContext>
#include <QOpenGLFramebufferObject>
#include <QOpenGLFramebufferObjectFormat>
#include <QPointer>
#include <QQuickOpenGLUtils>
#include <QQuickWindow>
#include <QUrl>
#include <QtGlobal>

#include <mpv/client.h>
#include <mpv/render.h>
#include <mpv/render_gl.h>

#include <algorithm>
#include <clocale>
#include <cmath>

namespace {

void *getProcAddress(void * /*ctx*/, const char *name) {
    QOpenGLContext *ctx = QOpenGLContext::currentContext();
    if (!ctx) {
        return nullptr;
    }
    return reinterpret_cast<void *>(ctx->getProcAddress(QByteArray(name)));
}

void onMpvWakeup(void *ctx) {
    auto *item = static_cast<MpvWallpaperItem *>(ctx);
    if (!item) {
        return;
    }
    QMetaObject::invokeMethod(item, &MpvWallpaperItem::processMpvEvents, Qt::QueuedConnection);
}

void onMpvRenderUpdate(void *ctx) {
    auto *item = static_cast<MpvWallpaperItem *>(ctx);
    if (!item) {
        return;
    }
    QMetaObject::invokeMethod(item, &MpvWallpaperItem::onMpvUpdate, Qt::QueuedConnection);
}

QString normalizeLocalPath(const QString &raw) {
    const QString trimmed = raw.trimmed();
    if (trimmed.isEmpty()) {
        return QString();
    }
    if (trimmed.startsWith(QLatin1String("file://"))) {
        const QUrl url(trimmed);
        return url.isLocalFile() ? url.toLocalFile() : trimmed;
    }
    return trimmed;
}

bool isFullSpanCrop(const QRectF &r) {
    if (!r.isValid() || r.width() <= 0.0 || r.height() <= 0.0) {
        return true;
    }
    return std::abs(r.x()) < 0.0005 && std::abs(r.y()) < 0.0005 &&
           std::abs(r.width() - 1.0) < 0.0005 && std::abs(r.height() - 1.0) < 0.0005;
}

class MpvRenderer : public QQuickFramebufferObject::Renderer {
public:
    explicit MpvRenderer(MpvWallpaperItem *item)
        : m_item(item),
          m_owner(item->owner()) {}

    ~MpvRenderer() override {
        destroyRenderContext();
    }

    QOpenGLFramebufferObject *createFramebufferObject(const QSize &size) override {
        QOpenGLFramebufferObjectFormat format;
        format.setAttachment(QOpenGLFramebufferObject::CombinedDepthStencil);
        return new QOpenGLFramebufferObject(size, format);
    }

    void synchronize(QQuickFramebufferObject *item) override {
        auto *wallItem = static_cast<MpvWallpaperItem *>(item);
        m_item = wallItem;
        m_window = wallItem->window();

        const auto nextOwner = wallItem->owner();
        if (nextOwner.get() != m_owner.get()) {
            destroyRenderContext();
            m_owner = nextOwner;
        }
        if (m_owner) {
            wallItem->syncFramesFromRenderer(
                m_owner->renderedFrames.load(std::memory_order_relaxed));
        }
    }

    void render() override {
        if (!m_owner || !m_owner->handle) {
            return;
        }
        if (!ensureRenderContext()) {
            return;
        }

        QOpenGLFramebufferObject *fbo = framebufferObject();
        fbo->bind();
        QQuickOpenGLUtils::resetOpenGLState();

        mpv_opengl_fbo mpfbo{
            static_cast<int>(fbo->handle()),
            fbo->width(),
            fbo->height(),
            0
        };
        int flipY = 0;

        mpv_render_param params[] = {
            {MPV_RENDER_PARAM_OPENGL_FBO, &mpfbo},
            {MPV_RENDER_PARAM_FLIP_Y, &flipY},
            {MPV_RENDER_PARAM_INVALID, nullptr}
        };

        const int rc = mpv_render_context_render(m_renderCtx, params);
        QQuickOpenGLUtils::resetOpenGLState();
        if (rc >= 0) {
            m_owner->renderedFrames.fetch_add(1, std::memory_order_relaxed);
        }
    }

private:
    bool ensureRenderContext() {
        if (m_renderCtx) {
            return true;
        }
        if (!m_owner || !m_owner->handle) {
            return false;
        }
        if (!QOpenGLContext::currentContext()) {
            if (m_item) {
                QPointer<MpvWallpaperItem> guard(m_item);
                QMetaObject::invokeMethod(
                    m_item,
                    [guard]() {
                        if (guard) {
                            guard->setRenderErrorFromRenderer(
                                QStringLiteral("OpenGL context unavailable for libmpv FBO"));
                        }
                    },
                    Qt::QueuedConnection);
            }
            return false;
        }

        mpv_opengl_init_params glInit{getProcAddress, nullptr};
        mpv_render_param params[] = {
            {MPV_RENDER_PARAM_API_TYPE, const_cast<char *>(MPV_RENDER_API_TYPE_OPENGL)},
            {MPV_RENDER_PARAM_OPENGL_INIT_PARAMS, &glInit},
            {MPV_RENDER_PARAM_INVALID, nullptr}
        };

        const int rc = mpv_render_context_create(&m_renderCtx, m_owner->handle, params);
        if (rc < 0) {
            const QString err = QStringLiteral("mpv_render_context_create failed: %1")
                                    .arg(QString::fromUtf8(mpv_error_string(rc)));
            if (m_item) {
                QPointer<MpvWallpaperItem> guard(m_item);
                QMetaObject::invokeMethod(
                    m_item,
                    [guard, err]() {
                        if (guard) {
                            guard->setRenderErrorFromRenderer(err);
                        }
                    },
                    Qt::QueuedConnection);
            }
            return false;
        }

        mpv_render_context_set_update_callback(m_renderCtx, onMpvRenderUpdate, m_item);
        if (m_item) {
            QPointer<MpvWallpaperItem> guard(m_item);
            QMetaObject::invokeMethod(
                m_item,
                [guard]() {
                    if (guard) {
                        guard->onRenderContextReady();
                    }
                },
                Qt::QueuedConnection);
        }
        return true;
    }

    void destroyRenderContext() {
        if (m_renderCtx) {
            mpv_render_context_set_update_callback(m_renderCtx, nullptr, nullptr);
            mpv_render_context_free(m_renderCtx);
            m_renderCtx = nullptr;
        }
    }

    QPointer<MpvWallpaperItem> m_item;
    QPointer<QQuickWindow> m_window;
    std::shared_ptr<MpvWallpaperItem::MpvOwner> m_owner;
    mpv_render_context *m_renderCtx = nullptr;
};

} // namespace

MpvWallpaperItem::MpvOwner::~MpvOwner() {
    if (handle) {
        mpv_set_wakeup_callback(handle, nullptr, nullptr);
        mpv_terminate_destroy(handle);
        handle = nullptr;
    }
}

MpvWallpaperItem::MpvWallpaperItem(QQuickItem *parent)
    : QQuickFramebufferObject(parent) {
    setMirrorVertically(false);
}

MpvWallpaperItem::~MpvWallpaperItem() {
    releaseMpv();
}

QQuickFramebufferObject::Renderer *MpvWallpaperItem::createRenderer() const {
    return new MpvRenderer(const_cast<MpvWallpaperItem *>(this));
}

void MpvWallpaperItem::setSource(const QString &source) {
    const QString normalized = normalizeLocalPath(source);
    if (m_source == normalized) {
        return;
    }
    m_source = normalized;
    m_hwdecFallbackTried = false;
    emit sourceChanged();

    if (m_source.isEmpty()) {
        releaseMpv();
        return;
    }
    if (!m_released) {
        if (ensureMpv() && m_renderCtxReady) {
            loadCurrentSource();
        }
    }
}

void MpvWallpaperItem::setPaused(bool paused) {
    if (m_paused == paused) {
        return;
    }
    m_paused = paused;
    emit pausedChanged();
    applyPause();
}

void MpvWallpaperItem::setReleased(bool released) {
    if (m_released == released) {
        return;
    }
    m_released = released;
    emit releasedChanged();
    if (m_released) {
        releaseMpv();
    } else if (!m_source.isEmpty()) {
        if (ensureMpv() && m_renderCtxReady) {
            loadCurrentSource();
        }
    }
}

void MpvWallpaperItem::setFit(const QString &fit) {
    const QString normalized = fit.trimmed().toLower();
    if (m_fit == normalized || normalized.isEmpty()) {
        return;
    }
    m_fit = normalized;
    emit fitChanged();
    applyFit();
}

void MpvWallpaperItem::setSpeed(double speed) {
    const double clamped = std::clamp(speed, 0.25, 4.0);
    if (std::abs(m_speed - clamped) < 0.001) {
        return;
    }
    m_speed = clamped;
    emit speedChanged();
    applySpeed();
}

void MpvWallpaperItem::setFpsCap(int fpsCap) {
    const int clamped = std::clamp(fpsCap, 0, 240);
    if (m_fpsCap == clamped) {
        return;
    }
    m_fpsCap = clamped;
    emit fpsCapChanged();
}

void MpvWallpaperItem::setBrightness(int brightness) {
    const int clamped = std::clamp(brightness, -100, 100);
    if (m_brightness == clamped) {
        return;
    }
    m_brightness = clamped;
    emit brightnessChanged();
    applyColorGrades();
}

void MpvWallpaperItem::setContrast(int contrast) {
    const int clamped = std::clamp(contrast, -100, 100);
    if (m_contrast == clamped) {
        return;
    }
    m_contrast = clamped;
    emit contrastChanged();
    applyColorGrades();
}

void MpvWallpaperItem::setSaturation(int saturation) {
    const int clamped = std::clamp(saturation, -100, 100);
    if (m_saturation == clamped) {
        return;
    }
    m_saturation = clamped;
    emit saturationChanged();
    applyColorGrades();
}

void MpvWallpaperItem::setHue(int hue) {
    const int clamped = std::clamp(hue, -100, 100);
    if (m_hue == clamped) {
        return;
    }
    m_hue = clamped;
    emit hueChanged();
    applyColorGrades();
}

void MpvWallpaperItem::setSharpness(int sharpness) {
    const int clamped = std::clamp(sharpness, 0, 100);
    if (m_sharpness == clamped) {
        return;
    }
    m_sharpness = clamped;
    emit sharpnessChanged();
    applyColorGrades();
}

void MpvWallpaperItem::setMuted(bool muted) {
    if (m_muted == muted) {
        return;
    }
    m_muted = muted;
    emit mutedChanged();
    applyAudio();
}

void MpvWallpaperItem::setVolume(int volume) {
    const int clamped = std::clamp(volume, 0, 100);
    if (m_volume == clamped) {
        return;
    }
    m_volume = clamped;
    emit volumeChanged();
    applyAudio();
}

void MpvWallpaperItem::setSpanCrop(const QRectF &spanCrop) {
    if (m_spanCrop == spanCrop) {
        return;
    }
    m_spanCrop = spanCrop;
    emit spanCropChanged();
    applyCropAndFilters();
}

void MpvWallpaperItem::setHwdec(const QString &hwdec) {
    const QString normalized = hwdec.trimmed().isEmpty() ? QStringLiteral("auto-safe") : hwdec.trimmed();
    if (m_hwdec == normalized) {
        return;
    }
    m_hwdec = normalized;
    m_hwdecFallbackTried = false;
    emit hwdecChanged();
    applyHwdec();
}

void MpvWallpaperItem::syncFramesFromRenderer(quint64 frames) {
    if (m_framesRendered != frames) {
        m_framesRendered = frames;
        emit framesRenderedChanged();
    }
}

void MpvWallpaperItem::setRenderErrorFromRenderer(const QString &error) {
    setLastError(error);
}

void MpvWallpaperItem::onRenderContextReady() {
    m_renderCtxReady = true;
    if (!m_released && !m_source.isEmpty() && m_loadedSource != m_source && m_owner && m_owner->handle) {
        loadCurrentSource();
    }
}

void MpvWallpaperItem::onMpvUpdate() {
    if (m_paused || m_released || !m_owner || !m_owner->handle) {
        return;
    }
    if (m_fpsCap > 0) {
        const qint64 nowMs = QDateTime::currentMSecsSinceEpoch();
        const qint64 minIntervalMs = std::max<qint64>(1, 1000 / m_fpsCap);
        if (m_lastFrameMs != 0 && (nowMs - m_lastFrameMs) < minIntervalMs) {
            return;
        }
        m_lastFrameMs = nowMs;
    }
    update();
}

void MpvWallpaperItem::processMpvEvents() {
    if (!m_owner || !m_owner->handle) {
        return;
    }
    mpv_handle *h = m_owner->handle;
    while (true) {
        mpv_event *ev = mpv_wait_event(h, 0.0);
        if (!ev || ev->event_id == MPV_EVENT_NONE) {
            break;
        }
        switch (ev->event_id) {
        case MPV_EVENT_VIDEO_RECONFIG: {
            char *hw = mpv_get_property_string(h, "hwdec-current");
            if (hw) {
                const QString hwStr = QString::fromUtf8(hw);
                mpv_free(hw);
                setActiveHwdec(hwStr.isEmpty() ? QStringLiteral("no") : hwStr);
            } else {
                setActiveHwdec(QStringLiteral("no"));
            }
            break;
        }
        case MPV_EVENT_PLAYBACK_RESTART:
            setLastError(QString());
            setPlaying(!m_paused);
            break;
        case MPV_EVENT_END_FILE: {
            auto *ef = static_cast<mpv_event_end_file *>(ev->data);
            if (ef && ef->reason == MPV_END_FILE_REASON_ERROR) {
                const QString errStr = QString::fromUtf8(mpv_error_string(ef->error));
                if (!m_hwdecFallbackTried && m_hwdec != QLatin1String("no") && !m_source.isEmpty()) {
                    m_hwdecFallbackTried = true;
                    mpv_set_property_string(h, "hwdec", "no");
                    setActiveHwdec(QStringLiteral("no"));
                    loadCurrentSource();
                } else {
                    setPlaying(false);
                    setLastError(errStr);
                }
            }
            break;
        }
        default:
            break;
        }
    }
}

bool MpvWallpaperItem::ensureMpv() {
    if (m_owner && m_owner->handle) {
        return true;
    }

    std::setlocale(LC_NUMERIC, "C");
    mpv_handle *h = mpv_create();
    if (!h) {
        setLastError(QStringLiteral("mpv_create failed"));
        return false;
    }

    mpv_set_option_string(h, "vo", "libmpv");
    mpv_set_option_string(h, "config", "no");
    mpv_set_option_string(h, "load-scripts", "no");
    mpv_set_option_string(h, "osc", "no");
    mpv_set_option_string(h, "osd-level", "0");
    mpv_set_option_string(h, "input-default-bindings", "no");
    mpv_set_option_string(h, "input-vo-keyboard", "no");
    mpv_set_option_string(h, "terminal", "no");
    mpv_set_option_string(h, "ytdl", "no");
    mpv_set_option_string(h, "idle", "yes");
    mpv_set_option_string(h, "loop-file", "inf");
    mpv_set_option_string(h, "image-display-duration", "inf");
    mpv_set_option_string(h, "cache", "no");
    mpv_set_option_string(h, "demuxer-max-bytes", "33554432");
    mpv_set_option_string(h, "demuxer-max-back-bytes", "8388608");
    mpv_set_option_string(h, "msg-level", "all=warn");
    mpv_set_option_string(h, "hwdec", (m_hwdecFallbackTried ? QStringLiteral("no") : m_hwdec).toUtf8().constData());

    if (mpv_initialize(h) < 0) {
        mpv_terminate_destroy(h);
        setLastError(QStringLiteral("mpv_initialize failed"));
        return false;
    }

    auto owner = std::make_shared<MpvOwner>();
    owner->handle = h;
    m_owner = std::move(owner);

    mpv_set_wakeup_callback(h, onMpvWakeup, this);

    applyFit();
    applyCropAndFilters();
    applyColorGrades();
    applyAudio();
    applySpeed();
    applyPause();

    update();
    return true;
}

void MpvWallpaperItem::releaseMpv() {
    m_loadedSource.clear();
    m_renderCtxReady = false;
    m_hwdecFallbackTried = false;
    setPlaying(false);
    setActiveHwdec(QStringLiteral("none"));
    if (m_framesRendered != 0) {
        m_framesRendered = 0;
        emit framesRenderedChanged();
    }
    if (m_owner) {
        if (m_owner->handle) {
            mpv_set_wakeup_callback(m_owner->handle, nullptr, nullptr);
        }
        m_owner.reset();
        update();
    }
}

void MpvWallpaperItem::loadCurrentSource() {
    if (!m_owner || !m_owner->handle || m_source.isEmpty()) {
        return;
    }
    const QByteArray utf8 = m_source.toUtf8();
    const char *cmd[] = {"loadfile", utf8.constData(), "replace", nullptr};
    const int rc = mpv_command_async(m_owner->handle, 0, cmd);
    if (rc < 0) {
        setLastError(QString::fromUtf8(mpv_error_string(rc)));
    } else {
        m_loadedSource = m_source;
        setLastError(QString());
    }
    update();
}

void MpvWallpaperItem::applyFit() {
    if (!m_owner || !m_owner->handle) {
        return;
    }
    mpv_handle *h = m_owner->handle;
    if (m_fit == QLatin1String("stretch")) {
        mpv_set_property_string(h, "keepaspect", "no");
        mpv_set_property_string(h, "panscan", "0.0");
        mpv_set_property_string(h, "video-unscaled", "no");
    } else if (m_fit == QLatin1String("fit")) {
        mpv_set_property_string(h, "keepaspect", "yes");
        mpv_set_property_string(h, "panscan", "0.0");
        mpv_set_property_string(h, "video-unscaled", "no");
    } else if (m_fit == QLatin1String("center")) {
        mpv_set_property_string(h, "keepaspect", "yes");
        mpv_set_property_string(h, "panscan", "0.0");
        mpv_set_property_string(h, "video-unscaled", "yes");
    } else {
        // Default: fill (crop-to-fill preserving aspect ratio).
        mpv_set_property_string(h, "keepaspect", "yes");
        mpv_set_property_string(h, "panscan", "1.0");
        mpv_set_property_string(h, "video-unscaled", "no");
    }
}

void MpvWallpaperItem::applyCropAndFilters() {
    if (!m_owner || !m_owner->handle) {
        return;
    }
    if (isFullSpanCrop(m_spanCrop)) {
        mpv_set_property_string(m_owner->handle, "vf", "");
    } else {
        const double x = std::clamp(m_spanCrop.x(), 0.0, 0.99);
        const double y = std::clamp(m_spanCrop.y(), 0.0, 0.99);
        const double w = std::clamp(m_spanCrop.width(), 0.01, 1.0 - x);
        const double h = std::clamp(m_spanCrop.height(), 0.01, 1.0 - y);
        const QString filter = QStringLiteral("crop=iw*%1:ih*%2:iw*%3:ih*%4")
                                   .arg(w, 0, 'f', 6)
                                   .arg(h, 0, 'f', 6)
                                   .arg(x, 0, 'f', 6)
                                   .arg(y, 0, 'f', 6);
        mpv_set_property_string(m_owner->handle, "vf", filter.toUtf8().constData());
    }
}

void MpvWallpaperItem::applyColorGrades() {
    if (!m_owner || !m_owner->handle) {
        return;
    }
    mpv_handle *h = m_owner->handle;
    double b = m_brightness;
    double c = m_contrast;
    double s = m_saturation;
    double hu = m_hue;
    double sh = static_cast<double>(m_sharpness) / 25.0;
    mpv_set_property(h, "brightness", MPV_FORMAT_DOUBLE, &b);
    mpv_set_property(h, "contrast", MPV_FORMAT_DOUBLE, &c);
    mpv_set_property(h, "saturation", MPV_FORMAT_DOUBLE, &s);
    mpv_set_property(h, "hue", MPV_FORMAT_DOUBLE, &hu);
    mpv_set_property(h, "sharpen", MPV_FORMAT_DOUBLE, &sh);
}

void MpvWallpaperItem::applyAudio() {
    if (!m_owner || !m_owner->handle) {
        return;
    }
    mpv_handle *h = m_owner->handle;
    int mutedFlag = m_muted ? 1 : 0;
    double vol = static_cast<double>(m_volume);
    mpv_set_property(h, "mute", MPV_FORMAT_FLAG, &mutedFlag);
    mpv_set_property(h, "volume", MPV_FORMAT_DOUBLE, &vol);
}

void MpvWallpaperItem::applySpeed() {
    if (!m_owner || !m_owner->handle) {
        return;
    }
    double spd = m_speed;
    mpv_set_property(m_owner->handle, "speed", MPV_FORMAT_DOUBLE, &spd);
}

void MpvWallpaperItem::applyPause() {
    if (m_owner && m_owner->handle) {
        int pauseFlag = m_paused ? 1 : 0;
        mpv_set_property(m_owner->handle, "pause", MPV_FORMAT_FLAG, &pauseFlag);
    }
    setPlaying(!m_paused && !m_released && m_owner && m_owner->handle && !m_source.isEmpty());
    if (!m_paused && !m_released) {
        update();
    }
}

void MpvWallpaperItem::applyHwdec() {
    if (!m_owner || !m_owner->handle) {
        return;
    }
    const QString effective = m_hwdecFallbackTried ? QStringLiteral("no") : m_hwdec;
    mpv_set_property_string(m_owner->handle, "hwdec", effective.toUtf8().constData());
}

void MpvWallpaperItem::setLastError(const QString &error) {
    if (m_lastError != error) {
        m_lastError = error;
        emit lastErrorChanged();
    }
}

void MpvWallpaperItem::setActiveHwdec(const QString &hwdecName) {
    if (m_activeHwdec != hwdecName) {
        m_activeHwdec = hwdecName;
        emit activeHwdecChanged();
    }
}

void MpvWallpaperItem::setPlaying(bool isPlaying) {
    if (m_playing != isPlaying) {
        m_playing = isPlaying;
        emit playingChanged();
    }
}
