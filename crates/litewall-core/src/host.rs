use crate::coverage::Rect;
use crate::startup_mapping::StartupMappingRecovery;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HostBackend {
    #[default]
    Unsupported,
    RaisedProgman,
    ClassicWorkerW,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct HostSignals {
    pub identity: bool,
    pub unique: bool,
    pub icons_visible: bool,
    pub icons_cover: bool,
    pub direct_icons: bool,
    pub raised: bool,
    pub layered_icons: bool,
    pub worker_behind: bool,
}

pub fn choose_host_backend(s: HostSignals) -> HostBackend {
    if !s.identity || !s.unique || !s.icons_cover {
        return HostBackend::Unsupported;
    }
    // Modern shell styles exist even before Explorer separates the wallpaper
    // from DefView. Require the verified wallpaper WorkerW below the icon view
    // (or behind a hidden icon view when desktop icons are toggled off).
    if s.direct_icons && s.raised && s.layered_icons && s.worker_behind {
        return HostBackend::RaisedProgman;
    }
    if (!s.raised || !s.direct_icons) && s.worker_behind {
        return HostBackend::ClassicWorkerW;
    }
    HostBackend::Unsupported
}

pub fn host_qualified(
    backend_supported: bool,
    monitors: u32,
    sdr: bool,
    multi_output: bool,
) -> bool {
    if !backend_supported {
        return false;
    }
    if multi_output {
        (1..=8).contains(&monitors)
    } else {
        monitors == 1 && sdr
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ForegroundGeometry {
    pub fullscreen: bool,
    pub maximized: bool,
}

pub fn foreground_geometry(
    frame: Rect,
    output: Rect,
    monitor: Rect,
    work: Rect,
    maximized: bool,
    tolerance: i32,
) -> ForegroundGeometry {
    let valid = |r: Rect| r.right > r.left && r.bottom > r.top;
    let covers = |a: Rect, b: Rect| {
        valid(a)
            && valid(b)
            && i64::from(a.left) <= i64::from(b.left) + i64::from(tolerance)
            && i64::from(a.top) <= i64::from(b.top) + i64::from(tolerance)
            && i64::from(a.right) >= i64::from(b.right) - i64::from(tolerance)
            && i64::from(a.bottom) >= i64::from(b.bottom) - i64::from(tolerance)
    };
    if !valid(frame) || !valid(output) || !valid(monitor) || !valid(work) {
        return ForegroundGeometry::default();
    }
    // Maximization is scoped to the owning output. A spanning fullscreen window
    // can still cover more than one output, as before.
    ForegroundGeometry {
        fullscreen: covers(frame, output),
        maximized: output == monitor && (maximized || covers(frame, work)),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BackdropVerdict;

/// Windows 10 rejects DWMWA_SYSTEMBACKDROP_TYPE. That must mean "no system
/// backdrop" instead of an unverifiable surface, otherwise a fully covered
/// desktop could never issue a coverage certificate.
pub fn backdrop_is_uncertain(status: i32, kind: u32) -> bool {
    const E_INVALIDARG: i32 = 0x8007_0057u32 as i32;
    const E_NOTIMPL: i32 = 0x8000_4001u32 as i32;
    const ERROR_INVALID_DATA: i32 = 0x8007_000Du32 as i32;
    const ERROR_NOT_FOUND: i32 = 0x8007_0490u32 as i32;
    if status < 0 {
        return status != E_INVALIDARG
            && status != E_NOTIMPL
            && status != ERROR_INVALID_DATA
            && status != ERROR_NOT_FOUND;
    }
    // DWM_SYSTEMBACKDROP_TYPE: 0 = DWMSBT_AUTO, 1 = DWMSBT_NONE (explicitly opaque),
    // 2 = MAINWINDOW (Mica), 3 = TRANSIENTWINDOW (Acrylic), 4 = TABBEDWINDOW.
    // Only Acrylic (3) composites live animated desktop content behind a maximized window.
    kind == 3
}

#[derive(Debug, Clone)]
pub struct HostCapability {
    pub backend: HostBackend,
    pub monitors: u32,
    pub sdr: bool,
    pub recovery: StartupMappingRecovery,
}

#[cfg(test)]
mod tests {
    use super::{backdrop_is_uncertain, choose_host_backend, HostBackend, HostSignals};

    #[test]
    fn backdrop_is_uncertain_flags_only_acrylic_and_unexpected_errors() {
        assert!(!backdrop_is_uncertain(0, 0));
        assert!(!backdrop_is_uncertain(0, 1));
        assert!(!backdrop_is_uncertain(0, 2));
        assert!(backdrop_is_uncertain(0, 3));
        assert!(!backdrop_is_uncertain(0, 4));
        assert!(!backdrop_is_uncertain(0x8007_0057u32 as i32, 3));
        assert!(!backdrop_is_uncertain(0x8000_4001u32 as i32, 3));
        assert!(backdrop_is_uncertain(0x8000_4005u32 as i32, 0));
    }

    #[test]
    fn choose_host_backend_allows_classic_workerw_under_raised_progman_without_direct_icons() {
        assert_eq!(
            choose_host_backend(HostSignals {
                identity: true,
                unique: true,
                icons_visible: true,
                icons_cover: true,
                direct_icons: false,
                raised: true,
                layered_icons: false,
                worker_behind: true,
            }),
            HostBackend::ClassicWorkerW
        );
    }
}
