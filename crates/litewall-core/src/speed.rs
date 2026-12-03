//! Two logarithmic halves. The widget and persisted value stay in milli-x.

pub const SPEED_PRESETS: [i32; 10] = [100, 250, 500, 750, 1000, 1250, 1500, 2000, 3000, 4000];

pub fn speed_fraction(milli: i32) -> f64 {
    let speed = f64::from(milli.clamp(100, 4000)) / 1000.0;
    if speed <= 1.0 {
        0.5 * (speed / 0.1).ln() / 10.0_f64.ln()
    } else {
        0.5 + 0.5 * speed.ln() / 4.0_f64.ln()
    }
}

pub fn speed_from_fraction(fraction: f64) -> i32 {
    let t = fraction.clamp(0.0, 1.0);
    if (t - 0.5).abs() < 0.006 {
        return 1000;
    }
    let rate = if t <= 0.5 {
        0.1 * 10.0_f64.powf(t * 2.0)
    } else {
        4.0_f64.powf((t - 0.5) * 2.0)
    };
    ((rate * 100.0).round() as i32 * 10).clamp(100, 4000)
}
