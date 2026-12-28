//! Platform-independent configuration and formatters for the Left-Side Taskbar Telemetry HUD.
//! No Windows API is used here so formatting, validation, and unit selection are 100% unit-tested.

use crate::json::Json;
use crate::{Error, Result};

pub const CPU_UNITS: &[(&str, &str)] = &[("pct", "Percent (%)"), ("ghz", "Clock (GHz)")];
pub const RAM_UNITS: &[(&str, &str)] = &[
    ("pct", "Percent (%)"),
    ("gb", "Used (GB)"),
    ("used_total", "Used / Total"),
    ("free", "Free (GB)"),
];
pub const GPU_UNITS: &[(&str, &str)] = &[
    ("pct", "Usage (%)"),
    ("vram_gb", "VRAM (GB)"),
    ("vram_pct", "VRAM (%)"),
];
pub const NET_UNITS: &[(&str, &str)] = &[
    ("bytes", "Auto (B/s)"),
    ("bits", "Bits (bps)"),
    ("total", "Total (B/s)"),
];
pub const SSD_UNITS: &[(&str, &str)] = &[
    ("speed", "Speed (B/s)"),
    ("rw", "Read / Write"),
    ("pct", "Active (%)"),
    ("free", "Free Space"),
];
pub const REFRESH_RATES: &[(u16, &str)] = &[
    (500, "Fast · 0.5s"),
    (1000, "Normal · 1s"),
    (2000, "Eco · 2s"),
];

pub const HUD_STYLE_PRESETS: &[(&str, &str)] = &[
    ("minimal", "Minimal"),
    ("bento", "Bento Glass"),
    ("dot_matrix", "Dot Matrix"),
];

pub const HUD_ACCENT_THEMES: &[(&str, &str)] = &[
    ("mono", "Monochrome"),
    ("status", "Status LED"),
    ("wallpaper", "Wallpaper"),
];

pub const ACCENT_CPU: u8 = 0;
pub const ACCENT_RAM: u8 = 1;
pub const ACCENT_GPU: u8 = 2;
pub const ACCENT_NET: u8 = 3;
pub const ACCENT_SSD: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskbarHudSettings {
    pub enabled: bool,
    pub show_cpu: bool,
    pub show_ram: bool,
    pub show_gpu: bool,
    pub show_net: bool,
    pub show_ssd: bool,
    pub cpu_unit: String,
    pub ram_unit: String,
    pub gpu_unit: String,
    pub net_unit: String,
    pub ssd_unit: String,
    pub ssd_drive: String,
    pub refresh_ms: u16,
    pub compact: bool,
    pub avoid_widgets: bool,
    pub style_preset: String,
    pub accent_theme: String,
    pub show_clock: bool,
    pub show_battery: bool,
}

impl Default for TaskbarHudSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            show_cpu: true,
            show_ram: true,
            show_gpu: true,
            show_net: true,
            show_ssd: false,
            cpu_unit: "pct".into(),
            ram_unit: "pct".into(),
            gpu_unit: "pct".into(),
            net_unit: "bytes".into(),
            ssd_unit: "speed".into(),
            ssd_drive: "all".into(),
            refresh_ms: 1000,
            compact: false,
            avoid_widgets: false,
            style_preset: "minimal".into(),
            accent_theme: "mono".into(),
            show_clock: false,
            show_battery: false,
        }
    }
}

fn normalize_unit(raw: &str, allowed: &[(&str, &str)], fallback: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if allowed.iter().any(|&(id, _)| id == lower) {
        lower
    } else {
        fallback.into()
    }
}

