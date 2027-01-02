//! Opaque-geometry coverage proof over live desktop windows. Windows-specific
//! observation only; all union math is in `litewall_core::coverage`.

use crate::desktop::Topology;
use crate::handles::OwnedHandle;
use litewall_core::coverage::{
    area, classify, clip, event_action as classify_event, filter, sufficient, Candidate,
    CoverageResult, EventAction, EventFacts, Filter, Rect, State, RECTANGLE_LIMIT, WINDOW_LIMIT,
};
use litewall_core::host::backdrop_is_uncertain;
use litewall_core::{Error, Result};
use std::collections::HashSet;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, WAIT_TIMEOUT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_SYSTEMBACKDROP_TYPE,
};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, GetWindowRgn, HGDIOBJ, HRGN};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessTimes, OpenProcess, WaitForSingleObject,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetDesktopWindow, GetTopWindow, GetWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, GA_ROOT, GWL_EXSTYLE,
    GWL_STYLE, GW_HWNDNEXT, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT, WS_THICKFRAME,
};

#[derive(Debug, Clone, Default)]
pub struct CoverageSnapshot {
    pub result: CoverageResult,
    pub visited: u32,
    pub uncertain: u32,
    pub anchor: bool,
    pub complete: bool,
    pub snapshot_us: f64,
    pub union_us: f64,
    pub reason: String,
}

impl CoverageSnapshot {
    pub fn uninitialized() -> Self {
        Self {
            reason: "uninitialized".into(),
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Identity {
    hwnd: HWND,
    pid: u32,
    thread: u32,
    style: isize,
    extended: isize,
    bounds: Rect,
}

struct Pin {
    handle: OwnedHandle,
    pid: u32,
    birth: u64,
    has_synchronize: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct Helper {
    hwnd: HWND,
    pid: u32,
    thread: u32,
}

pub struct CoverageClassifier {
    witnesses: Vec<Identity>,
    pins: Vec<Pin>,
    helpers: [Helper; 256],
    helper_next: usize,
    visited: Vec<HWND>,
    visited_set: HashSet<isize>,
    candidates: Vec<Identity>,
    rectangles: Vec<Rect>,
    region: HRGN,
}

impl Drop for CoverageClassifier {
    fn drop(&mut self) {
        self.clear_witnesses();
        if !self.region.0.is_null() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.region.0));
            }
        }
    }
}

impl CoverageClassifier {
    pub fn new() -> Result<Self> {
        let region = unsafe { CreateRectRgn(0, 0, 0, 0) };
        if region.0.is_null() {
            return Err(Error::new("coverage region scratch"));
        }
        Ok(Self {
            witnesses: Vec::with_capacity(RECTANGLE_LIMIT),
            pins: Vec::new(),
            helpers: [Helper::default(); 256],
            helper_next: 0,
            visited: Vec::with_capacity(WINDOW_LIMIT),
            visited_set: HashSet::with_capacity(128),
            candidates: Vec::with_capacity(RECTANGLE_LIMIT),
            rectangles: Vec::with_capacity(RECTANGLE_LIMIT),
            region,
        })
    }

    pub fn clear_witnesses(&mut self) {
        self.witnesses.clear();
        self.pins.clear();
    }

    pub fn witness_count(&self) -> usize {
        self.witnesses.len()
    }

    pub fn witness_bytes() -> usize {
        RECTANGLE_LIMIT * (std::mem::size_of::<Identity>() + std::mem::size_of::<Pin>())
    }

    pub fn witness_record_bytes() -> usize {
        std::mem::size_of::<Identity>()
    }

    pub fn scratch_bytes() -> usize {
        WINDOW_LIMIT * std::mem::size_of::<HWND>()
            + RECTANGLE_LIMIT * std::mem::size_of::<Identity>()
            + RECTANGLE_LIMIT * std::mem::size_of::<Rect>()
    }

    fn class_is_shell_or_empty(hwnd: HWND) -> (bool, bool) {
        let mut buffer = [0u16; 128];
        let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
        if length <= 0 {
            return (false, true);
        }
        let slice = &buffer[..length as usize];
        let eq_ascii = |target: &str| {
            slice.len() == target.len()
                && slice
                    .iter()
                    .zip(target.bytes())
                    .all(|(&w, b)| w == u16::from(b))
        };
        let is_shell = eq_ascii("Progman")
            || eq_ascii("WorkerW")
            || eq_ascii("SHELLDLL_DefView")
            || eq_ascii("Shell_TrayWnd")
            || eq_ascii("Shell_SecondaryTrayWnd")
            || eq_ascii("tooltips_class32")
            || eq_ascii("LiteWallpaperControl")
            || eq_ascii("topbar")
            || eq_ascii("#32768");
        (is_shell, false)
    }

