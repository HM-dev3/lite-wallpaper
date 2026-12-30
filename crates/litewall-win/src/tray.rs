//! Runtime-owned notification-area icon and context menu.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICONDATAW_0,
    NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW, SetForegroundWindow,
    TrackPopupMenuEx, MF_GRAYED, MF_SEPARATOR, MF_STRING, WM_NULL,
};

pub const TRAY_CALLBACK: u32 = 0x8000 + 61;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Action {
    Open = 41001,
    PauseResume = 41002,
    Next = 41003,
    Previous = 41004,
    Restore = 41005,
    Exit = 41006,
    MuteToggle = 41007,
    OpenUpdate = 41008,
    OpenWheel = 41009,
    ToggleTaskbar = 41010,
    LockScreen = 41011,
}

pub struct RuntimeTray {
    icon: NOTIFYICONDATAW,
    instance: Option<HINSTANCE>,
    registered: bool,
    registrations: u32,
    attach_in_flight: Arc<AtomicBool>,
    attach_ok: Arc<AtomicBool>,
    attach_done: Arc<AtomicBool>,
}

impl Default for RuntimeTray {
    fn default() -> Self {
        Self::new()
    }
}

fn set_wide_buf<const N: usize>(buf: &mut [u16; N], text: &str) {
    *buf = [0; N];
    for (index, unit) in text.encode_utf16().take(N - 1).enumerate() {
        buf[index] = unit;
    }
}

fn set_tip(icon: &mut NOTIFYICONDATAW, text: &str) {
    set_wide_buf(&mut icon.szTip, text);
}

impl RuntimeTray {
    pub fn new() -> Self {
        Self {
            icon: NOTIFYICONDATAW::default(),
            instance: None,
            registered: false,
            registrations: 0,
            attach_in_flight: Arc::new(AtomicBool::new(false)),
            attach_ok: Arc::new(AtomicBool::new(false)),
            attach_done: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn attach(&mut self, window: HWND, instance: HINSTANCE) {
        if self.registered && self.icon.hWnd != window && !self.icon.hWnd.0.is_null() {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.icon);
            }
            self.registered = false;
        }
        self.instance = Some(instance);
        self.icon.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        self.icon.hWnd = window;
        self.icon.uID = 1;
        self.icon.uFlags = windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(
            NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0 | NIF_SHOWTIP.0,
        );
        self.icon.uCallbackMessage = TRAY_CALLBACK;
        self.icon.hIcon = crate::icon::load_app_icons(instance).1;
        set_tip(&mut self.icon, "Lite Wallpaper \u{00b7} Open controls");
        self.recreate();
    }

