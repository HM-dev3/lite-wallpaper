(function () {
    "use strict";

    var DBUS_SERVICE = "com.hasib.LiteWallpaper";
    var DBUS_PATH = "/Watcher";
    var DBUS_IFACE = "com.hasib.LiteWallpaper.Watcher";

    function windowList() {
        if (typeof workspace.windowList === "function") {
            return workspace.windowList();
        }
        if (typeof workspace.clientList === "function") {
            return workspace.clientList();
        }
        return [];
    }

    function activeWin() {
        if (workspace.activeWindow !== undefined) {
            return workspace.activeWindow;
        }
        return workspace.activeClient;
    }

    function isShellSurface(w) {
        if (!w) {
            return true;
        }
        if (w.desktopWindow || w.dock || w.popupWindow || w.notification || w.onScreenDisplay || w.specialWindow) {
            return true;
        }
        var cls = String(w.resourceClass || "").toLowerCase();
        if (cls === "plasmashell" || cls === "krunner" || cls === "kscreenlocker_greet") {
            return true;
        }
        return false;
    }

    function isOnCurrentDesktop(w) {
        if (w.onAllDesktops) {
            return true;
        }
        if (w.desktops !== undefined && workspace.currentDesktop !== undefined) {
            if (w.desktops.length === 0) {
                return true;
            }
            return w.desktops.indexOf(workspace.currentDesktop) !== -1;
        }
        if (w.desktop !== undefined && workspace.currentDesktop !== undefined) {
            return w.desktop === workspace.currentDesktop || w.desktop === -1;
        }
        return true;
    }

    function isOnCurrentActivity(w) {
        if (!w.activities || w.activities.length === 0 || !workspace.currentActivity) {
            return true;
        }
        return w.activities.indexOf(workspace.currentActivity) !== -1;
    }

    function winRect(w) {
        return w.frameGeometry !== undefined ? w.frameGeometry : w.geometry;
    }

    function screenNameForWindow(w) {
        if (w.output && w.output.name) {
            return String(w.output.name);
        }
        if (w.screen !== undefined) {
            var screens = workspace.screens || [];
            if (w.screen >= 0 && w.screen < screens.length && screens[w.screen].name) {
                return String(screens[w.screen].name);
            }
            return String(w.screen);
        }
        return "";
    }

    function overlapArea(a, b) {
        var x1 = Math.max(a.x, b.x);
        var y1 = Math.max(a.y, b.y);
        var x2 = Math.min(a.x + a.width, b.x + b.width);
        var y2 = Math.min(a.y + a.height, b.y + b.height);
        if (x2 <= x1 || y2 <= y1) {
            return 0;
        }
        return (x2 - x1) * (y2 - y1);
    }

    function collectScreens() {
        var out = [];
        if (workspace.screens && workspace.screens.length > 0) {
            for (var i = 0; i < workspace.screens.length; ++i) {
                var s = workspace.screens[i];
                out.push({
                    name: String(s.name || ("screen-" + i)),
                    geometry: s.geometry
                });
            }
        }
        if (out.length === 0) {
            out.push({
                name: "__all__",
                geometry: workspace.virtualScreenGeometry || { x: 0, y: 0, width: 1920, height: 1080 }
            });
        }
        return out;
    }

    function reportAllScreens() {
        if (typeof callDBus !== "function") {
            return;
        }
        var windows = windowList();
        var active = activeWin();
        var focusedApp = "";
        var anyFocused = false;
        if (active && !isShellSurface(active) && !active.minimized) {
            anyFocused = true;
            focusedApp = String(active.resourceClass || active.caption || "");
        }

        var screens = collectScreens();
        for (var i = 0; i < screens.length; ++i) {
            var scr = screens[i];
            var sg = scr.geometry;
            var screenArea = sg && sg.width > 0 && sg.height > 0 ? sg.width * sg.height : 1;
            var fullscreen = false;
            var covered = false;
            var visibleApps = [];

            for (var j = 0; j < windows.length; ++j) {
                var w = windows[j];
                if (isShellSurface(w) || w.minimized) {
                    continue;
                }
                if (!isOnCurrentDesktop(w) || !isOnCurrentActivity(w)) {
                    continue;
                }
                var wName = screenNameForWindow(w);
                if (scr.name !== "__all__" && wName.length > 0 && wName !== scr.name) {
                    continue;
                }
                var appId = String(w.resourceClass || w.caption || "");
                if (appId.length > 0 && visibleApps.indexOf(appId) === -1) {
                    visibleApps.push(appId);
                }
                var r = winRect(w);
                if (!r) {
                    continue;
                }
                var coveredRatio = sg ? (overlapArea(r, sg) / screenArea) : 0;
                if (w.fullScreen || coveredRatio >= 0.99) {
                    fullscreen = true;
                    covered = true;
                } else if (coveredRatio >= 0.85) {
                    covered = true;
                }
            }

            var payload = JSON.stringify({
                screen: scr.name,
                fullscreen: fullscreen,
                covered: covered,
                focused_app: focusedApp,
                visible_apps: visibleApps,
                any_window_focused: anyFocused
            });

            try {
                callDBus(DBUS_SERVICE, DBUS_PATH, DBUS_IFACE, "ReportState", payload);
            } catch (_err) {
            }
        }
    }

    function attachWindow(w) {
        if (!w || w.__litewallAttached) {
            return;
        }
        w.__litewallAttached = true;
        var notify = function () { reportAllScreens(); };
        if (w.fullScreenChanged) w.fullScreenChanged.connect(notify);
        if (w.minimizedChanged) w.minimizedChanged.connect(notify);
        if (w.frameGeometryChanged) w.frameGeometryChanged.connect(notify);
        if (w.outputChanged) w.outputChanged.connect(notify);
        if (w.screenChanged) w.screenChanged.connect(notify);
        if (w.windowClassChanged) w.windowClassChanged.connect(notify);
        if (w.desktopsChanged) w.desktopsChanged.connect(notify);
        if (w.activitiesChanged) w.activitiesChanged.connect(notify);
    }

    if (workspace.windowAdded) {
        workspace.windowAdded.connect(function (w) {
            attachWindow(w);
            reportAllScreens();
        });
    } else if (workspace.clientAdded) {
        workspace.clientAdded.connect(function (w) {
            attachWindow(w);
            reportAllScreens();
        });
    }

    if (workspace.windowRemoved) {
        workspace.windowRemoved.connect(reportAllScreens);
    } else if (workspace.clientRemoved) {
        workspace.clientRemoved.connect(reportAllScreens);
    }

    if (workspace.windowActivated) {
        workspace.windowActivated.connect(reportAllScreens);
    } else if (workspace.clientActivated) {
        workspace.clientActivated.connect(reportAllScreens);
    }

    if (workspace.currentDesktopChanged) {
        workspace.currentDesktopChanged.connect(reportAllScreens);
    }
    if (workspace.screensChanged) {
        workspace.screensChanged.connect(reportAllScreens);
    }

    var existing = windowList();
    for (var k = 0; k < existing.length; ++k) {
        attachWindow(existing[k]);
    }
    reportAllScreens();
})();