    fn styles(hwnd: HWND) -> Option<(isize, isize)> {
        unsafe {
            windows::Win32::Foundation::SetLastError(windows::Win32::Foundation::WIN32_ERROR(0));
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            if style == 0 && windows::Win32::Foundation::GetLastError().0 != 0 {
                return None;
            }
            windows::Win32::Foundation::SetLastError(windows::Win32::Foundation::WIN32_ERROR(0));
            let extended = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            if extended == 0 && windows::Win32::Foundation::GetLastError().0 != 0 {
                return None;
            }
            Some((style, extended))
        }
    }

    fn backdrop_uncertain(hwnd: HWND) -> bool {
        let mut backdrop = 0u32;
        let status = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                &mut backdrop as *mut _ as *mut core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            )
        };
        let code = match status {
            Ok(()) => 0,
            Err(error) => error.code().0,
        };
        backdrop_is_uncertain(code, backdrop)
    }

    fn noredirection_bitmap_allowed(hwnd: HWND, style: isize, extended: isize) -> bool {
        if extended
            & (WS_EX_LAYERED.0 as isize
                | WS_EX_TRANSPARENT.0 as isize
                | WS_EX_TOOLWINDOW.0 as isize)
            != 0
        {
            return false;
        }
        if extended & WS_EX_NOREDIRECTIONBITMAP.0 as isize == 0 {
            return true;
        }
        (style & WS_CAPTION.0 as isize != 0)
            && unsafe { IsZoomed(hwnd) }.as_bool()
            && !Self::backdrop_uncertain(hwnd)
    }

    fn anchor(&self, topology: &Topology, host: HWND) -> bool {
        if host.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(topology.host_parent, Some(&mut pid));
        }
        !host.0.is_null()
            && unsafe { IsWindow(Some(host)) }.as_bool()
            && unsafe { GetAncestor(host, GA_ROOT) } == topology.host_parent
            && pid == topology.pid
            && unsafe { IsWindow(Some(topology.defview)) }.as_bool()
    }

    fn metadata(&self, item: &Identity) -> bool {
        if item.hwnd.0.is_null() || !unsafe { IsWindow(Some(item.hwnd)) }.as_bool() {
            return false;
        }
        let mut pid = 0u32;
        let thread = unsafe { GetWindowThreadProcessId(item.hwnd, Some(&mut pid)) };
        if thread != item.thread
            || pid != item.pid
            || unsafe { GetAncestor(item.hwnd, GA_ROOT) } != item.hwnd
            || !unsafe { IsWindowVisible(item.hwnd) }.as_bool()
            || unsafe { IsIconic(item.hwnd) }.as_bool()
            || crate::desktop::is_desktop_shell_overlay(item.hwnd)
        {
            return false;
        }
        let Some((style, extended)) = Self::styles(item.hwnd) else {
            return false;
        };
        if style != item.style
            || extended != item.extended
            || !Self::noredirection_bitmap_allowed(item.hwnd, style, extended)
        {
            return false;
        }
        let mut cloak = 0u32;
        if unsafe {
            DwmGetWindowAttribute(
                item.hwnd,
                DWMWA_CLOAKED,
                &mut cloak as *mut _ as *mut core::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            )
        }
        .is_err()
            || cloak != 0
        {
            return false;
        }
        let mut bounds = windows::Win32::Foundation::RECT::default();
        if unsafe {
            DwmGetWindowAttribute(
                item.hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut bounds as *mut _ as *mut core::ffi::c_void,
                std::mem::size_of::<windows::Win32::Foundation::RECT>() as u32,
            )
        }
        .is_err()
            || Rect::new(bounds.left, bounds.top, bounds.right, bounds.bottom) != item.bounds
            || unsafe { GetWindowRgn(item.hwnd, self.region) }.0 != 0
            || Self::backdrop_uncertain(item.hwnd)
            || (style & (WS_CAPTION.0 as isize | WS_THICKFRAME.0 as isize) != 0
                && !unsafe { IsZoomed(item.hwnd) }.as_bool())
        {
            return false;
        }
        // Pins prevent PID recycling. A public HWND incarnation token does not exist.
        const STILL_ACTIVE_CODE: u32 = 259;
        for pin in &self.pins {
            if pin.pid == pid {
                let alive = if pin.has_synchronize {
                    (unsafe { WaitForSingleObject(pin.handle.get(), 0) }) == WAIT_TIMEOUT
                } else {
                    let mut exit_code = 0u32;
                    unsafe { GetExitCodeProcess(pin.handle.get(), &mut exit_code) }.is_ok()
                        && exit_code == STILL_ACTIVE_CODE
                };
                if !alive {
                    return false;
                }
                let mut birth = windows::Win32::Foundation::FILETIME::default();
                let mut exit = windows::Win32::Foundation::FILETIME::default();
                let mut kernel = windows::Win32::Foundation::FILETIME::default();
                let mut user = windows::Win32::Foundation::FILETIME::default();
                if unsafe {
                    GetProcessTimes(
                        pin.handle.get(),
                        &mut birth,
                        &mut exit,
                        &mut kernel,
                        &mut user,
                    )
                }
                .is_err()
                {
                    return false;
                }
                let stamp =
                    (u64::from(birth.dwHighDateTime) << 32) | u64::from(birth.dwLowDateTime);
                return stamp == pin.birth;
            }
        }
        false
    }

    pub fn validate(&mut self, topology: &Topology, host: HWND, target_bounds: Rect) -> bool {
        self.validate_with_threshold(topology, host, target_bounds, 100)
    }

    pub fn validate_with_threshold(
        &mut self,
        topology: &Topology,
        host: HWND,
        target_bounds: Rect,
        threshold_pct: u32,
    ) -> bool {
        if self.witnesses.is_empty() || !self.anchor(topology, host) {
            return false;
        }
        for witness in &self.witnesses {
            if !self.metadata(witness) {
                return false;
            }
        }
        self.visited.clear();
        self.visited_set.clear();
        let mut found_anchor = false;
        let mut found = vec![false; self.witnesses.len()];
        let mut current = unsafe { GetTopWindow(None) }.ok();
        while let Some(hwnd) = current.filter(|value| !value.0.is_null()) {
            if self.visited.len() == WINDOW_LIMIT || !self.visited_set.insert(hwnd.0 as isize) {
                return false;
            }
            self.visited.push(hwnd);
            if hwnd == topology.icon_owner {
                found_anchor = true;
                break;
            }
            for (index, witness) in self.witnesses.iter().enumerate() {
                if hwnd == witness.hwnd {
                    found[index] = true;
                }
            }
            current = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok();
        }
        if !found_anchor {
            return false;
        }
        let mut current = unsafe { GetTopWindow(None) }.ok();
        for hwnd in &self.visited {
            let Some(value) = current.filter(|value| !value.0.is_null()) else {
                return false;
            };
            if value != *hwnd {
                return false;
            }
            current = unsafe { GetWindow(value, GW_HWNDNEXT) }.ok();
        }
        let mut rectangles = Vec::with_capacity(self.witnesses.len());
        for (index, witness) in self.witnesses.iter().enumerate() {
            if !found[index] || !self.metadata(witness) {
                return false;
            }
            rectangles.push(witness.bounds);
        }
        self.anchor(topology, host)
            && area(target_bounds) > 0
            && litewall_core::adaptive::is_effectively_covered(
                classify(&rectangles, target_bounds, false, true),
                threshold_pct,
            )
    }

    pub fn event_action(
        &mut self,
        event: u32,
        hwnd: HWND,
        object: i32,
        child: i32,
        topology: &Topology,
        host: HWND,
    ) -> EventAction {
        let mut facts = EventFacts::default();
        if hwnd.0.is_null() {
            return EventAction::Ignore;
        }
        for witness in &self.witnesses {
            facts.witness |= witness.hwnd == hwnd;
        }
        let desktop = unsafe { GetDesktopWindow() };
        facts.anchor = hwnd == topology.host_parent
            || hwnd == topology.icon_owner
            || hwnd == topology.progman
            || hwnd == topology.defview
            || hwnd == topology.wallpaper_window
            || hwnd == host
            || hwnd == desktop;
        if facts.witness || facts.anchor {
            return EventAction::Revoke;
        }
        if crate::desktop::is_desktop_shell_overlay(hwnd) {
            return EventAction::Ignore;
        }
        facts.accepted = coverage_event_relevant(event, hwnd, object, child);
        if !facts.accepted {
            return EventAction::Ignore;
        }
        facts.ordering = event == crate::event_hooks::EVENT_OBJECT_REORDER;
        facts.helper_lifetime = event == crate::event_hooks::EVENT_OBJECT_CREATE
            || event == crate::event_hooks::EVENT_OBJECT_DESTROY;
        let known = self.helpers.iter().position(|helper| helper.hwnd == hwnd);
        let mut pid = 0u32;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        facts.visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
        let mut final_pid = 0u32;
        let final_thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut final_pid)) };
        facts.identity_known = pid != 0
            && thread != 0
            && pid == final_pid
            && thread == final_thread
            && unsafe { IsWindow(Some(hwnd)) }.as_bool()
            && unsafe { GetAncestor(hwnd, GA_ROOT) } == hwnd;
        if event == crate::event_hooks::EVENT_OBJECT_DESTROY {
            // A previously confirmed invisible non-witness may already be gone.
            if !facts.identity_known
                && !unsafe { IsWindow(Some(hwnd)) }.as_bool()
                && known.is_some()
            {
                facts.identity_known = true;
            }
            if let Some(index) = known {
                let helper = self.helpers[index];
                if pid != 0 && (helper.pid != pid || helper.thread != thread) {
                    facts.identity_known = false;
                }
                self.helpers[index] = Helper::default();
            }
        } else {
            if let Some(index) = known {
                // Any intervening event removes hidden-helper trust.
                self.helpers[index] = Helper::default();
            }
            if event == crate::event_hooks::EVENT_OBJECT_CREATE
                && facts.identity_known
                && !facts.visible
            {
                let index = self.helper_next % self.helpers.len();
                self.helpers[index] = Helper { hwnd, pid, thread };
                self.helper_next = self.helper_next.wrapping_add(1);
            }
        }
        classify_event(facts)
    }

    pub fn snapshot(
        &mut self,
        topology: &Topology,
        host: HWND,
        own_pid: u32,
        target_bounds: Rect,
    ) -> CoverageSnapshot {
        self.snapshot_with_threshold(topology, host, own_pid, target_bounds, 100)
    }

    pub fn snapshot_with_threshold(
        &mut self,
        topology: &Topology,
        host: HWND,
        own_pid: u32,
        target_bounds: Rect,
        threshold_pct: u32,
    ) -> CoverageSnapshot {
        self.clear_witnesses();
        self.visited.clear();
        self.visited_set.clear();
        let start = Instant::now();
        let mut out = CoverageSnapshot::uninitialized();
        let target = target_bounds;
        let mut anchor_pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(topology.host_parent, Some(&mut anchor_pid));
        }
        if host.0.is_null()
            || !unsafe { IsWindow(Some(host)) }.as_bool()
            || unsafe { GetAncestor(host, GA_ROOT) } != topology.host_parent
            || anchor_pid != topology.pid
            || !unsafe { IsWindow(Some(topology.defview)) }.as_bool()
            || area(target) == 0
        {
            out.reason = "invalid-host-lease".into();
            out.snapshot_us = start.elapsed().as_secs_f64() * 1_000_000.0;
            return out;
        }
        let mut incomplete = false;
        let mut uncertain = false;
        let mut count = 0usize;
        let mut current = unsafe { GetTopWindow(None) }.ok();
        while let Some(hwnd) = current.filter(|value| !value.0.is_null()) {
            if self.visited.len() == WINDOW_LIMIT || !self.visited_set.insert(hwnd.0 as isize) {
                incomplete = true;
                out.reason = "traversal-limit-or-cycle".into();
                break;
            }
            self.visited.push(hwnd);
            if hwnd == topology.icon_owner {
                out.anchor = true;
                break;
            }
            let next = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok();
            let mut pid = 0u32;
            let thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            let mut candidate = Candidate::ordinary();
            candidate.own = pid == own_pid;
            candidate.root = unsafe { GetAncestor(hwnd, GA_ROOT) } == hwnd;
            candidate.visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
            candidate.iconic = unsafe { IsIconic(hwnd) }.as_bool();
            if filter(&candidate) == Filter::Ignore {
                current = next;
                continue;
            }
            if thread == 0 || pid == 0 {
                incomplete = true;
                current = next;
                continue;
            }
            let (is_shell, empty_class) = Self::class_is_shell_or_empty(hwnd);
            let Some((style, extended)) = Self::styles(hwnd) else {
                incomplete = true;
                current = next;
                continue;
            };
            if empty_class {
                incomplete = true;
                current = next;
                continue;
            }
            candidate.shell = is_shell || crate::desktop::is_desktop_shell_overlay(hwnd);
            if candidate.shell {
                current = next;
                continue;
            }
            let mut cloak = 0u32;
            let mut bounds = windows::Win32::Foundation::RECT::default();
            if unsafe {
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    &mut cloak as *mut _ as *mut core::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                )
            }
            .is_err()
                || unsafe {
                    DwmGetWindowAttribute(
                        hwnd,
                        DWMWA_EXTENDED_FRAME_BOUNDS,
                        &mut bounds as *mut _ as *mut core::ffi::c_void,
                        std::mem::size_of::<windows::Win32::Foundation::RECT>() as u32,
                    )
                }
                .is_err()
            {
                incomplete = true;
                current = next;
                continue;
            }
            let bounds = Rect::new(bounds.left, bounds.top, bounds.right, bounds.bottom);
            candidate.cloaked = cloak != 0;
            candidate.off_output = area(clip(bounds, target)) == 0;
            if filter(&candidate) == Filter::Ignore {
                current = next;
                continue;
            }
            candidate.uncertain_opacity = !Self::noredirection_bitmap_allowed(hwnd, style, extended);
            if !candidate.uncertain_opacity {
                // No region (ERROR) is the normal rectangular case.
                candidate.uncertain_shape = unsafe { GetWindowRgn(hwnd, self.region) }.0 != 0;
                if Self::backdrop_uncertain(hwnd) {
                    candidate.uncertain_opacity = true;
                }
                if style & (WS_CAPTION.0 as isize | WS_THICKFRAME.0 as isize) != 0
                    && !unsafe { IsZoomed(hwnd) }.as_bool()
                {
                    candidate.uncertain_shape = true;
                }
            }
            if filter(&candidate) == Filter::Uncertain {
                uncertain = true;
                out.uncertain += 1;
                current = next;
                continue;
            }
            if count == RECTANGLE_LIMIT {
                incomplete = true;
                out.reason = "rectangle-limit".into();
                break;
            }
            let mut final_pid = 0u32;
            let final_thread = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut final_pid)) };
            let final_styles = Self::styles(hwnd);
            if final_pid != pid
                || final_thread != thread
                || final_styles != Some((style, extended))
                || !unsafe { IsWindowVisible(hwnd) }.as_bool()
                || unsafe { IsIconic(hwnd) }.as_bool()
            {
                incomplete = true;
                current = next;
                continue;
            }
            let identity = Identity {
                hwnd,
                pid,
                thread,
                style,
                extended,
                bounds,
            };
            if self.candidates.len() <= count {
                self.candidates.push(identity);
            } else {
                self.candidates[count] = identity;
            }
            if self.rectangles.len() <= count {
                self.rectangles.push(bounds);
            } else {
                self.rectangles[count] = bounds;
            }
            count += 1;
            current = next;
        }
        out.visited = self.visited.len() as u32;
        // Verify order/identity again before certifying full coverage.
        let mut current = unsafe { GetTopWindow(None) }.ok();
        for hwnd in &self.visited {
            let Some(value) = current.filter(|value| !value.0.is_null()) else {
                incomplete = true;
                break;
            };
            if value != *hwnd {
                incomplete = true;
                break;
            }
            current = unsafe { GetWindow(value, GW_HWNDNEXT) }.ok();
        }
        for &item in self.candidates.iter().take(count) {
            let mut pid = 0u32;
            let thread = unsafe { GetWindowThreadProcessId(item.hwnd, Some(&mut pid)) };
            let mut cloak = 0u32;
            let mut bounds = windows::Win32::Foundation::RECT::default();
            let styles = Self::styles(item.hwnd);
            if thread != item.thread
                || pid != item.pid
                || styles != Some((item.style, item.extended))
                || !unsafe { IsWindowVisible(item.hwnd) }.as_bool()
                || unsafe { IsIconic(item.hwnd) }.as_bool()
                || unsafe {
                    DwmGetWindowAttribute(
                        item.hwnd,
                        DWMWA_CLOAKED,
                        &mut cloak as *mut _ as *mut core::ffi::c_void,
                        std::mem::size_of::<u32>() as u32,
                    )
                }
                .is_err()
                || cloak != 0
                || unsafe {
                    DwmGetWindowAttribute(
                        item.hwnd,
                        DWMWA_EXTENDED_FRAME_BOUNDS,
                        &mut bounds as *mut _ as *mut core::ffi::c_void,
                        std::mem::size_of::<windows::Win32::Foundation::RECT>() as u32,
                    )
                }
                .is_err()
                || Rect::new(bounds.left, bounds.top, bounds.right, bounds.bottom) != item.bounds
            {
                incomplete = true;
            }
        }
        out.complete = out.anchor && !incomplete;
        out.snapshot_us = start.elapsed().as_secs_f64() * 1_000_000.0;
        let union_start = Instant::now();
        out.result = classify(&self.rectangles[..count], target, uncertain, out.complete);
        out.union_us = union_start.elapsed().as_secs_f64() * 1_000_000.0;
        if out.complete {
            out.reason = if uncertain {
                "uncertain-surfaces-excluded".into()
            } else {
                "complete-estimated-opaque-geometry".into()
            };
        } else if !out.anchor {
            out.reason = "desktop-anchor-missing".into();
        } else if out.reason == "uninitialized" {
            out.reason = "raced-or-failed-metadata".into();
        }
        if litewall_core::adaptive::is_effectively_covered(out.result, threshold_pct) {
            let selected: Vec<usize> = if out.result.state == State::Covered {
                sufficient(&self.rectangles[..count], target)
            } else {
                (0..count)
                    .filter(|&i| area(clip(self.rectangles[i], target)) > 0)
                    .collect()
            };
            let mut valid = !selected.is_empty();
            if valid {
                self.witnesses.clear();
                for index in &selected {
                    let witness = self.candidates[*index];
                    if !self.pins.iter().any(|pin| pin.pid == witness.pid) {
                        let sync_access = windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS(
                            0x0010_0000 | PROCESS_QUERY_LIMITED_INFORMATION.0,
                        );
                        let (opened, has_synchronize) =
                            match unsafe { OpenProcess(sync_access, false, witness.pid) } {
                                Ok(h) => (Ok(h), true),
                                Err(_) => (
                                    unsafe {
                                        OpenProcess(
                                            PROCESS_QUERY_LIMITED_INFORMATION,
                                            false,
                                            witness.pid,
                                        )
                                    },
                                    false,
                                ),
                            };
                        let Ok(handle) = opened else {
                            valid = false;
                            break;
                        };
                        let Some(handle) = OwnedHandle::new(handle) else {
                            valid = false;
                            break;
                        };
                        let mut birth = windows::Win32::Foundation::FILETIME::default();
                        let mut exit = windows::Win32::Foundation::FILETIME::default();
                        let mut kernel = windows::Win32::Foundation::FILETIME::default();
                        let mut user = windows::Win32::Foundation::FILETIME::default();
                        if unsafe {
                            GetProcessTimes(
                                handle.get(),
                                &mut birth,
                                &mut exit,
                                &mut kernel,
                                &mut user,
                            )
                        }
                        .is_err()
                        {
                            valid = false;
                            break;
                        }
                        let stamp = (u64::from(birth.dwHighDateTime) << 32)
                            | u64::from(birth.dwLowDateTime);
                        self.pins.push(Pin {
                            handle,
                            pid: witness.pid,
                            birth: stamp,
                            has_synchronize,
                        });
                    }
                    self.witnesses.push(witness);
                    if !self.metadata(&witness) {
                        valid = false;
                        break;
                    }
                }
            }
            if !valid || !self.validate_with_threshold(topology, host, target, threshold_pct) {
                self.clear_witnesses();
                out.result.state = State::Unknown;
                out.reason = "certificate-identity-or-proof-failure".into();
            }
        }
        out
    }
}

pub fn coverage_event_relevant(event: u32, hwnd: HWND, object: i32, child: i32) -> bool {
    use crate::event_hooks::*;
    if matches!(
        event,
        EVENT_SYSTEM_FOREGROUND
            | EVENT_SYSTEM_MINIMIZESTART
            | EVENT_SYSTEM_MINIMIZEEND
            | EVENT_SYSTEM_MOVESIZESTART
            | EVENT_SYSTEM_MOVESIZEEND
    ) {
        return !hwnd.0.is_null();
    }
    const OBJID_WINDOW_RAW: i32 = 0;
    if object != OBJID_WINDOW_RAW || child != 0 || hwnd.0.is_null() {
        return false;
    }
    if event == EVENT_OBJECT_DESTROY {
        return true; // The HWND may already be gone.
    }
    unsafe { GetAncestor(hwnd, GA_ROOT) == hwnd }
}

/// Small helper used by diagnostics: whether the composed geometry is exactly
/// the covered target.
pub fn fully_covered(rectangles: &[Rect], target: Rect) -> bool {
    classify(rectangles, target, false, true).state == State::Covered
}
