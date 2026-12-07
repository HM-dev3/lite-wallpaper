import QtQuick
import QtQuick.Window
import org.kde.plasma.plasmoid
import com.hasib.litewallpaper 1.0

WallpaperItem {
    id: root

    function currentScreenIndex() {
        var screens = Qt.application.screens;
        var name = Screen.name;
        for (var i = 0; i < screens.length; ++i) {
            if (screens[i].name === name) {
                return i;
            }
        }
        return 0;
    }

    function toFileUrl(path) {
        if (!path || path.length === 0) {
            return "";
        }
        if (path.indexOf("://") !== -1) {
            return path;
        }
        return "file://" + path;
    }

    function imageFillMode(fitMode) {
        if (fitMode === "fit") {
            return Image.PreserveAspectFit;
        }
        if (fitMode === "stretch") {
            return Image.Stretch;
        }
        if (fitMode === "center") {
            return Image.Pad;
        }
        return Image.PreserveAspectCrop;
    }

    LiteWallBridge {
        id: bridge
    }

    readonly property var screenEntry: {
        var _tick = bridge.reloadCount;
        return bridge.outputForScreen(Screen.name, currentScreenIndex());
    }

    readonly property bool isActive: Boolean(screenEntry && screenEntry.active)
    readonly property string mediaKind: isActive && screenEntry.kind ? String(screenEntry.kind) : "image"
    readonly property string mediaPath: isActive && screenEntry.path ? String(screenEntry.path) : ""
    readonly property string posterPath: isActive && screenEntry.poster ? String(screenEntry.poster) : ""
    readonly property string fitMode: isActive && screenEntry.fit ? String(screenEntry.fit) : "fill"
    readonly property bool isVideo: isActive && mediaKind === "video" && mediaPath.length > 0
    readonly property bool isPaused: Boolean(isActive && screenEntry.paused)
    readonly property bool isReleased: Boolean(isActive && screenEntry.released)

    readonly property var spanObj: (screenEntry && screenEntry.span) ? screenEntry.span : ({ x: 0.0, y: 0.0, w: 1.0, h: 1.0 })
    readonly property real spanX: Number(spanObj.x !== undefined ? spanObj.x : 0.0)
    readonly property real spanY: Number(spanObj.y !== undefined ? spanObj.y : 0.0)
    readonly property real spanW: Math.max(0.01, Number(spanObj.w !== undefined ? spanObj.w : 1.0))
    readonly property real spanH: Math.max(0.01, Number(spanObj.h !== undefined ? spanObj.h : 1.0))

    readonly property string backdropSource: {
        if (!isActive) {
            return "";
        }
        if (isVideo) {
            return toFileUrl(posterPath);
        }
        return toFileUrl(mediaPath.length > 0 ? mediaPath : posterPath);
    }

    Rectangle {
        anchors.fill: parent
        color: "#0A0A0C"
    }

    Item {
        id: imageViewport
        anchors.fill: parent
        clip: true
        visible: backdropSource.length > 0

        Image {
            id: stillImage
            asynchronous: true
            cache: false
            smooth: true
            source: backdropSource
            fillMode: imageFillMode(fitMode)
            width: imageViewport.width / spanW
            height: imageViewport.height / spanH
            x: -spanX * width
            y: -spanY * height
        }
    }

    MpvWallpaperItem {
        id: mpvView
        anchors.fill: parent
        visible: isVideo && !isReleased
        opacity: framesRendered > 0 ? 1.0 : 0.0
        source: isVideo ? mediaPath : ""
        paused: isPaused || !isVideo
        released: !isVideo || isReleased
        fit: fitMode
        speed: isActive && screenEntry.speed !== undefined ? Number(screenEntry.speed) : 1.0
        fpsCap: isActive && screenEntry.fps_cap !== undefined ? Number(screenEntry.fps_cap) : 0
        brightness: isActive && screenEntry.brightness !== undefined ? Number(screenEntry.brightness) : 0
        contrast: isActive && screenEntry.contrast !== undefined ? Number(screenEntry.contrast) : 0
        saturation: isActive && screenEntry.saturation !== undefined ? Number(screenEntry.saturation) : 0
        hue: isActive && screenEntry.hue !== undefined ? Number(screenEntry.hue) : 0
        sharpness: isActive && screenEntry.sharpness !== undefined ? Number(screenEntry.sharpness) : 0
        muted: isActive && screenEntry.muted !== undefined ? Boolean(screenEntry.muted) : true
        volume: isActive && screenEntry.volume !== undefined ? Number(screenEntry.volume) : 50
        spanCrop: Qt.rect(spanX, spanY, spanW, spanH)
    }
}
