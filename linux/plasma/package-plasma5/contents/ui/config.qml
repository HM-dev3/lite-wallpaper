import QtQuick 2.15
import QtQuick.Controls 2.15 as QQC2
import QtQuick.Layouts 1.15

ColumnLayout {
    spacing: 12

    QQC2.Label {
        Layout.fillWidth: true
        wrapMode: Text.WordWrap
        text: "Lite Wallpaper renders your active video or image wallpaper directly inside KDE Plasma with automatic pause, fullscreen release, audio-duck, and multi-monitor layouts."
    }

    QQC2.Label {
        Layout.fillWidth: true
        wrapMode: Text.WordWrap
        opacity: 0.75
        text: "Open the Lite Wallpaper app or click its system tray icon to customize wallpapers, Day/Night switching, display modes, and color filters."
    }
}
