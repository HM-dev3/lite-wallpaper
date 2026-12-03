use crate::config::{field, keys};
use crate::json::Json;
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VisualSettings {
    /// brightness, contrast, saturation, hue, sharpness
    pub values: [i32; 5],
}

impl VisualSettings {
    pub fn neutral(&self) -> bool {
        self.values == [0; 5]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BehaviorSettings {
    pub fullscreen: String,
    pub focus: String,
    pub covered: String,
    pub power: String,
}

impl Default for BehaviorSettings {
    fn default() -> Self {
        Self {
            fullscreen: "pause".into(),
            focus: "keep".into(),
            covered: "pause".into(),
            power: "reduce".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSettings {
    pub muted: bool,
    pub volume: i32,
    pub auto_mute_other_audio: bool,
    pub auto_mute_fullscreen: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            muted: true,
            volume: 50,
            auto_mute_other_audio: true,
            auto_mute_fullscreen: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaybackSettings {
    pub rate_milli: i32,
    pub fps_cap: u32,
    pub visual: VisualSettings,
    pub behavior: BehaviorSettings,
    pub audio: AudioSettings,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            rate_milli: 1000,
            fps_cap: 0,
            visual: VisualSettings::default(),
            behavior: BehaviorSettings::default(),
            audio: AudioSettings::default(),
        }
    }
}

impl PlaybackSettings {
    pub fn effective_rate(&self, conserving: bool) -> i32 {
        if conserving && self.behavior.power == "reduce" {
            self.rate_milli / 2
        } else {
            self.rate_milli
        }
    }

    pub fn json(&self) -> Json {
        let mut value = Json::object();
        value
            .set("speed", f64::from(self.rate_milli) / 1000.0)
            .set("fps_cap", f64::from(self.fps_cap));
        let mut visual = Json::object();
        const NAMES: [&str; 5] = ["brightness", "contrast", "saturation", "hue", "sharpness"];
        for (index, name) in NAMES.iter().enumerate() {
            visual.set(*name, self.visual.values[index]);
        }
        let mut behavior = Json::object();
        behavior
            .set("fullscreen", self.behavior.fullscreen.clone())
            .set("focus", self.behavior.focus.clone())
            .set("covered", self.behavior.covered.clone())
            .set("power", self.behavior.power.clone());
        let mut audio = Json::object();
        audio
            .set("muted", self.audio.muted)
            .set("volume", f64::from(self.audio.volume))
            .set("auto_mute_other_audio", self.audio.auto_mute_other_audio)
            .set("auto_mute_fullscreen", self.audio.auto_mute_fullscreen);
        value
            .set("visual", visual)
            .set("behavior", behavior)
            .set("audio", audio);
        value
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(value, &["speed", "fps_cap", "visual", "behavior", "audio"])?;
        let mut settings = PlaybackSettings::default();
        if let Some(speed) = value.get("speed") {
            let speed = speed
                .as_f64()
                .ok_or_else(|| crate::Error::new("invalid speed"))?;
            if !speed.is_finite() {
                return Err(crate::Error::new("invalid speed"));
            }
            let milli = (speed * 1000.0).round();
            if speed < 0.10 || speed > 4.00 || (speed * 1000.0 - milli).abs() > 0.000001 {
                return Err(crate::Error::new(
                    "Playback speed must be 0.10–4.00 with at most three decimal places",
                ));
            }
            settings.rate_milli = milli as i32;
        }
        if let Some(fps_cap) = value.get("fps_cap") {
            let x = fps_cap
                .as_f64()
                .ok_or_else(|| crate::Error::new("invalid fps_cap"))?;
            if !x.is_finite() || x != x.round() || x < 0.0 || x > 240.0 {
                return Err(crate::Error::new("invalid fps_cap"));
            }
            let cap = x as u32;
            if !matches!(cap, 0 | 30 | 60 | 120) {
                return Err(crate::Error::new("fps_cap must be 0, 30, 60 or 120"));
            }
            settings.fps_cap = cap;
        }
        if let Some(visual) = value.get("visual") {
            keys(
                visual,
                &["brightness", "contrast", "saturation", "hue", "sharpness"],
            )?;
            const NAMES: [&str; 5] = ["brightness", "contrast", "saturation", "hue", "sharpness"];
            const MINIMUMS: [i32; 5] = [-100, -100, -100, -100, 0];
            for (index, name) in NAMES.iter().enumerate() {
                if let Some(number) = visual.get(name) {
                    let x = number
                        .as_f64()
                        .ok_or_else(|| crate::Error::new("invalid visual setting"))?;
                    if !x.is_finite()
                        || x < f64::from(MINIMUMS[index])
                        || x > 100.0
                        || x != x.round()
                    {
                        return Err(crate::Error::new("invalid visual setting"));
                    }
                    settings.visual.values[index] = x as i32;
                }
            }
        }
        if let Some(behavior) = value.get("behavior") {
            keys(behavior, &["fullscreen", "focus", "covered", "power"])?;
            settings.behavior.fullscreen = field(behavior, "fullscreen", "pause")?;
            settings.behavior.focus = field(behavior, "focus", "keep")?;
            settings.behavior.covered = field(behavior, "covered", "pause")?;
            settings.behavior.power = field(behavior, "power", "reduce")?;
            if !matches!(
                settings.behavior.fullscreen.as_str(),
                "pause" | "keep" | "release"
            ) || !matches!(settings.behavior.focus.as_str(), "keep" | "pause")
                || !matches!(settings.behavior.covered.as_str(), "keep" | "pause")
                || !matches!(
                    settings.behavior.power.as_str(),
                    "normal" | "reduce" | "pause"
                )
            {
                return Err(crate::Error::new("invalid behavior setting"));
            }
        }
        if let Some(audio) = value.get("audio") {
            keys(
                audio,
                &[
                    "muted",
                    "volume",
                    "auto_mute_other_audio",
                    "auto_mute_fullscreen",
                ],
            )?;
            if let Some(muted) = audio.get("muted") {
                settings.audio.muted = muted
                    .as_bool()
                    .ok_or_else(|| crate::Error::new("invalid audio setting"))?;
            }
            if let Some(volume) = audio.get("volume") {
                let x = volume
                    .as_f64()
                    .ok_or_else(|| crate::Error::new("invalid audio setting"))?;
                if !x.is_finite() || x != x.round() || !(0.0..=100.0).contains(&x) {
                    return Err(crate::Error::new("invalid audio setting"));
                }
                settings.audio.volume = x as i32;
            }
            if let Some(other) = audio.get("auto_mute_other_audio") {
                settings.audio.auto_mute_other_audio = other
                    .as_bool()
                    .ok_or_else(|| crate::Error::new("invalid audio setting"))?;
            }
            if let Some(fs) = audio.get("auto_mute_fullscreen") {
                settings.audio.auto_mute_fullscreen = fs
                    .as_bool()
                    .ok_or_else(|| crate::Error::new("invalid audio setting"))?;
            }
        }
        Ok(settings)
    }
}

pub fn performance_preset(name: &str) -> Result<PlaybackSettings> {
    let mut settings = PlaybackSettings::default();
    match name {
        "efficiency" => {
            settings.behavior.fullscreen = "release".into();
            settings.behavior.power = "pause".into();
        }
        "balanced" => {
            settings.behavior.power = "reduce".into();
        }
        "always" => {
            settings.behavior = BehaviorSettings {
                fullscreen: "keep".into(),
                focus: "keep".into(),
                covered: "keep".into(),
                power: "normal".into(),
            };
        }
        _ => return Err(crate::Error::new("Unknown performance preset")),
    }
    Ok(settings)
}