pub fn normalize_ssd_drive(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
        return "all".into();
    }
    let bytes = trimmed.as_bytes();
    let ch = bytes[0].to_ascii_uppercase();
    if ch.is_ascii_alphabetic()
        && (bytes.len() == 1
            || (bytes.len() == 2 && bytes[1] == b':')
            || (bytes.len() == 3 && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/')))
    {
        format!("{}:", ch as char)
    } else {
        "all".into()
    }
}

pub fn normalize_refresh_ms(ms: u16) -> u16 {
    if ms <= 750 {
        500
    } else if ms >= 1500 {
        2000
    } else {
        1000
    }
}

fn parse_bool(value: &Json, key: &str, current: &mut bool) -> Result<()> {
    if let Some(v) = value.get(key) {
        *current = v
            .as_bool()
            .ok_or_else(|| Error::new(format!("invalid taskbar_hud {key}")))?;
    }
    Ok(())
}

impl TaskbarHudSettings {
    pub fn any_metric_enabled(&self) -> bool {
        self.show_cpu || self.show_ram || self.show_gpu || self.show_net || self.show_ssd
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("schema", 1)
            .set("enabled", self.enabled)
            .set("show_cpu", self.show_cpu)
            .set("show_ram", self.show_ram)
            .set("show_gpu", self.show_gpu)
            .set("show_net", self.show_net)
            .set("show_ssd", self.show_ssd)
            .set("cpu_unit", self.cpu_unit.clone())
            .set("ram_unit", self.ram_unit.clone())
            .set("gpu_unit", self.gpu_unit.clone())
            .set("net_unit", self.net_unit.clone())
            .set("ssd_unit", self.ssd_unit.clone())
            .set("ssd_drive", self.ssd_drive.clone())
            .set("refresh_ms", f64::from(self.refresh_ms))
            .set("compact", self.compact)
            .set("avoid_widgets", self.avoid_widgets)
            .set("style_preset", self.style_preset.clone())
            .set("accent_theme", self.accent_theme.clone())
            .set("show_clock", self.show_clock)
            .set("show_battery", self.show_battery);
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        let mut out = Self::default();
        if !value.is_object() {
            return Err(Error::new("taskbar_hud settings must be an object"));
        }
        parse_bool(value, "enabled", &mut out.enabled)?;
        parse_bool(value, "show_cpu", &mut out.show_cpu)?;
        parse_bool(value, "show_ram", &mut out.show_ram)?;
        parse_bool(value, "show_gpu", &mut out.show_gpu)?;
        parse_bool(value, "show_net", &mut out.show_net)?;
        parse_bool(value, "show_ssd", &mut out.show_ssd)?;
        parse_bool(value, "compact", &mut out.compact)?;
        parse_bool(value, "avoid_widgets", &mut out.avoid_widgets)?;
        parse_bool(value, "show_clock", &mut out.show_clock)?;
        parse_bool(value, "show_battery", &mut out.show_battery)?;

        if let Some(s) = value.str_field("style_preset") {
            out.style_preset = normalize_unit(s, HUD_STYLE_PRESETS, "minimal");
        }
        if let Some(s) = value.str_field("accent_theme") {
            out.accent_theme = normalize_unit(s, HUD_ACCENT_THEMES, "mono");
        }

        if let Some(s) = value.str_field("cpu_unit") {
            out.cpu_unit = normalize_unit(s, CPU_UNITS, "pct");
        }
        if let Some(s) = value.str_field("ram_unit") {
            out.ram_unit = normalize_unit(s, RAM_UNITS, "pct");
        }
        if let Some(s) = value.str_field("gpu_unit") {
            out.gpu_unit = normalize_unit(s, GPU_UNITS, "pct");
        }
        if let Some(s) = value.str_field("net_unit") {
            out.net_unit = normalize_unit(s, NET_UNITS, "bytes");
        }
        if let Some(s) = value.str_field("ssd_unit") {
            out.ssd_unit = normalize_unit(s, SSD_UNITS, "speed");
        }
        if let Some(s) = value.str_field("ssd_drive") {
            out.ssd_drive = normalize_ssd_drive(s);
        }
        if let Some(v) = value.get("refresh_ms") {
            let n = v
                .as_f64()
                .ok_or_else(|| Error::new("invalid taskbar_hud refresh_ms"))?;
            if !n.is_finite() || n < 0.0 || n > 60_000.0 {
                return Err(Error::new("invalid taskbar_hud refresh_ms range"));
            }
            out.refresh_ms = normalize_refresh_ms(n.round() as u16);
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DriveSpaceSample {
    pub letter: char,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TelemetrySample {
    pub cpu_pct: f32,
    pub cpu_ghz: f32,
    pub ram_pct: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub ram_avail_bytes: u64,
    pub gpu_available: bool,
    pub gpu_pct: f32,
    pub gpu_vram_used_bytes: u64,
    pub gpu_vram_total_bytes: u64,
    pub net_down_bps: f64,
    pub net_up_bps: f64,
    pub ssd_available: bool,
    pub ssd_read_bps: f64,
    pub ssd_write_bps: f64,
    pub ssd_active_pct: f32,
    pub ssd_drives: Vec<DriveSpaceSample>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HudMetricCell {
    pub label: String,
    pub value: String,
    pub compact_text: String,
    pub load_ratio: f32,
    pub accent_kind: u8,
}

/// Formats bytes/sec into ultra-compact human-readable throughput (`0B`, `420B`, `12K`, `1.4M`, `1.2G`).
pub fn format_rate_bytes(bps: f64) -> String {
    if !bps.is_finite() || bps <= 0.5 {
        return "0B".into();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bps < KB {
        format!("{}B", bps.round().clamp(1.0, 1023.0) as u64)
    } else if bps < MB {
        let kb = bps / KB;
        if kb < 10.0 {
            format!("{kb:.1}K")
        } else {
            format!("{}K", kb.round().min(999.0) as u64)
        }
    } else if bps < GB {
        let mb = bps / MB;
        if mb < 100.0 {
            format!("{mb:.1}M")
        } else {
            format!("{}M", mb.round().min(999.0) as u64)
        }
    } else {
        let gb = bps / GB;
        if gb < 100.0 {
            format!("{gb:.1}G")
        } else {
            format!("{}G", gb.round() as u64)
        }
    }
}

/// Formats bytes/sec as bits/sec (`0b`, `84Kb`, `12Mb`, `1.2Gb`).
pub fn format_rate_bits(bps: f64) -> String {
    if !bps.is_finite() || bps <= 0.125 {
        return "0b".into();
    }
    let bits = bps * 8.0;
    const KB: f64 = 1000.0;
    const MB: f64 = 1_000_000.0;
    const GB: f64 = 1_000_000_000.0;
    if bits < KB {
        format!("{}b", bits.round().clamp(1.0, 999.0) as u64)
    } else if bits < MB {
        let kb = bits / KB;
        if kb < 10.0 {
            format!("{kb:.1}Kb")
        } else {
            format!("{}Kb", kb.round().min(999.0) as u64)
        }
    } else if bits < GB {
        let mb = bits / MB;
        if mb < 100.0 {
            format!("{mb:.1}Mb")
        } else {
            format!("{}Mb", mb.round().min(999.0) as u64)
        }
    } else {
        let gb = bits / GB;
        if gb < 100.0 {
            format!("{gb:.1}Gb")
        } else {
            format!("{}Gb", gb.round() as u64)
        }
    }
}

/// Formats gigabytes concisely (`0.0G`, `8.4G`, `16G`).
pub fn format_gb(bytes: u64) -> String {
    let gb = (bytes as f64) / (1024.0 * 1024.0 * 1024.0);
    if !gb.is_finite() || gb <= 0.0 {
        "0G".into()
    } else if gb < 10.0 {
        format!("{gb:.1}G")
    } else {
        format!("{}G", gb.round() as u64)
    }
}

fn format_gb_num(bytes: u64) -> String {
    let gb = (bytes as f64) / (1024.0 * 1024.0 * 1024.0);
    if !gb.is_finite() || gb <= 0.0 {
        "0".into()
    } else if gb < 10.0 {
        format!("{gb:.1}")
    } else {
        format!("{}", gb.round() as u64)
    }
}

pub fn format_cpu(settings: &TaskbarHudSettings, sample: &TelemetrySample) -> HudMetricCell {
    let pct = sample.cpu_pct.clamp(0.0, 100.0);
    let value = match settings.cpu_unit.as_str() {
        "ghz" => {
            if sample.cpu_ghz > 0.05 {
                format!("{:.1}G", sample.cpu_ghz.min(9.9))
            } else {
                "--".into()
            }
        }
        _ => format!("{}%", pct.round() as u32),
    };
    let compact_text = format!("CPU {value}");
    HudMetricCell {
        label: "CPU".into(),
        value,
        compact_text,
        load_ratio: (pct / 100.0).clamp(0.0, 1.0),
        accent_kind: ACCENT_CPU,
    }
}

pub fn format_ram(settings: &TaskbarHudSettings, sample: &TelemetrySample) -> HudMetricCell {
    let pct = sample.ram_pct.clamp(0.0, 100.0);
    let (label, value) = match settings.ram_unit.as_str() {
        "gb" => ("RAM".to_string(), format_gb(sample.ram_used_bytes)),
        "used_total" => (
            "RAM".to_string(),
            format!(
                "{}/{}",
                format_gb_num(sample.ram_used_bytes),
                format_gb(sample.ram_total_bytes)
            ),
        ),
        "free" => ("FREE".to_string(), format_gb(sample.ram_avail_bytes)),
        _ => ("RAM".to_string(), format!("{}%", pct.round() as u32)),
    };
    let compact_text = format!("{label} {value}");
    HudMetricCell {
        label,
        value,
        compact_text,
        load_ratio: (pct / 100.0).clamp(0.0, 1.0),
        accent_kind: ACCENT_RAM,
    }
}

pub fn format_gpu(settings: &TaskbarHudSettings, sample: &TelemetrySample) -> HudMetricCell {
    if !sample.gpu_available {
        let label = if settings.gpu_unit.starts_with("vram") {
            "VRAM"
        } else {
            "GPU"
        };
        return HudMetricCell {
            label: label.into(),
            value: "--".into(),
            compact_text: format!("{label} --"),
            load_ratio: 0.0,
            accent_kind: ACCENT_GPU,
        };
    }
    let pct = sample.gpu_pct.clamp(0.0, 100.0);
    let vram_pct = if sample.gpu_vram_total_bytes > 0 {
        ((sample.gpu_vram_used_bytes as f64 / sample.gpu_vram_total_bytes as f64) * 100.0)
            .clamp(0.0, 100.0) as f32
    } else {
        0.0
    };
    let (label, value, ratio) = match settings.gpu_unit.as_str() {
        "vram_gb" => (
            "VRAM".to_string(),
            if sample.gpu_vram_total_bytes > 0 {
                format_gb(sample.gpu_vram_used_bytes)
            } else {
                "--".into()
            },
            (vram_pct / 100.0).clamp(0.0, 1.0),
        ),
        "vram_pct" => (
            "VRAM".to_string(),
            if sample.gpu_vram_total_bytes > 0 {
                format!("{}%", vram_pct.round() as u32)
            } else {
                "--".into()
            },
            (vram_pct / 100.0).clamp(0.0, 1.0),
        ),
        _ => (
            "GPU".to_string(),
            format!("{}%", pct.round() as u32),
            (pct / 100.0).clamp(0.0, 1.0),
        ),
    };
    let compact_text = format!("{label} {value}");
    HudMetricCell {
        label,
        value,
        compact_text,
        load_ratio: ratio,
        accent_kind: ACCENT_GPU,
    }
}

pub fn format_net(settings: &TaskbarHudSettings, sample: &TelemetrySample) -> HudMetricCell {
    let down = sample.net_down_bps.max(0.0);
    let up = sample.net_up_bps.max(0.0);
    let (label, value, compact_text) = match settings.net_unit.as_str() {
        "bits" => {
            let d = format!("↓{}", format_rate_bits(down));
            let u = format!("↑{}", format_rate_bits(up));
            let c = format!("{d} {u}");
            (d, u, c)
        }
        "total" => {
            let t = format_rate_bytes(down + up);
            ("NET".to_string(), t.clone(), format!("NET {t}"))
        }
        _ => {
            let d = format!("↓{}", format_rate_bytes(down));
            let u = format!("↑{}", format_rate_bytes(up));
            let c = format!("{d} {u}");
            (d, u, c)
        }
    };
    // Highlight sustained high bandwidth (>100 MB/s) subtly without triggering error tint at low idle.
    let load_ratio = (((down + up) / (125.0 * 1024.0 * 1024.0)) as f32).clamp(0.0, 1.0);
    HudMetricCell {
        label,
        value,
        compact_text,
        load_ratio,
        accent_kind: ACCENT_NET,
    }
}

pub fn format_storage_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    const TB: f64 = 1024.0 * GB;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.1}T", b / TB)
    } else if b >= 100.0 * GB {
        format!("{:.0}G", b / GB)
    } else if b >= GB {
        format!("{:.1}G", b / GB)
    } else if b >= MB {
        format!("{:.0}M", b / MB)
    } else {
        "0M".into()
    }
}

fn format_drive_space_cell(d: &DriveSpaceSample) -> HudMetricCell {
    let letter = d.letter.to_ascii_uppercase();
    let free = format_storage_bytes(d.free_bytes);
    let label = format!("SSD({letter}:)");
    let compact_text = format!("{label} {free}");
    let used = d.total_bytes.saturating_sub(d.free_bytes);
    let load_ratio = if d.total_bytes > 0 {
        (used as f64 / d.total_bytes as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    HudMetricCell {
        label,
        value: free,
        compact_text,
        load_ratio,
        accent_kind: ACCENT_SSD,
    }
}

pub fn format_ssd_cells(
    settings: &TaskbarHudSettings,
    sample: &TelemetrySample,
) -> Vec<HudMetricCell> {
    if settings.ssd_unit != "free" {
        return vec![format_ssd(settings, sample)];
    }
    if sample.ssd_drives.is_empty() {
        return vec![HudMetricCell {
            label: "SSD".into(),
            value: "--".into(),
            compact_text: "SSD --".into(),
            load_ratio: 0.0,
            accent_kind: ACCENT_SSD,
        }];
    }
    let mut sorted: Vec<&DriveSpaceSample> = sample.ssd_drives.iter().collect();
    sorted.sort_by_key(|d| d.letter.to_ascii_uppercase());
    let norm = normalize_ssd_drive(&settings.ssd_drive);
    if norm == "all" {
        return sorted.into_iter().take(2).map(format_drive_space_cell).collect();
    }
    let target = norm.chars().next().unwrap_or('C').to_ascii_uppercase();
    let chosen = sorted
        .iter()
        .copied()
        .find(|d| d.letter.to_ascii_uppercase() == target)
        .unwrap_or(sorted[0]);
    vec![format_drive_space_cell(chosen)]
}

pub fn format_ssd(settings: &TaskbarHudSettings, sample: &TelemetrySample) -> HudMetricCell {
    if settings.ssd_unit == "free" {
        return format_ssd_cells(settings, sample)
            .into_iter()
            .next()
            .unwrap_or_else(|| HudMetricCell {
                label: "SSD".into(),
                value: "--".into(),
                compact_text: "SSD --".into(),
                load_ratio: 0.0,
                accent_kind: ACCENT_SSD,
            });
    }
    if !sample.ssd_available {
        return HudMetricCell {
            label: "SSD".into(),
            value: "--".into(),
            compact_text: "SSD --".into(),
            load_ratio: 0.0,
            accent_kind: ACCENT_SSD,
        };
    }
    let read = sample.ssd_read_bps.max(0.0);
    let write = sample.ssd_write_bps.max(0.0);
    let active = sample.ssd_active_pct.clamp(0.0, 100.0);
    let (label, value, compact_text, load_ratio) = match settings.ssd_unit.as_str() {
        "rw" => {
            let r = format!("R {}", format_rate_bytes(read));
            let w = format!("W {}", format_rate_bytes(write));
            let c = format!("R{} W{}", format_rate_bytes(read), format_rate_bytes(write));
            (r, w, c, (active / 100.0).clamp(0.0, 1.0))
        }
        "pct" => {
            let v = format!("{}%", active.round() as u32);
            (
                "SSD".to_string(),
                v.clone(),
                format!("SSD {v}"),
                (active / 100.0).clamp(0.0, 1.0),
            )
        }
        _ => {
            let total = format_rate_bytes(read + write);
            (
                "SSD".to_string(),
                total.clone(),
                format!("SSD {total}"),
                (active / 100.0).clamp(0.0, 1.0),
            )
        }
    };
    HudMetricCell {
        label,
        value,
        compact_text,
        load_ratio,
        accent_kind: ACCENT_SSD,
    }
}

pub fn build_hud_cells(
    settings: &TaskbarHudSettings,
    sample: &TelemetrySample,
) -> Vec<HudMetricCell> {
    let mut cells = Vec::with_capacity(5);
    if settings.show_cpu {
        cells.push(format_cpu(settings, sample));
    }
    if settings.show_ram {
        cells.push(format_ram(settings, sample));
    }
    if settings.show_gpu {
        cells.push(format_gpu(settings, sample));
    }
    if settings.show_net {
        cells.push(format_net(settings, sample));
    }
    if settings.show_ssd {
        cells.extend(format_ssd_cells(settings, sample));
    }
    cells
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_fixture() -> TelemetrySample {
        TelemetrySample {
            cpu_pct: 14.4,
            cpu_ghz: 3.42,
            ram_pct: 53.6,
            ram_used_bytes: 8_912_896_000,   // ~8.30 GB
            ram_total_bytes: 17_179_869_184, // 16.0 GB
            ram_avail_bytes: 8_266_973_184,  // ~7.70 GB
            gpu_available: true,
            gpu_pct: 8.2,
            gpu_vram_used_bytes: 2_254_857_830,  // ~2.10 GB
            gpu_vram_total_bytes: 8_589_934_592, // 8.0 GB
            net_down_bps: 1.4 * 1024.0 * 1024.0,
            net_up_bps: 120.0 * 1024.0,
            ssd_available: true,
            ssd_read_bps: 12.0 * 1024.0 * 1024.0,
            ssd_write_bps: 2.1 * 1024.0 * 1024.0,
            ssd_active_pct: 4.4,
            ssd_drives: vec![
                DriveSpaceSample {
                    letter: 'C',
                    free_bytes: 245 * 1024 * 1024 * 1024,
                    total_bytes: 512 * 1024 * 1024 * 1024,
                },
                DriveSpaceSample {
                    letter: 'D',
                    free_bytes: 1_280 * 1024 * 1024 * 1024,
                    total_bytes: 2_048 * 1024 * 1024 * 1024,
                },
            ],
        }
    }

    #[test]
    fn settings_parse_roundtrip_and_normalization() {
        let mut s = TaskbarHudSettings::default();
        assert_eq!(s.refresh_ms, 1000);
        assert!(!s.show_ssd);
        s.cpu_unit = "ghz".into();
        s.ram_unit = "used_total".into();
        s.gpu_unit = "vram_gb".into();
        s.net_unit = "bits".into();
        s.ssd_unit = "rw".into();
        s.refresh_ms = 500;
        s.compact = true;
        s.avoid_widgets = true;
        s.style_preset = "bento".into();
        s.accent_theme = "status".into();
        s.show_clock = true;
        s.show_battery = true;
        let round = TaskbarHudSettings::parse(&s.json()).unwrap();
        assert_eq!(round, s);

        let noisy = Json::parse(
            r#"{"enabled":true,"cpu_unit":"BOGUS","ram_unit":"FREE","refresh_ms":250,"show_gpu":false,"style_preset":"WILD","accent_theme":"NEON"}"#,
        )
        .unwrap();
        let norm = TaskbarHudSettings::parse(&noisy).unwrap();
        assert_eq!(norm.cpu_unit, "pct");
        assert_eq!(norm.ram_unit, "free");
        assert_eq!(norm.refresh_ms, 500);
        assert!(!norm.show_gpu);
        assert_eq!(norm.style_preset, "minimal");
        assert_eq!(norm.accent_theme, "mono");
        assert!(!norm.show_clock);
        assert!(!norm.show_battery);
        assert!(norm.any_metric_enabled());
    }

    #[test]
    fn byte_and_bit_rate_formatters_cover_all_scales() {
        assert_eq!(format_rate_bytes(0.0), "0B");
        assert_eq!(format_rate_bytes(420.0), "420B");
        assert_eq!(format_rate_bytes(12.0 * 1024.0), "12K");
        assert_eq!(format_rate_bytes(1.4 * 1024.0 * 1024.0), "1.4M");
        assert_eq!(format_rate_bytes(1.2 * 1024.0 * 1024.0 * 1024.0), "1.2G");

        assert_eq!(format_rate_bits(0.0), "0b");
        assert_eq!(format_rate_bits(10_500.0), "84Kb");
        assert_eq!(format_rate_bits(1_500_000.0), "12.0Mb");
        assert_eq!(format_rate_bits(150_000_000.0), "1.2Gb");
    }

    #[test]
    fn extreme_metric_values_render_as_expected() {
        assert_eq!(format_rate_bytes(1000.0), "1000B");
        assert_eq!(format_rate_bits(1_537_500_000.0), "12.3Gb");
        assert_eq!(format_gb(1024 * 1024 * 1024 * 1024), "1024G");
        assert_eq!(format_gb_num(512 * 1024 * 1024 * 1024), "512");
    }

    #[test]
    fn hud_cells_render_extreme_values() {
        let sample = TelemetrySample {
            net_down_bps: 600.0,
            net_up_bps: 400.0,
            gpu_available: true,
            gpu_pct: 0.0,
            gpu_vram_used_bytes: 512 * 1024 * 1024 * 1024,
            gpu_vram_total_bytes: 1024 * 1024 * 1024 * 1024,
            ram_used_bytes: 512 * 1024 * 1024 * 1024,
            ram_total_bytes: 1024 * 1024 * 1024 * 1024,
            ..Default::default()
        };
        let settings = TaskbarHudSettings {
            show_cpu: false,
            show_ssd: false,
            net_unit: "total".into(),
            ram_unit: "used_total".into(),
            gpu_unit: "vram_gb".into(),
            ..TaskbarHudSettings::default()
        };
        let cells = build_hud_cells(&settings, &sample);
        assert_eq!(cells.len(), 3);
        assert_eq!((cells[0].label.as_str(), cells[0].value.as_str()), ("RAM", "512/1024G"));
        assert_eq!((cells[1].label.as_str(), cells[1].value.as_str()), ("VRAM", "512G"));
        assert_eq!((cells[2].label.as_str(), cells[2].value.as_str()), ("NET", "1000B"));
    }

    #[test]
    fn build_hud_cells_respects_toggles_and_units() {
        let sample = sample_fixture();
        let def = TaskbarHudSettings::default();
        let cells = build_hud_cells(&def, &sample);
        assert_eq!(cells.len(), 4);
        assert_eq!((cells[0].label.as_str(), cells[0].value.as_str()), ("CPU", "14%"));
        assert_eq!((cells[1].label.as_str(), cells[1].value.as_str()), ("RAM", "54%"));
        assert_eq!((cells[2].label.as_str(), cells[2].value.as_str()), ("GPU", "8%"));
        assert_eq!((cells[3].label.as_str(), cells[3].value.as_str()), ("↓1.4M", "↑120K"));

        let alt = TaskbarHudSettings {
            show_net: false,
            show_ssd: true,
            cpu_unit: "ghz".into(),
            ram_unit: "used_total".into(),
            gpu_unit: "vram_gb".into(),
            ssd_unit: "rw".into(),
            ..TaskbarHudSettings::default()
        };
        let cells = build_hud_cells(&alt, &sample);
        assert_eq!(cells.len(), 4);
        assert_eq!(cells[0].value, "3.4G");
        assert_eq!(cells[1].value, "8.3/16G");
        assert_eq!((cells[2].label.as_str(), cells[2].value.as_str()), ("VRAM", "2.1G"));
        assert_eq!((cells[3].label.as_str(), cells[3].value.as_str()), ("R 12.0M", "W 2.1M"));

        let free_ram = TaskbarHudSettings {
            show_ssd: true,
            ram_unit: "free".into(),
            net_unit: "total".into(),
            ssd_unit: "pct".into(),
            gpu_unit: "vram_pct".into(),
            ..TaskbarHudSettings::default()
        };
        let cells = build_hud_cells(&free_ram, &sample);
        assert_eq!((cells[1].label.as_str(), cells[1].value.as_str()), ("FREE", "7.7G"));
        assert_eq!((cells[2].label.as_str(), cells[2].value.as_str()), ("VRAM", "26%"));
        assert_eq!((cells[3].label.as_str(), cells[3].value.as_str()), ("NET", "1.5M"));
        assert_eq!((cells[4].label.as_str(), cells[4].value.as_str()), ("SSD", "4%"));
    }

    #[test]
    fn unavailable_sensors_render_safely() {
        let sample = TelemetrySample::default();
        let def = TaskbarHudSettings {
            show_ssd: true,
            ..TaskbarHudSettings::default()
        };
        let cells = build_hud_cells(&def, &sample);
        assert_eq!(cells[2].value, "--");
        assert_eq!(cells[4].value, "--");
    }

    #[test]
    fn ssd_free_space_option_and_drive_picker_work_for_single_and_dual_drives() {
        assert_eq!(SSD_UNITS.len(), 4);
        assert_eq!(SSD_UNITS[3].0, "free");
        assert_eq!(normalize_ssd_drive(""), "all");
        assert_eq!(normalize_ssd_drive("ALL"), "all");
        assert_eq!(normalize_ssd_drive("c"), "C:");
        assert_eq!(normalize_ssd_drive("d:\\"), "D:");
        assert_eq!(normalize_ssd_drive("invalid!"), "all");

        let sample = sample_fixture();
        // Default "all" shows up to two fixed drives: SSD(C:) and SSD(D:)
        let both = TaskbarHudSettings {
            show_cpu: false,
            show_ram: false,
            show_gpu: false,
            show_net: false,
            show_ssd: true,
            ssd_unit: "free".into(),
            ssd_drive: "all".into(),
            ..TaskbarHudSettings::default()
        };
        let both_cells = build_hud_cells(&both, &sample);
        assert_eq!(both_cells.len(), 2);
        assert_eq!(both_cells[0].label, "SSD(C:)");
        assert_eq!(both_cells[0].value, "245G");
        assert_eq!(both_cells[1].label, "SSD(D:)");
        assert_eq!(both_cells[1].value, "1.2T");

        // Selecting D: filters strictly to SSD(D:)
        let mut only_d = both.clone();
        only_d.ssd_drive = "D:".into();
        let d_round = TaskbarHudSettings::parse(&only_d.json()).unwrap();
        assert_eq!(d_round.ssd_drive, "D:");
        let d_cells = build_hud_cells(&only_d, &sample);
        assert_eq!(d_cells.len(), 1);
        assert_eq!(d_cells[0].label, "SSD(D:)");
        assert_eq!(d_cells[0].value, "1.2T");

        // Legacy JSON missing ssd_drive defaults cleanly to "all".
        let legacy = Json::parse(r#"{"enabled":true,"show_ssd":true,"ssd_unit":"free"}"#).unwrap();
        assert_eq!(TaskbarHudSettings::parse(&legacy).unwrap().ssd_drive, "all");
    }
}