    pub fn recreate(&mut self) {
        if self.icon.hWnd.0.is_null() {
            return;
        }
        if self.registered {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.icon);
            }
        }
        self.registered = unsafe { Shell_NotifyIconW(NIM_ADD, &self.icon) }.as_bool();
        if self.registered {
            self.registrations += 1;
            self.icon.Anonymous = NOTIFYICONDATAW_0 {
                uVersion: NOTIFYICON_VERSION_4,
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &self.icon);
            }
        }
    }

    pub fn attach_async(&mut self, window: HWND, instance: HINSTANCE) {
        if self.registered
            || self.attach_ok.load(Ordering::Acquire)
            || self.attach_in_flight.load(Ordering::Acquire)
        {
            return;
        }
        self.instance = Some(instance);
        self.icon.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        self.icon.hWnd = window;
        self.icon.uID = 1;
        self.icon.uFlags = windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(
            NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0 | NIF_SHOWTIP.0,
        );
        self.icon.uCallbackMessage = TRAY_CALLBACK;
        self.icon.hIcon = crate::icon::load_app_icons(instance).1;
        set_tip(&mut self.icon, "Lite Wallpaper \u{00b7} Open controls");

        let hwnd_raw = window.0 as isize;
        let icon_raw = self.icon.hIcon.0 as isize;
        let in_flight = Arc::clone(&self.attach_in_flight);
        let ok_flag = Arc::clone(&self.attach_ok);
        let done_flag = Arc::clone(&self.attach_done);
        in_flight.store(true, Ordering::Release);
        done_flag.store(false, Ordering::Release);

        let spawned = std::thread::Builder::new()
            .name("litewall-tray-attach".into())
            .spawn(move || {
                struct ClearInFlight(Arc<AtomicBool>);
                impl Drop for ClearInFlight {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::Release);
                    }
                }
                let _guard = ClearInFlight(in_flight);
                let mut data = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: HWND(hwnd_raw as *mut _),
                    uID: 1,
                    uFlags: windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(
                        NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0 | NIF_SHOWTIP.0,
                    ),
                    uCallbackMessage: TRAY_CALLBACK,
                    hIcon: windows::Win32::UI::WindowsAndMessaging::HICON(icon_raw as *mut _),
                    ..Default::default()
                };
                set_tip(&mut data, "Lite Wallpaper \u{00b7} Open controls");
                let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool();
                if ok {
                    data.Anonymous = NOTIFYICONDATAW_0 {
                        uVersion: NOTIFYICON_VERSION_4,
                    };
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
                    }
                }
                ok_flag.store(ok, Ordering::Release);
                done_flag.store(true, Ordering::Release);
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_NULL,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            });
        if spawned.is_err() {
            self.attach_in_flight.store(false, Ordering::Release);
            self.recreate();
        }
    }

    pub fn poll_async_attach(&mut self) -> bool {
        if self.attach_done.swap(false, Ordering::AcqRel)
            && self.attach_ok.load(Ordering::Acquire)
            && !self.registered
        {
            self.registered = true;
            self.registrations += 1;
            return true;
        }
        false
    }

    pub fn remove(&mut self) {
        if !self.icon.hWnd.0.is_null() {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.icon);
            }
        }
        self.registered = false;
        self.attach_ok.store(false, Ordering::Release);
        self.attach_done.store(false, Ordering::Release);
        self.icon.hWnd = HWND::default();
    }

    pub fn tooltip(&mut self, paused: bool) {
        if !self.registered {
            return;
        }
        set_tip(
            &mut self.icon,
            if paused {
                "Lite Wallpaper \u{00b7} Paused"
            } else {
                "Lite Wallpaper \u{00b7} Open controls"
            },
        );
        self.icon.uFlags =
            windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(NIF_TIP.0 | NIF_SHOWTIP.0);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.icon);
        }
        self.icon.uFlags = windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(
            NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0 | NIF_SHOWTIP.0,
        );
    }

    pub fn notify_update(&mut self, version_short: &str, notes: &str, details: &[String]) {
        if !self.registered || self.icon.hWnd.0.is_null() {
            return;
        }
        let title = format!("Lite Wallpaper {version_short} is available");
        let body = format_update_balloon(notes, details);
        self.notify_notice(&title, &body);
    }

    pub fn notify_notice(&mut self, title: &str, body: &str) {
        if !self.registered || self.icon.hWnd.0.is_null() {
            return;
        }
        set_wide_buf(&mut self.icon.szInfoTitle, title);
        set_wide_buf(&mut self.icon.szInfo, body);
        self.icon.dwInfoFlags = NIIF_INFO;
        self.icon.uFlags =
            windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(NIF_INFO.0 | NIF_SHOWTIP.0);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.icon);
        }
        self.icon.szInfoTitle = [0; 64];
        self.icon.szInfo = [0; 256];
        self.icon.uFlags = windows::Win32::UI::Shell::NOTIFY_ICON_DATA_FLAGS(
            NIF_MESSAGE.0 | NIF_ICON.0 | NIF_TIP.0 | NIF_SHOWTIP.0,
        );
    }

    pub fn menu(&mut self, paused: bool, muted: bool, playlist: bool) -> u32 {
        self.menu_with_hotkeys(paused, muted, playlist, false)
    }

    pub fn menu_with_hotkeys(
        &mut self,
        paused: bool,
        muted: bool,
        playlist: bool,
        hotkeys: bool,
    ) -> u32 {
        self.menu_with_options(paused, muted, playlist, hotkeys, None)
    }

    pub fn menu_with_options(
        &mut self,
        paused: bool,
        muted: bool,
        playlist: bool,
        hotkeys: bool,
        update_version: Option<&str>,
    ) -> u32 {
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return 0;
        };
        let add = |text: &str, id: Action, enabled: bool| {
            let wide = crate::strings::to_wide(text);
            let flags = if enabled {
                MF_STRING
            } else {
                MF_STRING | MF_GRAYED
            };
            let _ = unsafe {
                AppendMenuW(
                    menu,
                    flags,
                    id as usize,
                    windows::core::PCWSTR(wide.as_ptr()),
                )
            };
        };
        add("Open Lite Wallpaper", Action::Open, true);
        add("Open App Wheel", Action::OpenWheel, true);
        add(
            if hotkeys {
                "Live Lock Screen\tCtrl+Alt+L"
            } else {
                "Live Lock Screen"
            },
            Action::LockScreen,
            true,
        );
        if let Some(version) = update_version {
            add(
                &format!("Update available (v{version}) — What's new..."),
                Action::OpenUpdate,
                true,
            );
        }
        let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null()) };
        add(
            if paused {
                if hotkeys { "Resume\tCtrl+Alt+P" } else { "Resume" }
            } else if hotkeys {
                "Pause\tCtrl+Alt+P"
            } else {
                "Pause"
            },
            Action::PauseResume,
            true,
        );
        add(
            if muted {
                if hotkeys { "Unmute audio\tCtrl+Alt+M" } else { "Unmute audio" }
            } else if hotkeys {
                "Mute audio\tCtrl+Alt+M"
            } else {
                "Mute audio"
            },
            Action::MuteToggle,
            true,
        );
        add(
            if hotkeys {
                "Next wallpaper\tCtrl+Alt+Right"
            } else {
                "Next wallpaper"
            },
            Action::Next,
            playlist,
        );
        add(
            if hotkeys {
                "Previous wallpaper\tCtrl+Alt+Left"
            } else {
                "Previous wallpaper"
            },
            Action::Previous,
            playlist,
        );
        let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null()) };
        add("Stop && restore", Action::Restore, true);
        add("Exit Lite Wallpaper", Action::Exit, true);
        let mut point = windows::Win32::Foundation::POINT::default();
        let _ = unsafe { GetCursorPos(&mut point) };
        unsafe {
            let _ = SetForegroundWindow(self.icon.hWnd);
        }
        let command = unsafe {
            TrackPopupMenuEx(
                menu,
                0x0100 | 0x0080 | 0x0002, // TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON
                point.x,
                point.y,
                self.icon.hWnd,
                None,
            )
        };
        unsafe {
            let _ = PostMessageW(Some(self.icon.hWnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
        }
        command.0 as u32
    }

    pub fn registered(&self) -> bool {
        self.registered || self.attach_ok.load(Ordering::Acquire)
    }

    pub fn registrations(&self) -> u32 {
        self.registrations
    }

    pub fn window(&self) -> HWND {
        self.icon.hWnd
    }

    pub fn instance(&self) -> Option<HINSTANCE> {
        self.instance
    }
}

