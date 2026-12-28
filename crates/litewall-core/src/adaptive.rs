//! Adaptive hardware tier classification, closed-loop resource governor,
//! render-scale/FPS policy, partial-occlusion thresholds, and pre-unlock priming.

use crate::coverage::{CoverageResult, State};
use crate::policy::{GateBits, LOCKED};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareTier {
    Modern,
    Standard,
    Legacy,
}

impl HardwareTier {
    pub fn as_str(self) -> &'static str {
        match self {
            HardwareTier::Modern => "modern",
            HardwareTier::Standard => "standard",
            HardwareTier::Legacy => "legacy",
        }
    }

    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(HardwareTier::Modern),
            2 => Some(HardwareTier::Standard),
            3 => Some(HardwareTier::Legacy),
            _ => None,
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            HardwareTier::Modern => 1,
            HardwareTier::Standard => 2,
            HardwareTier::Legacy => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdaptiveMode {
    Auto,
    Quality,
    Eco,
}

impl AdaptiveMode {
    pub fn parse(value: &str) -> Self {
        match value {
            "quality" => AdaptiveMode::Quality,
            "eco" => AdaptiveMode::Eco,
            _ => AdaptiveMode::Auto,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AdaptiveMode::Auto => "auto",
            AdaptiveMode::Quality => "quality",
            AdaptiveMode::Eco => "eco",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HardwareFacts {
    pub logical_cpus: u32,
    pub total_ram_mb: u64,
    pub dedicated_vram_mb: u64,
    pub shared_mem_mb: u64,
    pub feature_level_major: u8,
    pub feature_level_minor: u8,
    pub is_warp: bool,
    pub supports_dcomp_nv12: bool,
    pub supports_nv12_srv: bool,
    pub hw_h264_1080p: bool,
}

pub fn classify_hardware(facts: &HardwareFacts) -> HardwareTier {
    if facts.is_warp
        || (facts.feature_level_major > 0 && facts.feature_level_major < 11)
        || !facts.hw_h264_1080p
        || (facts.logical_cpus > 0 && facts.logical_cpus <= 2)
        || (facts.total_ram_mb > 0 && facts.total_ram_mb < 4096)
    {
        return HardwareTier::Legacy;
    }
    if facts.supports_dcomp_nv12
        && facts.hw_h264_1080p
        && facts.feature_level_major >= 11
        && facts.logical_cpus >= 6
        && (facts.total_ram_mb == 0 || facts.total_ram_mb >= 8192)
        && (facts.dedicated_vram_mb >= 1024 || facts.shared_mem_mb >= 3072)
    {
        return HardwareTier::Modern;
    }
    HardwareTier::Standard
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdaptiveProfile {
    pub tier: HardwareTier,
    pub mode: AdaptiveMode,
    pub governor_level: u8,
    pub render_scale_pct: u32,
    pub max_swapchain_size: (u32, u32),
    pub adaptive_fps_cap: u32,
    pub allow_crossfade: bool,
    pub partial_occlusion_pct: u32,
    pub hud_min_refresh_ms: u32,
    pub media_eco_qos: bool,
}

pub fn compute_adaptive_profile(
    tier: HardwareTier,
    mode: AdaptiveMode,
    governor_level: u8,
    conserving: bool,
) -> AdaptiveProfile {
    let lvl = if mode == AdaptiveMode::Quality {
        0
    } else {
        governor_level.min(3)
    };
    let (render_scale_pct, max_swapchain_size) = match mode {
        AdaptiveMode::Quality => (100, (0, 0)),
        AdaptiveMode::Auto => match tier {
            HardwareTier::Modern => {
                if lvl <= 1 {
                    (100, (0, 0))
                } else if lvl == 2 {
                    (85, (1920, 1080))
                } else {
                    (75, (1600, 900))
                }
            }
            HardwareTier::Standard => {
                if lvl == 0 {
                    (85, (1600, 900))
                } else if lvl == 1 {
                    (75, (1600, 900))
                } else {
                    (70, (1280, 720))
                }
            }
            HardwareTier::Legacy => {
                if lvl <= 1 {
                    (70, (1280, 720))
                } else {
                    (60, (1280, 720))
                }
            }
        },
        AdaptiveMode::Eco => match tier {
            HardwareTier::Modern => {
                if lvl == 0 {
                    (85, (1920, 1080))
                } else {
                    (75, (1600, 900))
                }
            }
            HardwareTier::Standard => {
                if lvl == 0 {
                    (75, (1600, 900))
                } else {
                    (70, (1280, 720))
                }
            }
            HardwareTier::Legacy => (65, (1280, 720)),
        },
    };
    let adaptive_fps_cap = match mode {
        AdaptiveMode::Quality => 0,
        AdaptiveMode::Auto => match tier {
            // Modern hardware keeps native frame rate through level 1 so a single
            // burst of late frames no longer pins 4K60 sources to 30 FPS.
            HardwareTier::Modern => [0, 0, 30, 24][lvl as usize],
            HardwareTier::Standard => [30, 24, 20, 15][lvl as usize],
            HardwareTier::Legacy => [24, 20, 15, 12][lvl as usize],
        },
        AdaptiveMode::Eco => match tier {
            HardwareTier::Modern => [30, 24, 20, 15][lvl as usize],
            HardwareTier::Standard => [24, 20, 15, 12][lvl as usize],
            HardwareTier::Legacy => [20, 15, 12, 12][lvl as usize],
        },
    };
    let allow_crossfade = tier != HardwareTier::Legacy && lvl < 3;
    let partial_occlusion_pct = if mode == AdaptiveMode::Quality
        || (mode == AdaptiveMode::Auto && tier == HardwareTier::Modern && lvl == 0 && !conserving)
    {
        100
    } else {
        85
    };
    let hud_min_refresh_ms = if mode == AdaptiveMode::Quality {
        0
    } else if mode == AdaptiveMode::Eco || tier == HardwareTier::Legacy || lvl >= 2 {
        5000
    } else if tier == HardwareTier::Standard || lvl == 1 || conserving {
        3000
    } else {
        0
    };
    let media_eco_qos =
        mode == AdaptiveMode::Eco || tier != HardwareTier::Modern || lvl >= 1 || conserving;

    AdaptiveProfile {
        tier,
        mode,
        governor_level: lvl,
        render_scale_pct,
        max_swapchain_size,
        adaptive_fps_cap,
        allow_crossfade,
        partial_occlusion_pct,
        hud_min_refresh_ms,
        media_eco_qos,
    }
}

pub fn effective_fps_cap(user_cap: u32, adaptive_cap: u32) -> u32 {
    match (user_cap, adaptive_cap) {
        (0, b) => b,
        (a, 0) => a,
        (a, b) => a.min(b),
    }
}

pub fn is_effectively_covered(result: CoverageResult, threshold_pct: u32) -> bool {
    if result.state == State::Covered {
        true
    } else if threshold_pct < 100 && result.state == State::Partial && result.target_area > 0 {
        result.covered_area.saturating_mul(100)
            >= result
                .target_area
                .saturating_mul(u64::from(threshold_pct.clamp(50, 100)))
    } else {
        false
    }
}

pub fn allow_preunlock_prime(
    gates: GateBits,
    presents: u64,
    retiring: bool,
    presentation_blocked: bool,
) -> bool {
    presents == 0 && !retiring && !presentation_blocked && gates == LOCKED
}

pub fn optimizer_caps_for_tier(tier: HardwareTier) -> (u32, u32, f64, f64) {
    match tier {
        HardwareTier::Modern => (1920, 1080, 30.0, 0.07),
        HardwareTier::Standard => (1600, 900, 30.0, 0.06),
        HardwareTier::Legacy => (1280, 720, 24.0, 0.055),
    }
}

#[derive(Debug, Clone, Default)]
pub struct AdaptiveGovernor {
    level: u8,
    over_streak: u8,
    calm_streak: u8,
    last_cpu_pct: f32,
}

impl AdaptiveGovernor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cpu_budget_pct(tier: HardwareTier, is_sw_decode: bool) -> f32 {
        match tier {
            HardwareTier::Modern => 6.0,
            HardwareTier::Standard => 4.0,
            HardwareTier::Legacy => {
                if is_sw_decode {
                    4.5
                } else {
                    3.5
                }
            }
        }
    }

    pub fn observe(
        &mut self,
        process_cpu_pct: f32,
        late_or_stale_delta: u64,
        is_sw_decode: bool,
        tier: HardwareTier,
        mode: AdaptiveMode,
    ) -> u8 {
        self.last_cpu_pct = process_cpu_pct.clamp(0.0, 100.0);
        if mode == AdaptiveMode::Quality {
            self.reset();
            return 0;
        }
        let budget = Self::cpu_budget_pct(tier, is_sw_decode);
        if process_cpu_pct >= 35.0 {
            self.calm_streak = 0;
            self.over_streak = 0;
            self.level = self.level.clamp(2, 3);
        } else if process_cpu_pct >= 20.0 {
            self.calm_streak = 0;
            self.over_streak = 0;
            self.level = (self.level + 1).min(3);
        } else if process_cpu_pct > budget || late_or_stale_delta >= 8 {
            self.calm_streak = 0;
            if late_or_stale_delta >= 8 {
                self.level = (self.level + 1).min(3);
                self.over_streak = 0;
            } else {
                self.over_streak = self.over_streak.saturating_add(1);
                if self.over_streak >= 2 {
                    self.level = (self.level + 1).min(3);
                    self.over_streak = 0;
                }
            }
        } else if process_cpu_pct < budget * 0.55 && late_or_stale_delta == 0 {
            self.over_streak = 0;
            if self.level > 0 {
                self.calm_streak = self.calm_streak.saturating_add(1);
                if self.calm_streak >= 3 {
                    self.level -= 1;
                    self.calm_streak = 0;
                }
            }
        } else {
            self.over_streak = 0;
            self.calm_streak = 0;
        }
        self.level
    }

    pub fn reset(&mut self) {
        self.level = 0;
        self.over_streak = 0;
        self.calm_streak = 0;
    }

    pub fn level(&self) -> u8 {
        self.level
    }

    pub fn last_cpu_pct(&self) -> f32 {
        self.last_cpu_pct
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{FULLSCREEN, PAUSED};

    #[test]
    fn classify_hardware_separates_modern_igpu_standard_and_legacy() {
        let modern_dgpu = HardwareFacts {
            logical_cpus: 16,
            total_ram_mb: 16384,
            dedicated_vram_mb: 8192,
            shared_mem_mb: 8192,
            feature_level_major: 11,
            feature_level_minor: 1,
            is_warp: false,
            supports_dcomp_nv12: true,
            supports_nv12_srv: true,
            hw_h264_1080p: true,
        };
        assert_eq!(classify_hardware(&modern_dgpu), HardwareTier::Modern);

        // Modern iGPU (e.g. Iris Xe / 780M) with tiny dedicated VRAM but large shared RAM.
        let modern_igpu = HardwareFacts {
            dedicated_vram_mb: 128,
            shared_mem_mb: 7900,
            ..modern_dgpu
        };
        assert_eq!(classify_hardware(&modern_igpu), HardwareTier::Modern);

        // Older 4-core or missing dcomp_nv12 falls back to Standard.
        let standard = HardwareFacts {
            logical_cpus: 4,
            supports_dcomp_nv12: false,
            ..modern_dgpu
        };
        assert_eq!(classify_hardware(&standard), HardwareTier::Standard);

        // FL 10_x, dual-core, WARP, <4GB RAM, or missing HW H.264 -> Legacy.
        assert_eq!(
            classify_hardware(&HardwareFacts {
                feature_level_major: 10,
                ..modern_dgpu
            }),
            HardwareTier::Legacy
        );
        assert_eq!(
            classify_hardware(&HardwareFacts {
                logical_cpus: 2,
                ..modern_dgpu
            }),
            HardwareTier::Legacy
        );
        assert_eq!(
            classify_hardware(&HardwareFacts {
                total_ram_mb: 2048,
                ..modern_dgpu
            }),
            HardwareTier::Legacy
        );
        assert_eq!(
            classify_hardware(&HardwareFacts {
                hw_h264_1080p: false,
                ..modern_dgpu
            }),
            HardwareTier::Legacy
        );
        assert_eq!(
            classify_hardware(&HardwareFacts {
                is_warp: true,
                ..modern_dgpu
            }),
            HardwareTier::Legacy
        );

        // 15–20-year-old PC (FL 9_1, 1 CPU core, 1.5 GB RAM, 128 MB VRAM, no HW H.264) -> Legacy.
        let vintage_pc = HardwareFacts {
            logical_cpus: 1,
            total_ram_mb: 1536,
            dedicated_vram_mb: 128,
            shared_mem_mb: 512,
            feature_level_major: 9,
            feature_level_minor: 1,
            is_warp: false,
            supports_dcomp_nv12: false,
            supports_nv12_srv: false,
            hw_h264_1080p: false,
        };
        assert_eq!(classify_hardware(&vintage_pc), HardwareTier::Legacy);
        assert_eq!(optimizer_caps_for_tier(HardwareTier::Legacy), (1280, 720, 24.0, 0.055));
    }

    #[test]
    fn compute_adaptive_profile_respects_tiers_modes_and_governor() {
        let m0 = compute_adaptive_profile(HardwareTier::Modern, AdaptiveMode::Auto, 0, false);
        assert_eq!(m0.render_scale_pct, 100);
        assert_eq!(m0.max_swapchain_size, (0, 0));
        assert_eq!(m0.adaptive_fps_cap, 0);
        assert!(m0.allow_crossfade);
        assert_eq!(m0.partial_occlusion_pct, 100);
        assert_eq!(m0.hud_min_refresh_ms, 0);
        assert!(!m0.media_eco_qos);

        let s0 = compute_adaptive_profile(HardwareTier::Standard, AdaptiveMode::Auto, 0, false);
        assert_eq!(s0.render_scale_pct, 85);
        assert_eq!(s0.max_swapchain_size, (1600, 900));
        assert_eq!(s0.adaptive_fps_cap, 30);
        assert!(s0.allow_crossfade);
        assert_eq!(s0.partial_occlusion_pct, 85);
        assert_eq!(s0.hud_min_refresh_ms, 3000);
        assert!(s0.media_eco_qos);

        let m1 = compute_adaptive_profile(HardwareTier::Modern, AdaptiveMode::Auto, 1, false);
        assert_eq!(m1.governor_level, 1);
        assert_eq!(m1.adaptive_fps_cap, 0, "Modern level 1 must not cap FPS");
        let m2 = compute_adaptive_profile(HardwareTier::Modern, AdaptiveMode::Auto, 2, false);
        assert_eq!(m2.adaptive_fps_cap, 30);

        let l0 = compute_adaptive_profile(HardwareTier::Legacy, AdaptiveMode::Auto, 0, false);
        assert_eq!(l0.render_scale_pct, 70);
        assert_eq!(l0.max_swapchain_size, (1280, 720));
        assert_eq!(l0.adaptive_fps_cap, 24);
        assert!(!l0.allow_crossfade);
        assert_eq!(l0.partial_occlusion_pct, 85);
        assert_eq!(l0.hud_min_refresh_ms, 5000);
        assert!(l0.media_eco_qos);

        let l3 = compute_adaptive_profile(HardwareTier::Legacy, AdaptiveMode::Auto, 9, false);
        assert_eq!(l3.governor_level, 3);
        assert_eq!(l3.render_scale_pct, 60);
        assert_eq!(l3.adaptive_fps_cap, 12);

        let q = compute_adaptive_profile(HardwareTier::Legacy, AdaptiveMode::Quality, 3, true);
        assert_eq!(q.governor_level, 0);
        assert_eq!(q.render_scale_pct, 100);
        assert_eq!(q.max_swapchain_size, (0, 0));
        assert_eq!(q.adaptive_fps_cap, 0);
        assert_eq!(q.partial_occlusion_pct, 100);
        assert_eq!(q.hud_min_refresh_ms, 0);
    }

    #[test]
    fn governor_escalates_on_sustained_load_or_drops_and_recovers_with_hysteresis() {
        let mut gov = AdaptiveGovernor::new();
        assert_eq!(gov.level(), 0);
        // Single spike does not escalate immediately.
        assert_eq!(
            gov.observe(10.0, 0, false, HardwareTier::Standard, AdaptiveMode::Auto),
            0
        );
        // Second consecutive spike escalates to level 1.
        assert_eq!(
            gov.observe(10.0, 0, false, HardwareTier::Standard, AdaptiveMode::Auto),
            1
        );
        // Heavy frame drops escalate immediately.
        assert_eq!(
            gov.observe(2.0, 8, false, HardwareTier::Standard, AdaptiveMode::Auto),
            2
        );
        // Recovery requires 3 calm samples below 55% of budget.
        assert_eq!(
            gov.observe(1.0, 0, false, HardwareTier::Standard, AdaptiveMode::Auto),
            2
        );
        assert_eq!(
            gov.observe(1.0, 0, false, HardwareTier::Standard, AdaptiveMode::Auto),
            2
        );
        assert_eq!(
            gov.observe(1.0, 0, false, HardwareTier::Standard, AdaptiveMode::Auto),
            1
        );
        // Quality mode resets governor immediately.
        assert_eq!(
            gov.observe(25.0, 10, true, HardwareTier::Legacy, AdaptiveMode::Quality),
            0
        );
        assert_eq!(gov.last_cpu_pct(), 25.0);

        // Severe CPU spikes (>= 20% and >= 35%) escalate immediately without streak delay.
        let mut spike = AdaptiveGovernor::new();
        assert_eq!(
            spike.observe(22.0, 0, false, HardwareTier::Modern, AdaptiveMode::Auto),
            1
        );
        assert_eq!(
            spike.observe(40.0, 0, false, HardwareTier::Modern, AdaptiveMode::Auto),
            2
        );
    }

    #[test]
    fn helpers_handle_fps_caps_partial_coverage_and_preunlock_prime() {
        assert_eq!(effective_fps_cap(0, 0), 0);
        assert_eq!(effective_fps_cap(60, 0), 60);
        assert_eq!(effective_fps_cap(0, 24), 24);
        assert_eq!(effective_fps_cap(60, 24), 24);
        assert_eq!(effective_fps_cap(20, 30), 20);

        let partial_84 = CoverageResult {
            state: State::Partial,
            covered_area: 84,
            target_area: 100,
            rectangles: 1,
        };
        let partial_85 = CoverageResult {
            covered_area: 85,
            ..partial_84
        };
        let full = CoverageResult {
            state: State::Covered,
            covered_area: 100,
            target_area: 100,
            rectangles: 1,
        };
        assert!(!is_effectively_covered(partial_84, 85));
        assert!(is_effectively_covered(partial_85, 85));
        assert!(!is_effectively_covered(partial_85, 100));
        assert!(is_effectively_covered(full, 100));

        assert!(allow_preunlock_prime(LOCKED, 0, false, false));
        assert!(!allow_preunlock_prime(LOCKED, 1, false, false));
        assert!(!allow_preunlock_prime(LOCKED | PAUSED, 0, false, false));
        assert!(!allow_preunlock_prime(LOCKED | FULLSCREEN, 0, false, false));
        assert!(!allow_preunlock_prime(0, 0, false, false));
        assert!(!allow_preunlock_prime(LOCKED, 0, true, false));
        assert!(!allow_preunlock_prime(LOCKED, 0, false, true));
    }
}
