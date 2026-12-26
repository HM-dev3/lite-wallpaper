//! Atmospheric monochrome winter snowfall & polar frost aurora engine (`Obsidian Atelier`).
//! Deterministic LCG initialization (zero `rand` dependency), pure achromatic white
//! (`0xFFFFFF`), 4 parallax depth layers with rotating 6-branch dendritic crystals and
//! soft foreground bokeh orbs, plus smooth cursor wind-wake physics.

use crate::canvas::Canvas;
use crate::layout::Rect;
use std::f32::consts::{PI, TAU};

const SNOW_WHITE: u32 = 0xFFFFFF;
const LAYER0_COUNT: usize = 40;
const LAYER1_COUNT: usize = 36;
const LAYER2_COUNT: usize = 22;
const LAYER3_COUNT: usize = 12;
const FLAKE_COUNT: usize = LAYER0_COUNT + LAYER1_COUNT + LAYER2_COUNT + LAYER3_COUNT;

#[derive(Clone, Copy, Debug)]
struct Flake {
    /// Normalized position in `[0.0, 1.0]` until scaled, then stored in DIPs.
    x: f32,
    y: f32,
    layer: u8,
    radius: f32,
    alpha: f32,
    vx: f32,
    vy: f32,
    extra_vx: f32,
    extra_vy: f32,
    sway_amp: f32,
    sway_freq: f32,
    phase: f32,
    crystal_arm: f32,
    rot: f32,
    rot_vel: f32,
}

#[derive(Clone, Debug)]
pub struct SnowField {
    flakes: Vec<Flake>,
    time: f32,
    scaled_w: f32,
    scaled_h: f32,
}

struct Lcg(u64);

impl Lcg {
    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as u32
    }

    fn unit(&mut self) -> f32 {
        (self.next_u32() as f32) / (u32::MAX as f32)
    }

    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }
}

impl Default for SnowField {
    fn default() -> Self {
        Self::new()
    }
}

impl SnowField {
    pub fn new() -> Self {
        let mut rng = Lcg(0x0B51_D1A4_2026_1226);
        let mut flakes = Vec::with_capacity(FLAKE_COUNT);
        for i in 0..FLAKE_COUNT {
            let layer = if i < LAYER0_COUNT {
                0u8
            } else if i < LAYER0_COUNT + LAYER1_COUNT {
                1u8
            } else if i < LAYER0_COUNT + LAYER1_COUNT + LAYER2_COUNT {
                2u8
            } else {
                3u8
            };
            let (radius, alpha, vx, vy, sway_amp, sway_freq, crystal_arm, rot_vel) = match layer {
                0 => (
                    rng.range(0.80, 1.35),
                    rng.range(0.10, 0.22),
                    rng.range(-4.5, -1.2),
                    rng.range(12.0, 20.0),
                    rng.range(5.0, 10.0),
                    rng.range(0.45, 0.85),
                    0.0,
                    0.0,
                ),
                1 => (
                    rng.range(1.50, 2.40),
                    rng.range(0.24, 0.42),
                    rng.range(-8.0, -2.2),
                    rng.range(22.0, 35.0),
                    rng.range(10.0, 18.0),
                    rng.range(0.55, 1.00),
                    0.0,
                    0.0,
                ),
                2 => {
                    let sign = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
                    (
                        rng.range(1.1, 1.8),
                        rng.range(0.32, 0.58),
                        rng.range(-10.5, -3.5),
                        rng.range(24.0, 38.0),
                        rng.range(13.0, 22.0),
                        rng.range(0.60, 1.12),
                        rng.range(3.2, 5.4),
                        sign * rng.range(0.22, 0.58),
                    )
                }
                _ => (
                    rng.range(7.0, 15.0),
                    rng.range(0.05, 0.11),
                    rng.range(-14.0, -5.0),
                    rng.range(16.0, 28.0),
                    rng.range(16.0, 26.0),
                    rng.range(0.38, 0.72),
                    0.0,
                    0.0,
                ),
            };
            flakes.push(Flake {
                x: rng.unit(),
                y: rng.unit(),
                layer,
                radius,
                alpha,
                vx,
                vy,
                extra_vx: 0.0,
                extra_vy: 0.0,
                sway_amp,
                sway_freq,
                phase: rng.range(0.0, TAU),
                crystal_arm,
                rot: rng.range(0.0, TAU),
                rot_vel,
            });
        }
        Self {
            flakes,
            time: 0.0,
            scaled_w: 0.0,
            scaled_h: 0.0,
        }
    }

