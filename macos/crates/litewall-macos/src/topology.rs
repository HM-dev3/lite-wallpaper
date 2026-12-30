use crate::ffi::{cstr_buf_to_string, lw_macos_probe_displays, LwDisplayInfo};
use litewall_core::coverage::Rect;
use litewall_core::output_topology::OutputMapping;

pub fn probe_outputs() -> Vec<OutputMapping> {
    let mut raw = [LwDisplayInfo::default(); 32];
    let count = unsafe { lw_macos_probe_displays(raw.as_mut_ptr(), 32) } as usize;
    let mut out = Vec::with_capacity(count);
    for info in raw.iter().take(count) {
        let name = cstr_buf_to_string(&info.name);
        let monitor = format!("display-{}", info.display_id);
        let scale = if info.scale > 0.1 { info.scale } else { 1.0 };
        let dpi = (96.0 * scale).round() as u32;
        out.push(OutputMapping {
            monitor,
            adapter: 1,
            source: info.display_id,
            target: info.display_id,
            bounds: Rect::new(
                info.x,
                info.y,
                info.x.saturating_add(info.width),
                info.y.saturating_add(info.height),
            ),
            dpi,
            refresh_numerator: info.refresh_hz.max(30),
            refresh_denominator: 1,
            anchor: u64::from(info.display_id),
            parent_anchor: 0,
            shell_birth: 1,
            supported: true,
            primary: info.is_primary,
            stable_identity: if name.is_empty() {
                format!("CGDisplay:{}", info.display_id)
            } else {
                format!("{name} ({})", info.display_id)
            },
        });
    }
    out
}

pub fn display_id_from_mapping(mapping: &OutputMapping) -> u32 {
    if mapping.source > 0 {
        return mapping.source;
    }
    mapping
        .monitor
        .strip_prefix("display-")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0)
}