impl Drop for RuntimeTray {
    fn drop(&mut self) {
        self.remove();
    }
}

pub fn is_open_event(lparam: LPARAM) -> bool {
    let event = (lparam.0 as u32) & 0xFFFF;
    // Under NOTIFYICON_VERSION_4, Windows sends NIN_SELECT alongside WM_LBUTTONUP;
    // handling both would double-open the control window.
    event == NIN_SELECT
        || event == 1025 // NIN_KEYSELECT
        || event == windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK
}

pub fn is_menu_event(lparam: LPARAM) -> bool {
    let event = (lparam.0 as u32) & 0xFFFF;
    // Under NOTIFYICON_VERSION_4, Windows sends WM_CONTEXTMENU after WM_RBUTTONUP.
    event == windows::Win32::UI::WindowsAndMessaging::WM_CONTEXTMENU
}

pub fn is_balloon_click_event(lparam: LPARAM) -> bool {
    let event = (lparam.0 as u32) & 0xFFFF;
    event == 1029 // NIN_BALLOONUSERCLICK
}

pub(crate) fn format_update_balloon(notes: &str, details: &[String]) -> String {
    const MAX_LEN: usize = 248;
    const FOOTER: &str = "\nClick to see changes & update.";
    let lead = notes.trim();
    if lead.is_empty() && details.is_empty() {
        return "Click to see what's new & update.".to_string();
    }
    let mut body = String::new();
    if !lead.is_empty() {
        body.push_str(lead);
    }
    for item in details.iter().take(2) {
        let item = item.trim();
        if item.is_empty() || item.eq_ignore_ascii_case(lead) {
            continue;
        }
        let line = if body.is_empty() {
            format!("• {item}")
        } else {
            format!("\n• {item}")
        };
        if body.encode_utf16().count() + line.encode_utf16().count() + FOOTER.len() <= MAX_LEN {
            body.push_str(&line);
        }
    }
    if body.encode_utf16().count() + FOOTER.len() <= MAX_LEN {
        body.push_str(FOOTER);
        return body;
    }
    let max_lead = MAX_LEN.saturating_sub(FOOTER.len() + 3);
    let mut clipped: String = lead.chars().take(max_lead).collect();
    if let Some(sp) = clipped.rfind(' ') {
        if sp >= max_lead / 2 {
            clipped.truncate(sp);
        }
    }
    format!(
        "{}...{FOOTER}",
        clipped.trim_end_matches([' ', '.', ',', ';', ':'])
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_update_balloon_stays_bounded_and_includes_highlights() {
        let msg = format_update_balloon(
            "Major performance & visual upgrade!",
            &[
                "Adaptive Engine reduces CPU on older devices".into(),
                "Smooth GPU Crossfade & 31 Widgets".into(),
            ],
        );
        assert!(msg.encode_utf16().count() <= 255);
        assert!(msg.contains("Adaptive Engine"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v302_fits_budget_and_mentions_both_fixes() {
        let msg = format_update_balloon(
            "Bug-Fix Update: Live Video Playback & Windows 10 Taskbar Fixes",
            &[
                "Fixed live video & image startup when static wallpaper fails (#16).".into(),
                "Fixed black Windows 10 taskbar; all glass styles now work (#19).".into(),
                "Stored posters locally in AppData to avoid OneDrive & Spotlight blocks.".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("#16"));
        assert!(msg.contains("#19"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v303_fits_budget_and_mentions_update_link_fix() {
        let msg = format_update_balloon(
            "Bug-Fix Update: Update Link Fix, Live Video & Windows 10 Taskbar",
            &[
                "Fixed Update button opening raw GitHub API JSON instead of release page.".into(),
                "Auto-heals cached update links so tray and Studio open GitHub Releases.".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("raw GitHub API JSON"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v304_fits_budget_and_mentions_key_fixes() {
        let msg = format_update_balloon(
            "Bug-Fix Update: GPU Crash Guard, Start Menu, Taskbar & Update Fixes",
            &[
                "Added GPU driver crash guard with persisted Safe GPU Mode (#31).".into(),
                "Fixed white rectangle artifact on Windows 11 transparent taskbar (#20).".into(),
                "Fixed Start Menu shrinking after closing Phone Link companion (#28).".into(),
                "Fixed Update button & seamless in-place upgrades without uninstall (#27).".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("#31"));
        assert!(msg.contains("#20"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v403_fits_budget_and_mentions_key_fixes() {
        let msg = format_update_balloon(
            "Fast Boot, Dynamic Island Brightness Sync, Taskbar Attach & Start Menu Fixes!",
            &[
                "Win11 Taskbar Attach Fix (#45): Removed false Windhawk pause; scans all XAML slots & falls back.".into(),
                "Faster Boot & Instant Island: Non-blocking tray + ACL fix cut boot to ~0.6s; Island starts right away.".into(),
                "Dynamic Island Brightness Sync: Real-time Windows/Fn-key sync, live OSD & 0-100% slider control.".into(),
                "Unified Taskbar & Start (v34/v29): Fixed pill anchoring, missing power buttons & height clipping.".into(),
                "Lock Screen Live Standby: Fixed HUD bleed over live lock screen & clarified Win+L vs Ctrl+Alt+L.".into(),
                "Script-Free Packaging: Zero .cmd/.ps1 scripts with verified Setup & native --uninstall.".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("#45"));
        assert!(msg.contains("Brightness Sync"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v410_fits_budget_and_mentions_key_features() {
        let msg = format_update_balloon(
            "Liquid Glass File Explorer & Panels, 70x Lower Idle CPU, Reworked Taskbar & Instant Boot!",
            &[
                "Liquid Glass File Explorer: Seamless frosted titlebar, adjustable blur, segmented drives & icon pills.".into(),
                "Liquid Glass Panels: Pure Liquid Glass Notification Center & Quick Settings with real 0-40px blur.".into(),
                "70x Lower Idle CPU & 21 MB RAM: Tightened Island redraws, PLM standby & 8.6x faster shell startup.".into(),
                "Reworked Taskbar Glass (v43): True concave Notch, frosted Tiles, zero-jitter SmoothIslands & dark ink.".into(),
                "Instant Boot & Low-End Ready: Locked curated defaults, hidden lock-svc launch & legacy PC support.".into(),
                "Studio Polish: Real vector social icons, Explorer & Panels tabs, overflow fix & deduped library.".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("Liquid Glass"));
        assert!(msg.contains("70x") || msg.contains("File Explorer"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v411_fits_budget_and_mentions_key_fixes() {
        let msg = format_update_balloon(
            "Startup Fix, Redesigned Island Hub, Auto-Snap Widgets, Mond Clock & CI Builds!",
            &[
                "Startup Fix (#80): Priority-7 retry, HKCU Run fallback & graceful Setup on access denied.".into(),
                "Redesigned Island Hub (#81): Labeled full-width pill tab bar & Focus timer tab toggle.".into(),
                "Widget Auto-Snap (#79): Per-widget X/Y start, center & end snap with live guide lines.".into(),
                "Mond Rainmeter Clock (#77): #73 Anurati-style geometric vector clock with 12h/24h mode.".into(),
                "CI-Built Releases (#78): Packages built by public GitHub Actions with SHA-256 CI logs.".into(),
                "Clean Repo & Polish: Removed Telegram links, fixed main CI & idempotent Setup ACLs.".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("#80") || msg.contains("Island Hub"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v412_fits_budget_and_mentions_key_fixes() {
        let msg = format_update_balloon(
            "Bulk Folder Import, Island Hover Fix, Fullscreen, Widgets, Explorer & Light Mode!",
            &[
                "Bulk Folder Import (#82): + Folder recursive scan, IFileOpenDialog multi-select & 2,048-item limit.".into(),
                "Island Hover & Controls (#91): Fixes fast-sweep lockout; Controls tab drives active media playback.".into(),
                "Fullscreen & Windhawk (#84, #85, #88): Auto-hide F11 Chromium detection & stops false Windhawk pauses.".into(),
                "Widgets Quote & Reset Fix (#83, #90): Real keyboard focus, corrupt backup & safe preset switches.".into(),
                "Explorer & Panels Glass (#87, #91): Details Pane, split pills, flyouts, drag-drop & Start burst fix.".into(),
                "Studio Light Mode & Snowfall (#85): Monochrome Dark/Light Studio theme toggle & Snowfall defaults OFF.".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("#82") || msg.contains("Island"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v413_fits_budget_and_mentions_key_fixes() {
        let msg = format_update_balloon(
            "WinRust / 3rd-Party Explorer Fix, Transparent Flyouts & Premium Island Hub!",
            &[
                "3rd-Party Explorer & WinRust Fix (#93): Stops DCOM hangs when Explorer is replaced; adds WinRust support.".into(),
                "Bounded IPC & Studio Timeouts (#93): Wall-clock polling deadlines prevent Studio UI lockups on slow shells.".into(),
                "DisplayConfig Fallback & Smart Polling (#93): Maps monitors without Explorer COM; slows absent-shell polls.".into(),
                "Transparent Hidden-Icons Overflow (TAP v47): Pure Liquid Glass overflow flyout with zero opaque DWM frame.".into(),
                "Transparent Language Switcher (TAP v47): Liquid Glass InputSwitcher & Win+Space with safe tray-thread guard.".into(),
                "Redesigned Dynamic Island Hub: Crisp monochrome Media, Shelf, Focus, Controls & System pages with vector UI.".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("WinRust") || msg.contains("#93") || msg.contains("Island"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn format_update_balloon_v414_fits_budget_and_mentions_key_fixes() {
        let msg = format_update_balloon(
            "Quick Settings Split Pills, Taskbar Hover/Contrast, Win10 Fix & Instant Glass Explorer!",
            &[
                "Quick Settings Split Pills (#98): 0px Wi-Fi & Bluetooth inner seam across pill, rounded & square.".into(),
                "Taskbar Hover Orb Fix (#98): Removes circular orbs on app icons & Start button across all styles.".into(),
                "Taskbar Contrast & Win10 (#96, #97): Light/dark icon fonts and Win10 border/acrylic fix.".into(),
                "Start Menu Recovery Fix (#96): Fixes overlay flapping after Explorer restart via burst reapply.".into(),
                "Instant Glass File Explorer (#96): Fast WinUI attach on open; removes header bar & separator.".into(),
                "Explorer Text Contrast (#96): Crisp alpha-preserving ink across nav tree, list & caption.".into(),
            ],
        );
        assert!(
            msg.encode_utf16().count() <= 248,
            "balloon too long: {} units\n{msg}",
            msg.encode_utf16().count()
        );
        assert!(msg.contains("#98") || msg.contains("#96") || msg.contains("Explorer"));
        assert!(msg.contains("Click to see changes & update."));
    }

    #[test]
    fn version4_tray_events_do_not_double_fire() {
        assert!(!is_open_event(LPARAM(
            windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP as isize
        )));
        assert!(is_open_event(LPARAM(NIN_SELECT as isize)));
        assert!(!is_menu_event(LPARAM(
            windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP as isize
        )));
        assert!(is_menu_event(LPARAM(
            windows::Win32::UI::WindowsAndMessaging::WM_CONTEXTMENU as isize
        )));
    }

    #[test]
    fn poll_async_attach_promotes_registered_and_count() {
        let mut tray = RuntimeTray::new();
        assert!(!tray.registered());
        assert_eq!(tray.registrations(), 0);
        assert!(!tray.poll_async_attach());

        tray.attach_ok.store(true, Ordering::Release);
        tray.attach_done.store(true, Ordering::Release);
        assert!(tray.registered());
        assert!(tray.poll_async_attach());
        assert_eq!(tray.registrations(), 1);
        assert!(!tray.poll_async_attach());
        assert_eq!(tray.registrations(), 1);

        tray.remove();
        assert!(!tray.registered());
        assert!(!tray.attach_ok.load(Ordering::Acquire));
        assert!(!tray.attach_done.load(Ordering::Acquire));
    }
}