    pub fn ensure_viewport(&mut self, width: f32, height: f32) {
        if width <= 1.0 || height <= 1.0 {
            return;
        }
        if self.scaled_w <= 1.0 || self.scaled_h <= 1.0 {
            for f in &mut self.flakes {
                f.x *= width;
                f.y *= height;
            }
            self.scaled_w = width;
            self.scaled_h = height;
        } else if (self.scaled_w - width).abs() > 2.0 || (self.scaled_h - height).abs() > 2.0 {
            let sx = width / self.scaled_w;
            let sy = height / self.scaled_h;
            for f in &mut self.flakes {
                f.x = (f.x * sx).rem_euclid(width);
                f.y = (f.y * sy).rem_euclid(height);
            }
            self.scaled_w = width;
            self.scaled_h = height;
        }
    }

    /// Advances snowfall, crystal rotation, and aerodynamic cursor wind wake.
    /// `cursor`: optional `(cx, cy, cvx, cvy)` in DIPs / DIPs-per-second.
    pub fn step(
        &mut self,
        dt_secs: f32,
        width: f32,
        height: f32,
        wind_bias: f32,
        cursor: Option<(f32, f32, f32, f32)>,
    ) {
        if width <= 1.0 || height <= 1.0 {
            return;
        }
        self.ensure_viewport(width, height);
        let dt = if dt_secs.is_finite() {
            dt_secs.clamp(0.0, 0.08)
        } else {
            0.0
        };
        let wind = if wind_bias.is_finite() {
            wind_bias.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        self.time += dt;
        let pad = 22.0;
        let span_w = width + pad * 2.0;
        let span_h = height + pad * 2.0;
        let damp = (-dt * 2.6).exp();
        let wake_r = 145.0_f32;
        let wake_r2 = wake_r * wake_r;

        let valid_cursor = cursor.and_then(|(cx, cy, cvx, cvy)| {
            if cx.is_finite() && cy.is_finite() && cvx.is_finite() && cvy.is_finite() {
                let speed = (cvx * cvx + cvy * cvy).sqrt();
                (speed > 15.0).then_some((cx, cy, cvx, cvy))
            } else {
                None
            }
        });

        for f in &mut self.flakes {
            let parallax = match f.layer {
                0 => 4.0,
                1 => 9.5,
                2 => 14.0,
                _ => 19.0,
            };
            if let Some((cx, cy, cvx, cvy)) = valid_cursor {
                let dx = f.x - cx;
                let dy = f.y - cy;
                let d2 = dx * dx + dy * dy;
                if d2 < wake_r2 && d2 > 1.0 {
                    let dist = d2.sqrt();
                    let falloff = (1.0 - dist / wake_r).powi(2);
                    let layer_scale = 0.35 + f.layer as f32 * 0.25;
                    let nx = dx / dist;
                    let ny = dy / dist;
                    // Gentle push + cross-swirl wake trailing pointer motion.
                    let swirl_x = -ny * 28.0 * falloff;
                    let swirl_y = nx * 16.0 * falloff;
                    f.extra_vx = (f.extra_vx + (cvx * 0.26 * falloff + swirl_x) * layer_scale * dt * 8.0)
                        .clamp(-120.0, 120.0);
                    f.extra_vy = (f.extra_vy + (cvy * 0.20 * falloff + swirl_y) * layer_scale * dt * 8.0)
                        .clamp(-120.0, 120.0);
                }
            }
            f.extra_vx *= damp;
            f.extra_vy *= damp;
            let sway = (self.time * f.sway_freq + f.phase).sin() * f.sway_amp * dt * 0.44;
            f.x += (f.vx + wind * parallax + f.extra_vx) * dt + sway;
            f.y += (f.vy + f.extra_vy) * dt;
            if f.layer == 2 {
                f.rot = (f.rot + (f.rot_vel + f.extra_vx * 0.008) * dt).rem_euclid(TAU);
            }
            if f.x < -pad {
                f.x += span_w;
            } else if f.x > width + pad {
                f.x -= span_w;
            }
            if f.y > height + pad {
                f.y -= span_h;
            } else if f.y < -pad {
                f.y += span_h;
            }
        }
    }

    /// Draws gliding polar frost aurora mist + all 4 snowfall depth layers across
    /// the obsidian void behind controls.
    pub fn paint_backdrop(&self, c: &mut Canvas, width: f32, height: f32, time_secs: f32) {
        if width <= 1.0 || height <= 1.0 {
            return;
        }
        // Subtle gliding monochrome Polar Frost Aurora mist lobes along the upper sky.
        let lobes: [(f32, f32, f32, f32, f32); 3] = [
            (0.26, 0.14, 0.18, 0.42, 0.052),
            (0.55, 0.22, 0.21, 0.48, 0.044),
            (0.80, 0.18, 0.15, 0.36, 0.036),
        ];
        for (i, &(base_x, amp_x, freq, rad_frac, peak_a)) in lobes.iter().enumerate() {
            let phase = i as f32 * 2.094;
            let ax = width * (base_x + amp_x * (time_secs * freq + phase).sin());
            let ay = height * (0.04 + 0.035 * (time_secs * (freq * 0.7) + phase).cos());
            let rx = width * rad_frac;
            let ry = height * 0.40;
            c.fill_radial_light(
                Rect::new(0.0, 0.0, width, height * 0.62),
                ax,
                ay,
                rx,
                ry,
                (SNOW_WHITE, peak_a),
                (SNOW_WHITE, peak_a * 0.32),
                (SNOW_WHITE, 0.0),
            );
        }

        let unscaled = self.scaled_w <= 1.0 || self.scaled_h <= 1.0;
        for f in &self.flakes {
            let x = if unscaled { f.x * width } else { f.x };
            let y = if unscaled { f.y * height } else { f.y };
            if x < -26.0 || x > width + 26.0 || y < -26.0 || y > height + 26.0 {
                continue;
            }
            match f.layer {
                0 => {
                    c.dot_rgba(x, y, f.radius, SNOW_WHITE, f.alpha);
                }
                1 => {
                    let aura = f.radius * 2.5;
                    c.fill_radial_light(
                        Rect::new(x - aura, y - aura, aura * 2.0, aura * 2.0),
                        x,
                        y,
                        aura,
                        aura,
                        (SNOW_WHITE, f.alpha * 0.30),
                        (SNOW_WHITE, f.alpha * 0.10),
                        (SNOW_WHITE, 0.0),
                    );
                    c.dot_rgba(x, y, f.radius, SNOW_WHITE, f.alpha);
                }
                2 => {
                    // Silky smooth slow sheen (no harsh blinking).
                    let sheen = 0.85 + 0.15 * (time_secs * 0.75 + f.phase).sin();
                    let halo = f.crystal_arm * 2.1;
                    c.fill_radial_light(
                        Rect::new(x - halo, y - halo, halo * 2.0, halo * 2.0),
                        x,
                        y,
                        halo,
                        halo,
                        (SNOW_WHITE, f.alpha * 0.22 * sheen),
                        (SNOW_WHITE, f.alpha * 0.06 * sheen),
                        (SNOW_WHITE, 0.0),
                    );
                    draw_dendrite(c, x, y, f.crystal_arm, f.rot, f.alpha * sheen);
                }
                _ => {
                    // Cinema foreground bokeh snow orb.
                    let sheen = 0.88 + 0.12 * (time_secs * 0.45 + f.phase).sin();
                    let r = f.radius;
                    c.fill_radial_light(
                        Rect::new(x - r, y - r, r * 2.0, r * 2.0),
                        x,
                        y,
                        r,
                        r,
                        (SNOW_WHITE, f.alpha * sheen),
                        (SNOW_WHITE, f.alpha * 0.45 * sheen),
                        (SNOW_WHITE, 0.0),
                    );
                }
            }
        }
    }

    /// Subtle foreground dendrites and bokeh glints restricted to outer chrome margins
    /// so text and interactive controls stay crystal clear.
    pub fn paint_foreground_glints(
        &self,
        c: &mut Canvas,
        rail_w: f32,
        header_h: f32,
        width: f32,
        height: f32,
        time_secs: f32,
    ) {
        if width <= 1.0 || height <= 1.0 {
            return;
        }
        let unscaled = self.scaled_w <= 1.0 || self.scaled_h <= 1.0;
        for f in &self.flakes {
            if f.layer < 2 {
                continue;
            }
            let x = if unscaled { f.x * width } else { f.x };
            let y = if unscaled { f.y * height } else { f.y };
            let in_chrome = y <= header_h || x <= rail_w || x >= width - 18.0;
            if !in_chrome {
                continue;
            }
            if f.layer == 2 {
                let sheen = 0.85 + 0.15 * (time_secs * 0.75 + f.phase).sin();
                draw_dendrite(c, x, y, f.crystal_arm * 1.08, f.rot, f.alpha * 0.72 * sheen);
            } else {
                let r = f.radius * 0.85;
                c.fill_radial_light(
                    Rect::new(x - r, y - r, r * 2.0, r * 2.0),
                    x,
                    y,
                    r,
                    r,
                    (SNOW_WHITE, f.alpha * 0.55),
                    (SNOW_WHITE, f.alpha * 0.20),
                    (SNOW_WHITE, 0.0),
                );
            }
        }
    }
}

/// Draws a rotating 6-branch dendritic ice crystal with fine V-barbs on each arm.
fn draw_dendrite(c: &mut Canvas, cx: f32, cy: f32, arm: f32, rot: f32, alpha: f32) {
    let barb_len = arm * 0.36;
    let barb_pos = arm * 0.58;
    for k in 0..3 {
        let a = rot + k as f32 * (PI / 3.0);
        let dx = a.cos() * arm;
        let dy = a.sin() * arm;
        c.line_rgba(cx - dx, cy - dy, cx + dx, cy + dy, SNOW_WHITE, alpha, 0.90);
        for side in [-1.0_f32, 1.0] {
            let bx = cx + a.cos() * barb_pos * side;
            let by = cy + a.sin() * barb_pos * side;
            let dir = if side > 0.0 { a } else { a + PI };
            let b1 = dir + 2.38;
            let b2 = dir - 2.38;
            c.line_rgba(
                bx,
                by,
                bx + b1.cos() * barb_len,
                by + b1.sin() * barb_len,
                SNOW_WHITE,
                alpha * 0.82,
                0.70,
            );
            c.line_rgba(
                bx,
                by,
                bx + b2.cos() * barb_len,
                by + b2.sin() * barb_len,
                SNOW_WHITE,
                alpha * 0.82,
                0.70,
            );
        }
    }
    c.dot_rgba(cx, cy, 0.85, SNOW_WHITE, alpha.min(0.85));
}

#[cfg(test)]
mod tests {
    use super::{SnowField, FLAKE_COUNT, LAYER2_COUNT, LAYER3_COUNT, SNOW_WHITE};

    #[test]
    fn snow_field_initializes_deterministically_and_monochrome() {
        let a = SnowField::new();
        let b = SnowField::new();
        assert_eq!(a.flakes.len(), FLAKE_COUNT);
        assert_eq!(a.flakes.len(), 110);
        assert_eq!(a.flakes.iter().filter(|f| f.layer == 2).count(), LAYER2_COUNT);
        assert_eq!(a.flakes.iter().filter(|f| f.layer == 3).count(), LAYER3_COUNT);
        for (fa, fb) in a.flakes.iter().zip(b.flakes.iter()) {
            assert_eq!(fa.x.to_bits(), fb.x.to_bits());
            assert_eq!(fa.y.to_bits(), fb.y.to_bits());
            assert_eq!(fa.layer, fb.layer);
            assert_eq!(fa.rot.to_bits(), fb.rot.to_bits());
        }
        let r = (SNOW_WHITE >> 16) & 0xFF;
        let g = (SNOW_WHITE >> 8) & 0xFF;
        let bl = SNOW_WHITE & 0xFF;
        assert!(r == g && g == bl);
    }

    #[test]
    fn snow_field_wraps_cleanly_without_nan_after_100_steps() {
        let mut s = SnowField::new();
        let w = 1580.0;
        let h = 900.0;
        for i in 0..100 {
            let wind = ((i as f32) * 0.1).sin();
            s.step(0.033, w, h, wind, None);
        }
        assert!(s.time > 3.0);
        for f in &s.flakes {
            assert!(f.x.is_finite() && f.y.is_finite() && f.rot.is_finite());
            assert!(f.x >= -23.0 && f.x <= w + 23.0, "x out of bounds: {}", f.x);
            assert!(f.y >= -23.0 && f.y <= h + 23.0, "y out of bounds: {}", f.y);
        }
    }

    #[test]
    fn snow_field_cursor_wake_stays_finite() {
        let mut s = SnowField::new();
        let w = 1580.0;
        let h = 900.0;
        s.ensure_viewport(w, h);
        // Move cursor rapidly across the center and verify wake accelerates nearby flakes cleanly.
        for i in 0..30 {
            let cx = 400.0 + i as f32 * 22.0;
            s.step(0.033, w, h, 0.2, Some((cx, 420.0, 660.0, -80.0)));
        }
        for f in &s.flakes {
            assert!(f.extra_vx.is_finite() && f.extra_vy.is_finite());
            assert!(f.extra_vx.abs() <= 120.01 && f.extra_vy.abs() <= 120.01);
        }
        // Extreme / NaN cursor values must never poison state.
        s.step(0.033, w, h, f32::NAN, Some((f32::NAN, 100.0, 500.0, 0.0)));
        for f in &s.flakes {
            assert!(f.x.is_finite() && f.y.is_finite() && f.extra_vx.is_finite());
        }
    }
}
