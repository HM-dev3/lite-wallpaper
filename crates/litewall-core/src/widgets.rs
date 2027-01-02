//! Platform-independent configuration, 54-widget catalog metadata, JSON serialization,
//! placement helpers, and pure logic formatters (Word Clock, Calendar, Dot-Matrix, Math, World TZ,
//! Countdown, Life Progress, BCD Clock, Solar/Lunar, LRC Lyrics, GitHub Heatmap, FX Rates)
//! for Desktop Widgets. Zero Windows API usage.

use crate::config::{field, keys};
use crate::json::Json;
use crate::{Error, Result};

pub const MAX_WIDGETS: usize = 64;

pub const WIDGET_ACCENT_PRESETS: &[(&str, u32)] = &[
    ("Platinum", 0xF5F5F7),
    ("Nothing", 0xD71921),
    ("Silver", 0xA1A1AA),
    ("Steel", 0x94A3B8),
    ("Champagne", 0xD6C3A5),
    ("Sage", 0x86A789),
];

pub const WIDGET_SURFACES: &[(&str, &str)] = &[
    ("auto", "Auto"),
    ("glass", "Glass"),
    ("nothing", "Nothing"),
    ("clear", "Clear"),
    ("obsidian", "Obsidian"),
];

pub const WIDGET_TEXT_MODES: &[(&str, &str)] = &[
    ("auto", "Auto Ink"),
    ("light", "Light Text"),
    ("dark", "Dark Text"),
];

pub const WIDGET_VISIBILITY_RULES: &[(&str, &str)] = &[
    ("always", "Always"),
    ("music", "Music Playing"),
    ("battery", "On Battery"),
];

pub const MAX_WIDGET_PRESETS: usize = 24;

pub const WIDGET_SNAP_PRESETS: &[(&str, &str)] = &[
    ("custom", "Keep Position"),
    ("top-left", "Top Left"),
    ("top-center", "Top Center"),
    ("top-right", "Top Right"),
    ("center", "Center"),
    ("bottom-left", "Bottom Left"),
    ("bottom-center", "Bottom Center"),
    ("bottom-right", "Bottom Right"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WidgetCatalogEntry {
    pub number: u8,
    pub slug: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub default_w: u16,
    pub default_h: u16,
    pub default_surface: &'static str,
    pub default_accent: u32,
    pub default_param: &'static str,
    pub param_label: &'static str,
    pub summary: &'static str,
    pub interactive: bool,
}

/// All 54 desktop widgets (`#1-5`, `#7-16`, `#18-22`, `#25-27`, `#29-35`, `#49`, `#50-72`).
pub const WIDGET_CATALOG: &[WidgetCatalogEntry] = &[
    WidgetCatalogEntry {
        number: 1,
        slug: "mond_clock",
        name: "Mond Giant Serif Day Clock",
        category: "clocks",
        default_w: 340,
        default_h: 116,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time Format (24h / 12h)",
        summary: "Giant editorial serif weekday & clock",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 2,
        slug: "valli_clock",
        name: "JaxCore Valli Split Clock",
        category: "clocks",
        default_w: 244,
        default_h: 104,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time Format (24h / 12h)",
        summary: "Split-screen vertical time & date",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 3,
        slug: "glass_pill_clock",
        name: "ClearGlass Pill Clock + Date",
        category: "clocks",
        default_w: 274,
        default_h: 66,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time Format (24h / 12h)",
        summary: "Frosted liquid-glass pill clock",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 4,
        slug: "flip_clock",
        name: "Minimal Flip-Clock Card",
        category: "clocks",
        default_w: 236,
        default_h: 122,
        default_surface: "nothing",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time Format (24h / 12h)",
        summary: "Retro split-flap animated clock",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 5,
        slug: "swiss_analog",
        name: "Swiss Railway Analog Dial",
        category: "clocks",
        default_w: 168,
        default_h: 168,
        default_surface: "clear",
        default_accent: 0xD71921,
        default_param: "",
        param_label: "Dial Subtitle",
        summary: "Minimalist Swiss railway analog clock",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 7,
        slug: "world_clock",
        name: "Dual / World Timezone Card",
        category: "clocks",
        default_w: 332,
        default_h: 82,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "London,Tokyo",
        param_label: "World Cities (comma-separated)",
        summary: "Dual world city timezones at a glance",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 8,
        slug: "word_clock",
        name: "Typographic Word Clock",
        category: "clocks",
        default_w: 256,
        default_h: 224,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Prefix Label",
        summary: "Illuminated 11x10 English word clock",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 9,
        slug: "nothing_clock",
        name: "Nothing Dot-Matrix Clock",
        category: "nothing",
        default_w: 242,
        default_h: 104,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "24h",
        param_label: "Time Format (24h / 12h)",
        summary: "Dot-matrix Nothing OS digital clock",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 10,
        slug: "nothing_weather",
        name: "Nothing Dot-Matrix Weather",
        category: "nothing",
        default_w: 246,
        default_h: 98,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "auto",
        param_label: "Weather City (or auto)",
        summary: "Live dot-matrix temperature & forecast",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 11,
        slug: "nothing_uptime",
        name: "Nothing Uptime & Focus Dial",
        category: "nothing",
        default_w: 244,
        default_h: 98,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "25",
        param_label: "Focus Goal (minutes)",
        summary: "System uptime & click-to-start focus timer",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 12,
        slug: "nothing_twin_dials",
        name: "Nothing Twin Analog Dials",
        category: "nothing",
        default_w: 244,
        default_h: 120,
        default_surface: "clear",
        default_accent: 0xD71921,
        default_param: "cpu",
        param_label: "Right Dial (cpu / gpu / ram)",
        summary: "Twin analog clock + live CPU/GPU/RAM dial",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 13,
        slug: "nothing_ticker",
        name: "Nothing Live Stock / Crypto Ticker",
        category: "nothing",
        default_w: 262,
        default_h: 96,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "BTC,NVDA",
        param_label: "Ticker Symbols (2, comma)",
        summary: "Live crypto & stock price ticker",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 14,
        slug: "nothing_toggles",
        name: "Nothing Quick Toggle Bar",
        category: "nothing",
        default_w: 266,
        default_h: 66,
        default_surface: "nothing",
        default_accent: 0xD71921,
        default_param: "",
        param_label: "Bar Label",
        summary: "One-click Wi-Fi, Mute, Mic & Sleep bar",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 15,
        slug: "battery_ring",
        name: "Liquid-Glass Battery & BT Ring",
        category: "glass",
        default_w: 264,
        default_h: 102,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Device Label",
        summary: "Battery charge ring & Bluetooth levels",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 16,
        slug: "month_calendar",
        name: "Sequoia Clean Month Calendar",
        category: "glass",
        default_w: 256,
        default_h: 228,
        default_surface: "glass",
        default_accent: 0xD71921,
        default_param: "mon",
        param_label: "First Day (mon / sun)",
        summary: "Interactive monthly calendar with arrows",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 18,
        slug: "photo_frame",
        name: "Polaroid Glass Photo Frame",
        category: "glass",
        default_w: 220,
        default_h: 222,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Image File or Folder",
        summary: "Frameless desktop photo & slideshow frame",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 19,
        slug: "smart_summary",
        name: "VisionOS Smart Summary Header",
        category: "glass",
        default_w: 328,
        default_h: 114,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "auto",
        param_label: "Summary City (or auto)",
        summary: "Smart daily greeting, clock & status line",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 20,
        slug: "spotlight_pill",
        name: "Translucent Spotlight Pill",
        category: "glass",
        default_w: 344,
        default_h: 52,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Search Placeholder",
        summary: "Press to search apps & calculate math",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 21,
        slug: "control_center",
        name: "macOS Control Center Tile",
        category: "glass",
        default_w: 280,
        default_h: 152,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Tile Header",
        summary: "Quick volume, brightness & power sliders",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 22,
        slug: "app_dock",
        name: "Liquid-Glass App Dock Card",
        category: "glass",
        default_w: 316,
        default_h: 76,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "Explorer=explorer.exe|Browser=https://google.com|Terminal=wt.exe|Notepad=notepad.exe|Calc=calc.exe",
        param_label: "Apps (Name=Path|...)",
        summary: "Custom floating glass app launcher dock",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 25,
        slug: "vis_bubble",
        name: "VisBubble Radial Spectrum",
        category: "audio",
        default_w: 216,
        default_h: 216,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Idle Center Label",
        summary: "Minimal floating soundwave bubble",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 26,
        slug: "monstercat_eq",
        name: "Monstercat / Horizon Equalizer",
        category: "audio",
        default_w: 344,
        default_h: 112,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Bar Mode",
        summary: "Live 32-band desktop audio spectrum",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 27,
        slug: "media_pill",
        name: "Mini Floating Media Pill",
        category: "audio",
        default_w: 320,
        default_h: 68,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Idle Media Text",
        summary: "Now-playing track art & media controls",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 29,
        slug: "orbital_telemetry",
        name: "Orbital Ring Telemetry Cluster",
        category: "system",
        default_w: 284,
        default_h: 114,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Cluster Title",
        summary: "CPU, RAM & GPU circular bezel gauges",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 30,
        slug: "sparkline_graph",
        name: "Minimal Sparkline History Graph",
        category: "system",
        default_w: 276,
        default_h: 118,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "cpu",
        param_label: "Metric (cpu / gpu / ram / net)",
        summary: "Live rolling CPU/RAM/GPU history graph",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 31,
        slug: "drive_vaults",
        name: "Glass Drive Storage Vaults",
        category: "system",
        default_w: 280,
        default_h: 126,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Drive Letters (e.g. C,D)",
        summary: "Storage drive capacity & free space bars",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 32,
        slug: "net_speed_ping",
        name: "Network Speedometer & Ping",
        category: "system",
        default_w: 276,
        default_h: 108,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "1.1.1.1",
        param_label: "Ping Host IPv4",
        summary: "Live download/upload speed & latency ping",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 33,
        slug: "hw_spec_card",
        name: "Hardware Spec & Uptime Card",
        category: "system",
        default_w: 316,
        default_h: 112,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Workstation Tag",
        summary: "Hardware CPU, GPU & RAM spec sheet",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 34,
        slug: "thermal_power_pill",
        name: "Thermal & Power Wattage Pill",
        category: "system",
        default_w: 280,
        default_h: 54,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Power Label",
        summary: "Live battery wattage & power state pill",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 35,
        slug: "display_fps_badge",
        name: "Display Hz & Wallpaper FPS Badge",
        category: "system",
        default_w: 248,
        default_h: 64,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Badge Note",
        summary: "Monitor resolution, refresh rate & FPS",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 49,
        slug: "kanji_banner",
        name: "Anime Vertical Kanji Banner",
        category: "clocks",
        default_w: 196,
        default_h: 136,
        default_surface: "glass",
        default_accent: 0xD71921,
        default_param: "TOKYO",
        param_label: "Banner City Label",
        summary: "Vertical Japanese kanji & city banner",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 50,
        slug: "todo_checklist",
        name: "Todo Checklist",
        category: "productivity",
        default_w: 272,
        default_h: 228,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "Ship v4.0|Test multi-mon|Clean desk",
        param_label: "Items (| separated)",
        summary: "Minimal checkable task list",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 51,
        slug: "sticky_note",
        name: "Sticky Note",
        category: "productivity",
        default_w: 256,
        default_h: 204,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "Click to write a note or quote...",
        param_label: "Note / Quote Text",
        summary: "Editable desktop note & quote card",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 52,
        slug: "pomodoro_studio",
        name: "Pomodoro Studio",
        category: "productivity",
        default_w: 260,
        default_h: 148,
        default_surface: "nothing",
        default_accent: 0xF5F5F7,
        default_param: "25,5",
        param_label: "Work,Break Minutes",
        summary: "Focus timer with hairline progress",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 53,
        slug: "countdown_card",
        name: "Event Countdown",
        category: "productivity",
        default_w: 252,
        default_h: 132,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "New Year,2027-01-01",
        param_label: "Event,YYYY-MM-DD",
        summary: "Floating days-left countdown",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 54,
        slug: "habit_streak",
        name: "Habit Streak",
        category: "productivity",
        default_w: 276,
        default_h: 156,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "Deep Work,Walk,Read",
        param_label: "Habits (, separated)",
        summary: "7-day monochrome habit matrix",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 55,
        slug: "vinyl_player",
        name: "Vinyl Turntable",
        category: "audio",
        default_w: 284,
        default_h: 136,
        default_surface: "obsidian",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Player Label",
        summary: "Spinning minimal vinyl + media controls",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 56,
        slug: "lyrics_card",
        name: "Live Lyrics",
        category: "audio",
        default_w: 296,
        default_h: 152,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "online",
        param_label: "Mode (online / local)",
        summary: "Synced .lrc / lrclib minimalist lyrics",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 57,
        slug: "app_mixer",
        name: "App Volume Mixer",
        category: "audio",
        default_w: 276,
        default_h: 196,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "4",
        param_label: "Max Apps (1–6)",
        summary: "Per-app WASAPI volume hairlines",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 58,
        slug: "audio_switcher",
        name: "Audio Output Switcher",
        category: "audio",
        default_w: 264,
        default_h: 144,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "4",
        param_label: "Max Outputs",
        summary: "One-click default speaker switcher",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 59,
        slug: "binary_clock",
        name: "Binary / BCD Clock",
        category: "clocks",
        default_w: 232,
        default_h: 128,
        default_surface: "nothing",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Format (24h / 12h)",
        summary: "6-column 4-bit BCD dot matrix",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 60,
        slug: "life_progress",
        name: "Year & Day Progress",
        category: "clocks",
        default_w: 268,
        default_h: 164,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Subtitle",
        summary: "Year, month, week & day hairlines",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 61,
        slug: "sun_moon_arc",
        name: "Sun & Moon Arc",
        category: "clocks",
        default_w: 268,
        default_h: 156,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "City or Lat,Lon,Label (blank = Auto)",
        summary: "Pure-math solar arc & lunar phase",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 62,
        slug: "quote_banner",
        name: "Minimal Quote",
        category: "productivity",
        default_w: 308,
        default_h: 112,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Custom Quote (Quote — Author | ...)",
        summary: "Typography quote — click to cycle or edit",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 63,
        slug: "clipboard_vault",
        name: "Clipboard History",
        category: "productivity",
        default_w: 276,
        default_h: 188,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "5",
        param_label: "Max Clips (1–6)",
        summary: "Event-driven recent clips vault",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 64,
        slug: "process_monitor",
        name: "Top Processes",
        category: "system",
        default_w: 284,
        default_h: 176,
        default_surface: "obsidian",
        default_accent: 0xF5F5F7,
        default_param: "cpu",
        param_label: "Sort (cpu / ram)",
        summary: "Top 4 processes — click header to sort",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 65,
        slug: "github_heatmap",
        name: "GitHub Contributions",
        category: "system",
        default_w: 300,
        default_h: 136,
        default_surface: "nothing",
        default_accent: 0xF5F5F7,
        default_param: "HM-dev3",
        param_label: "GitHub Username",
        summary: "5-shade monochrome commit heatmap",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 66,
        slug: "cpu_core_grid",
        name: "CPU Core Matrix",
        category: "system",
        default_w: 276,
        default_h: 152,
        default_surface: "obsidian",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Header Note",
        summary: "Per-logical-core usage micro-bars",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 67,
        slug: "folder_drawer",
        name: "Folder Quick Drawer",
        category: "productivity",
        default_w: 276,
        default_h: 184,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "Downloads",
        param_label: "Folder Path or Downloads/Desktop",
        summary: "Recent files quick launcher",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 68,
        slug: "ambient_mixer",
        name: "Ambient Soundscape",
        category: "audio",
        default_w: 272,
        default_h: 156,
        default_surface: "obsidian",
        default_accent: 0xF5F5F7,
        default_param: "0,0,0",
        param_label: "Rain,Brown,Wind %",
        summary: "Procedural rain, brown & wind synth",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 69,
        slug: "currency_board",
        name: "Currency & Crypto Rates",
        category: "productivity",
        default_w: 272,
        default_h: 160,
        default_surface: "obsidian",
        default_accent: 0xF5F5F7,
        default_param: "USD:EUR,GBP,JPY,BTC",
        param_label: "BASE:SYM,SYM",
        summary: "Live FX & crypto rates board",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 70,
        slug: "liquid_glass_hero_clock",
        name: "iOS 26 Liquid Glass Hero Clock",
        category: "clocks",
        default_w: 440,
        default_h: 210,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time Format (24h / 12h)",
        summary: "Tall carved frosted-glass numerals",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 71,
        slug: "vinyl_glass_player",
        name: "Spinning Vinyl Glass Player",
        category: "audio",
        default_w: 336,
        default_h: 112,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Fallback Track Title",
        summary: "Frosted capsule with spinning album vinyl",
        interactive: true,
    },
    WidgetCatalogEntry {
        number: 72,
        slug: "glass_rings_pill",
        name: "Liquid Glass Telemetry Rings",
        category: "system",
        default_w: 254,
        default_h: 82,
        default_surface: "glass",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Optional Subtitle",
        summary: "Triple BAT / CPU / RAM glass ring pill",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 73,
        slug: "mond_rainmeter",
        name: "Mond Rainmeter Clock",
        category: "clocks",
        default_w: 440,
        default_h: 132,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "24h",
        param_label: "Time Format (24h / 12h)",
        summary: "Iconic Rainmeter Mond Anurati-style geometric clock",
        interactive: false,
    },
    WidgetCatalogEntry {
        number: 74,
        slug: "custom_web",
        name: "Custom HTML Widget",
        category: "utility",
        default_w: 320,
        default_h: 180,
        default_surface: "clear",
        default_accent: 0xF5F5F7,
        default_param: "",
        param_label: "Widget Folder Path",
        summary: "Custom local HTML/CSS/JS desktop widget",
        interactive: true,
    },
];

pub fn find_catalog(id_or_slug: &str) -> Option<&'static WidgetCatalogEntry> {
    let trimmed = id_or_slug.trim().trim_start_matches('#');
    if let Ok(num) = trimmed.parse::<u8>() {
        if let Some(found) = WIDGET_CATALOG.iter().find(|e| e.number == num) {
            return Some(found);
        }
    }
    WIDGET_CATALOG
        .iter()
        .find(|e| e.slug.eq_ignore_ascii_case(trimmed))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapGuideLine {
    /// True for a vertical guide line at `pos` (X-axis alignment); false for horizontal (Y-axis).
    pub axis_x: bool,
    pub pos: i32,
    pub span_start: i32,
    pub span_end: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapResult {
    pub x: i32,
    pub y: i32,
    pub snapped_x: bool,
    pub snapped_y: bool,
    pub guides: Vec<SnapGuideLine>,
}

/// Computes magnetic start/center/end snapping on both X and Y axes against sibling widgets
/// and the monitor work area, returning adjusted top-left coordinates and alignment guide lines.
pub fn compute_widget_auto_snap(
    candidate: SnapRect,
    others: &[SnapRect],
    work_area: SnapRect,
    threshold: i32,
) -> SnapResult {
    let thresh = threshold.max(0);
    let max_x = (work_area.x + work_area.w - candidate.w).max(work_area.x);
    let max_y = (work_area.y + work_area.h - candidate.h).max(work_area.y);
    let clamped_in_x = candidate.x.clamp(work_area.x, max_x);
    let clamped_in_y = candidate.y.clamp(work_area.y, max_y);

    if thresh == 0 {
        return SnapResult {
            x: clamped_in_x,
            y: clamped_in_y,
            snapped_x: false,
            snapped_y: false,
            guides: Vec::new(),
        };
    }

    let margin = 28.min((work_area.w / 8).max(0)).min((work_area.h / 8).max(0));

    // Evaluate X axis independently.
    let cand_x_anchors: [i32; 3] = [
        clamped_in_x,
        clamped_in_x + candidate.w / 2,
        clamped_in_x + candidate.w,
    ];
    let mut best_x: Option<(i32, i32, i32, i32)> = None; // (abs_delta, delta, guide_x, span_start/end packed below)
    let mut best_x_span: (i32, i32) = (work_area.y, work_area.y + work_area.h);
    let mut consider_x = |delta: i32, guide_pos: i32, span_s: i32, span_e: i32| {
        let abs_d = delta.abs();
        if abs_d <= thresh {
            let take = match best_x {
                None => true,
                Some((prev_abs, _, _, _)) => abs_d < prev_abs,
            };
            if take {
                best_x = Some((abs_d, delta, guide_pos, 0));
                best_x_span = (span_s, span_e);
            }
        }
    };

    for other in others {
        let other_x = [other.x, other.x + other.w / 2, other.x + other.w];
        let span_s = clamped_in_y.min(other.y);
        let span_e = (clamped_in_y + candidate.h).max(other.y + other.h);
        for &ca in &cand_x_anchors {
            for &oa in &other_x {
                consider_x(oa - ca, oa, span_s, span_e);
            }
        }
    }
    let work_cx = work_area.x + work_area.w / 2;
    consider_x(work_cx - cand_x_anchors[1], work_cx, work_area.y, work_area.y + work_area.h);
    consider_x((work_area.x + margin) - cand_x_anchors[0], work_area.x + margin, clamped_in_y, clamped_in_y + candidate.h);
    consider_x((work_area.x + work_area.w - margin) - cand_x_anchors[2], work_area.x + work_area.w - margin, clamped_in_y, clamped_in_y + candidate.h);
    consider_x(work_area.x - cand_x_anchors[0], work_area.x, work_area.y, work_area.y + work_area.h);
    consider_x((work_area.x + work_area.w) - cand_x_anchors[2], work_area.x + work_area.w, work_area.y, work_area.y + work_area.h);

    // Evaluate Y axis independently.
    let cand_y_anchors: [i32; 3] = [
        clamped_in_y,
        clamped_in_y + candidate.h / 2,
        clamped_in_y + candidate.h,
    ];
    let mut best_y: Option<(i32, i32, i32, i32)> = None;
    let mut best_y_span: (i32, i32) = (work_area.x, work_area.x + work_area.w);
    let mut consider_y = |delta: i32, guide_pos: i32, span_s: i32, span_e: i32| {
        let abs_d = delta.abs();
        if abs_d <= thresh {
            let take = match best_y {
                None => true,
                Some((prev_abs, _, _, _)) => abs_d < prev_abs,
            };
            if take {
                best_y = Some((abs_d, delta, guide_pos, 0));
                best_y_span = (span_s, span_e);
            }
        }
    };

    for other in others {
        let other_y = [other.y, other.y + other.h / 2, other.y + other.h];
        let span_s = clamped_in_x.min(other.x);
        let span_e = (clamped_in_x + candidate.w).max(other.x + other.w);
        for &ca in &cand_y_anchors {
            for &oa in &other_y {
                consider_y(oa - ca, oa, span_s, span_e);
            }
        }
    }
    let work_cy = work_area.y + work_area.h / 2;
    consider_y(work_cy - cand_y_anchors[1], work_cy, work_area.x, work_area.x + work_area.w);
    consider_y((work_area.y + margin) - cand_y_anchors[0], work_area.y + margin, clamped_in_x, clamped_in_x + candidate.w);
    consider_y((work_area.y + work_area.h - margin) - cand_y_anchors[2], work_area.y + work_area.h - margin, clamped_in_x, clamped_in_x + candidate.w);
    consider_y(work_area.y - cand_y_anchors[0], work_area.y, work_area.x, work_area.x + work_area.w);
    consider_y((work_area.y + work_area.h) - cand_y_anchors[2], work_area.y + work_area.h, work_area.x, work_area.x + work_area.w);

    let mut guides = Vec::new();
    let (final_x, snapped_x) = if let Some((_, delta, guide_x, _)) = best_x {
        let nx = (clamped_in_x + delta).clamp(work_area.x, max_x);
        let applied = nx == clamped_in_x + delta;
        if applied {
            guides.push(SnapGuideLine {
                axis_x: true,
                pos: guide_x,
                span_start: best_x_span.0,
                span_end: best_x_span.1,
            });
        }
        (nx, applied)
    } else {
        (clamped_in_x, false)
    };
    let (final_y, snapped_y) = if let Some((_, delta, guide_y, _)) = best_y {
        let ny = (clamped_in_y + delta).clamp(work_area.y, max_y);
        let applied = ny == clamped_in_y + delta;
        if applied {
            guides.push(SnapGuideLine {
                axis_x: false,
                pos: guide_y,
                span_start: best_y_span.0,
                span_end: best_y_span.1,
            });
        }
        (ny, applied)
    } else {
        (clamped_in_y, false)
    };

    SnapResult {
        x: final_x,
        y: final_y,
        snapped_x,
        snapped_y,
        guides,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetInstance {
    pub uid: String,
    pub kind: String,
    pub enabled: bool,
    pub locked: bool,
    pub auto_snap: bool,
    pub x: i32,
    pub y: i32,
    pub monitor: String,
    pub scale_pct: u16,
    pub opacity_pct: u8,
    pub surface: String,
    pub accent_rgb: u32,
    pub text_mode: String,
    pub visibility: String,
    pub param: String,
}

impl WidgetInstance {
    pub fn from_catalog(entry: &WidgetCatalogEntry, uid: String, x: i32, y: i32) -> Self {
        Self {
            uid,
            kind: entry.slug.into(),
            enabled: true,
            locked: false,
            auto_snap: true,
            x,
            y,
            monitor: String::new(),
            scale_pct: 100,
            opacity_pct: if entry.default_surface == "clear" { 0 } else { 85 },
            surface: entry.default_surface.into(),
            accent_rgb: entry.default_accent,
            text_mode: "auto".into(),
            visibility: "always".into(),
            param: entry.default_param.into(),
        }
    }

    pub fn effective_surface(&self) -> &'static str {
        match self.surface.as_str() {
            "glass" => "glass",
            "nothing" => "nothing",
            "clear" => "clear",
            "obsidian" => "obsidian",
            _ => find_catalog(&self.kind)
                .map(|c| c.default_surface)
                .unwrap_or("glass"),
        }
    }

    pub fn scaled_size(&self) -> (u16, u16) {
        let entry = find_catalog(&self.kind);
        let (bw, bh) = entry
            .map(|c| (f32::from(c.default_w), f32::from(c.default_h)))
            .unwrap_or((240.0, 100.0));
        let factor = f32::from(self.scale_pct.clamp(70, 180)) / 100.0;
        (
            (bw * factor).round().max(64.0) as u16,
            (bh * factor).round().max(36.0) as u16,
        )
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("uid", self.uid.clone())
            .set("kind", self.kind.clone())
            .set("enabled", self.enabled)
            .set("locked", self.locked)
            .set("auto_snap", self.auto_snap)
            .set("x", f64::from(self.x))
            .set("y", f64::from(self.y))
            .set("monitor", self.monitor.clone())
            .set("scale_pct", f64::from(self.scale_pct))
            .set("opacity_pct", f64::from(self.opacity_pct))
            .set("surface", self.surface.clone())
            .set("accent_rgb", f64::from(self.accent_rgb))
            .set("text_mode", self.text_mode.clone())
            .set("visibility", self.visibility.clone())
            .set("param", self.param.clone());
        obj
    }

    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("widget entry must be an object"));
        }
        let kind_raw = field(value, "kind", "")?;
        let entry = find_catalog(&kind_raw)
            .ok_or_else(|| Error::new(format!("unknown widget kind: {kind_raw}")))?;
        let uid = field(value, "uid", "")?;
        if uid.is_empty() || uid.len() > 64 {
            return Err(Error::new("invalid widget uid"));
        }
        let mut out = Self::from_catalog(entry, uid, 48, 48);
        if let Some(v) = value.get("enabled") {
            out.enabled = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widget enabled"))?;
        }
        if let Some(v) = value.get("locked") {
            out.locked = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widget locked"))?;
        }
        if let Some(v) = value.get("auto_snap") {
            out.auto_snap = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widget auto_snap"))?;
        }
        if let Some(v) = value.get("x") {
            let n = v.as_f64().ok_or_else(|| Error::new("invalid widget x"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget x"));
            }
            out.x = n.round().clamp(-32768.0, 32768.0) as i32;
        }
        if let Some(v) = value.get("y") {
            let n = v.as_f64().ok_or_else(|| Error::new("invalid widget y"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget y"));
            }
            out.y = n.round().clamp(-32768.0, 32768.0) as i32;
        }
        out.monitor = field(value, "monitor", "")?;
        if let Some(v) = value.get("scale_pct") {
            let n = v
                .as_f64()
                .ok_or_else(|| Error::new("invalid widget scale_pct"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget scale_pct"));
            }
            out.scale_pct = n.round().clamp(70.0, 180.0) as u16;
        }
        if let Some(v) = value.get("opacity_pct") {
            let n = v
                .as_f64()
                .ok_or_else(|| Error::new("invalid widget opacity_pct"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget opacity_pct"));
            }
            out.opacity_pct = n.round().clamp(0.0, 100.0) as u8;
        }
        let surface = field(value, "surface", "auto")?.to_ascii_lowercase();
        out.surface = if WIDGET_SURFACES.iter().any(|&(s, _)| s == surface) {
            surface
        } else {
            "auto".into()
        };
        if let Some(v) = value.get("accent_rgb") {
            let n = v
                .as_f64()
                .ok_or_else(|| Error::new("invalid widget accent_rgb"))?;
            if !n.is_finite() {
                return Err(Error::new("invalid widget accent_rgb"));
            }
            out.accent_rgb = (n.round().clamp(0.0, 16_777_215.0) as u32) & 0x00FF_FFFF;
        }
        let text_mode = field(value, "text_mode", "auto")?.to_ascii_lowercase();
        out.text_mode = if matches!(text_mode.as_str(), "auto" | "light" | "dark") {
            text_mode
        } else {
            "auto".into()
        };
        let visibility = field(value, "visibility", "always")?.to_ascii_lowercase();
        out.visibility = if matches!(visibility.as_str(), "always" | "music" | "battery") {
            visibility
        } else {
            "always".into()
        };
        out.param = field(value, "param", entry.default_param)?;
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetsSettings {
    pub enabled: bool,
    pub global_locked: bool,
    pub widgets: Vec<WidgetInstance>,
}

impl Default for WidgetsSettings {
    fn default() -> Self {
        let mut widgets = Vec::new();
        if let Some(entry) = find_catalog("mond_clock") {
            let mut w = WidgetInstance::from_catalog(entry, "mond_clock_1".into(), 639, 28);
            w.scale_pct = 126;
            w.surface = "clear".into();
            w.accent_rgb = 0x00F5_F5F7;
            w.opacity_pct = 0;
            w.text_mode = "auto".into();
            w.param = "24h".into();
            w.locked = false;
            w.enabled = true;
            w.monitor.clear();
            w.visibility = "always".into();
            widgets.push(w);
        }
        Self {
            enabled: true,
            global_locked: false,
            widgets,
        }
    }
}

impl WidgetsSettings {
    /// Builds default settings with the clock centered horizontally on `work_w`.
    pub fn default_centered(work_w: i32) -> Self {
        let mut out = Self::default();
        let ww = work_w.max(640);
        if let Some(w) = out.widgets.first_mut() {
            let (cw, _) = w.scaled_size();
            w.x = ((ww - i32::from(cw)) / 2).max(24);
        }
        out
    }

    /// Migrates the untouched legacy `SetupWizard` default clock (`x=639, y=28, locked=true`)
    /// from v4.0.0–v4.0.5 to centered and unlocked without re-adding removed/disabled clocks.
    pub fn migrate_legacy_default_clock(&mut self, work_w: i32) -> bool {
        if self.widgets.len() != 1 {
            return false;
        }
        let w = &mut self.widgets[0];
        if w.uid == "mond_clock_1" && w.kind == "mond_clock" && w.x == 639 && w.y == 28 && w.locked {
            let (cw, _) = w.scaled_size();
            w.x = ((work_w.max(640) - i32::from(cw)) / 2).max(24);
            w.locked = false;
            return true;
        }
        false
    }

    pub fn starter_pack(work_w: i32, work_h: i32) -> Self {
        let mut out = Self {
            enabled: true,
            global_locked: false,
            widgets: Vec::new(),
        };
        let ww = work_w.max(1024);
        let wh = work_h.max(640);
        let defs = [
            ("w_valli", "valli_clock", (ww - 300).max(48), 52),
            ("w_weather", "nothing_weather", (ww - 300).max(48), 174),
            ("w_orbital", "orbital_telemetry", 48, 52),
            ("w_media", "media_pill", 48, 178),
            ("w_spot", "spotlight_pill", ((ww - 344) / 2).max(48), (wh - 96).max(280)),
        ];
        for (uid, slug, x, y) in defs {
            if let Some(entry) = find_catalog(slug) {
                out.widgets
                    .push(WidgetInstance::from_catalog(entry, uid.into(), x, y));
            }
        }
        out
    }

    pub fn next_uid(&self, slug: &str) -> String {
        for idx in 1..=999u32 {
            let candidate = format!("{slug}_{idx}");
            if !self.widgets.iter().any(|w| w.uid == candidate) {
                return candidate;
            }
        }
        format!("{slug}_x")
    }

    pub fn suggest_position(&self, w: i32, h: i32, work_w: i32, work_h: i32) -> (i32, i32) {
        let ww = work_w.max(640);
        let wh = work_h.max(480);
        let pad = 36;
        let step_x = 44;
        let step_y = 38;
        let slots = 16;
        for i in 0..slots {
            let x = pad + ((i * step_x) % (ww - w - pad * 2).max(120));
            let y = pad + ((i * step_y) % (wh - h - pad * 2).max(120));
            let overlaps = self.widgets.iter().any(|existing| {
                let (ew, eh) = existing.scaled_size();
                let ex = existing.x;
                let ey = existing.y;
                x < ex + i32::from(ew) + 16
                    && x + w + 16 > ex
                    && y < ey + i32::from(eh) + 16
                    && y + h + 16 > ey
            });
            if !overlaps {
                return (x, y);
            }
        }
        let n = self.widgets.len() as i32;
        (
            pad + (n * 32) % (ww - w - pad * 2).max(80),
            pad + (n * 32) % (wh - h - pad * 2).max(80),
        )
    }

    pub fn any_active(&self) -> bool {
        self.enabled && self.widgets.iter().any(|w| w.enabled)
    }

    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("schema", 1)
            .set("enabled", self.enabled)
            .set("global_locked", self.global_locked);
        let mut arr = Json::array();
        for w in self.widgets.iter().take(MAX_WIDGETS) {
            arr.push(w.json());
        }
        obj.set("widgets", arr);
        obj
    }

    pub fn parse(value: &Json) -> Result<Self> {
        if !value.is_object() {
            return Err(Error::new("widgets config must be an object"));
        }
        if let Some(schema) = value.get("schema").and_then(Json::as_f64) {
            if schema != 1.0 {
                return Err(Error::new("unsupported widgets schema"));
            }
        }
        let mut out = Self::default();
        if let Some(v) = value.get("enabled") {
            out.enabled = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widgets enabled"))?;
        }
        if let Some(v) = value.get("global_locked") {
            out.global_locked = v
                .as_bool()
                .ok_or_else(|| Error::new("invalid widgets global_locked"))?;
        }
        if let Some(arr) = value.get("widgets") {
            let list = arr
                .as_array()
                .ok_or_else(|| Error::new("invalid widgets list"))?;
            if list.len() > MAX_WIDGETS {
                return Err(Error::new("too many desktop widgets"));
            }
            out.widgets.clear();
            let mut seen_uids = std::collections::BTreeSet::new();
            for item in list {
                let Ok(mut w) = WidgetInstance::parse(item) else {
                    continue;
                };
                if !seen_uids.insert(w.uid.clone()) {
                    w.uid = out.next_uid(&w.kind);
                    seen_uids.insert(w.uid.clone());
                }
                out.widgets.push(w);
            }
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WidgetPreset {
    pub name: String,
    pub widgets: Vec<WidgetInstance>,
}

impl WidgetPreset {
    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("name", self.name.clone());
        let mut arr = Json::array();
        for w in self.widgets.iter().take(MAX_WIDGETS) {
            arr.push(w.json());
        }
        obj.set("widgets", arr);
        obj
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(value, &["name", "widgets"])?;
        let name = field(value, "name", "")?.trim().to_string();
        if name.is_empty() || name.len() > 64 {
            return Err(Error::new("invalid widget preset name"));
        }
        let mut widgets = Vec::new();
        if let Some(arr) = value.get("widgets").and_then(Json::as_array) {
            if arr.len() > MAX_WIDGETS {
                return Err(Error::new("too many widgets in preset"));
            }
            for item in arr {
                widgets.push(WidgetInstance::parse(item)?);
            }
        }
        Ok(Self { name, widgets })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WidgetPresetStore {
    pub presets: Vec<WidgetPreset>,
}

impl WidgetPresetStore {
    pub fn json(&self) -> Json {
        let mut obj = Json::object();
        obj.set("schema", 1);
        let mut arr = Json::array();
        for p in self.presets.iter().take(MAX_WIDGET_PRESETS) {
            arr.push(p.json());
        }
        obj.set("presets", arr);
        obj
    }

    pub fn parse(value: &Json) -> Result<Self> {
        keys(value, &["schema", "presets"])?;
        let mut presets = Vec::new();
        if let Some(arr) = value.get("presets").and_then(Json::as_array) {
            for item in arr.iter().take(MAX_WIDGET_PRESETS) {
                presets.push(WidgetPreset::parse(item)?);
            }
        }
        Ok(Self { presets })
    }

    pub fn save_preset(&mut self, name: &str, widgets: Vec<WidgetInstance>) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(existing) = self
            .presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(trimmed))
        {
            existing.widgets = widgets;
        } else {
            if self.presets.len() >= MAX_WIDGET_PRESETS {
                self.presets.remove(0);
            }
            self.presets.push(WidgetPreset {
                name: trimmed.to_string(),
                widgets,
            });
        }
    }

    pub fn find(&self, name: &str) -> Option<&WidgetPreset> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return None;
        }
        self.presets
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(trimmed))
    }

    pub fn remove(&mut self, name: &str) -> bool {
        let before = self.presets.len();
        let trimmed = name.trim();
        self.presets.retain(|p| !p.name.eq_ignore_ascii_case(trimmed));
        self.presets.len() != before
    }
}

pub fn snap_position(
    preset: &str,
    w: i32,
    h: i32,
    work_left: i32,
    work_top: i32,
    work_w: i32,
    work_h: i32,
) -> (i32, i32) {
    let margin = 28;
    let ww = work_w.max(w + margin * 2);
    let wh = work_h.max(h + margin * 2);
    match preset {
        "top-left" => (work_left + margin, work_top + margin),
        "top-center" => (work_left + (ww - w) / 2, work_top + margin),
        "top-right" => (work_left + ww - w - margin, work_top + margin),
        "center" => (work_left + (ww - w) / 2, work_top + (wh - h) / 2),
        "bottom-left" => (work_left + margin, work_top + wh - h - margin),
        "bottom-center" => (work_left + (ww - w) / 2, work_top + wh - h - margin),
        "bottom-right" => (work_left + ww - w - margin, work_top + wh - h - margin),
        _ => (work_left + margin, work_top + margin),
    }
}

// ---------- Pure helper functions for individual widgets ----------

/// English Qlocktwo 11x10 matrix rows (`#8 Typographic Word Clock`).
pub const WORD_CLOCK_ROWS: [&str; 10] = [
    "ITLISASAMPM",
    "ACQUARTERDC",
    "TWENTYFIVEX",
    "HALFSTENFTO",
    "PASTERUNINE",
    "ONESIXTHREE",
    "FOURFIVETWO",
    "EIGHTELEVEN",
    "SEVENTWELVE",
    "TENSEOCLOCK",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordClockState {
    pub active: [[bool; 11]; 10],
    pub minute_pips: u8,
}

fn mark_word(grid: &mut [[bool; 11]; 10], row: usize, start: usize, len: usize) {
    for c in start..(start + len).min(11) {
        grid[row][c] = true;
    }
}

pub fn word_clock_state(hour24: u32, minute: u32) -> WordClockState {
    let mut active = [[false; 11]; 10];
    let min = minute % 60;
    let bucket = (min / 5) * 5;
    let rem = (min % 5) as u8;

    // "IT" + "IS"
    mark_word(&mut active, 0, 0, 2);
    mark_word(&mut active, 0, 3, 2);

    match bucket {
        0 => mark_word(&mut active, 9, 5, 6), // OCLOCK
        5 => {
            mark_word(&mut active, 2, 6, 4); // FIVE
            mark_word(&mut active, 4, 0, 4); // PAST
        }
        10 => {
            mark_word(&mut active, 3, 5, 3); // TEN
            mark_word(&mut active, 4, 0, 4); // PAST
        }
        15 => {
            mark_word(&mut active, 1, 2, 7); // QUARTER
            mark_word(&mut active, 4, 0, 4); // PAST
        }
        20 => {
            mark_word(&mut active, 2, 0, 6); // TWENTY
            mark_word(&mut active, 4, 0, 4); // PAST
        }
        25 => {
            mark_word(&mut active, 2, 0, 10); // TWENTYFIVE
            mark_word(&mut active, 4, 0, 4); // PAST
        }
        30 => {
            mark_word(&mut active, 3, 0, 4); // HALF
            mark_word(&mut active, 4, 0, 4); // PAST
        }
        35 => {
            mark_word(&mut active, 2, 0, 10); // TWENTYFIVE
            mark_word(&mut active, 3, 9, 2); // TO
        }
        40 => {
            mark_word(&mut active, 2, 0, 6); // TWENTY
            mark_word(&mut active, 3, 9, 2); // TO
        }
        45 => {
            mark_word(&mut active, 1, 2, 7); // QUARTER
            mark_word(&mut active, 3, 9, 2); // TO
        }
        50 => {
            mark_word(&mut active, 3, 5, 3); // TEN
            mark_word(&mut active, 3, 9, 2); // TO
        }
        _ => {
            mark_word(&mut active, 2, 6, 4); // FIVE
            mark_word(&mut active, 3, 9, 2); // TO
        }
    }

    let display_hour24 = if bucket >= 35 {
        (hour24 + 1) % 24
    } else {
        hour24 % 24
    };
    let h12 = match display_hour24 % 12 {
        0 => 12,
        n => n,
    };
    match h12 {
        1 => mark_word(&mut active, 5, 0, 3),  // ONE
        2 => mark_word(&mut active, 6, 8, 3),  // TWO
        3 => mark_word(&mut active, 5, 6, 5),  // THREE
        4 => mark_word(&mut active, 6, 0, 4),  // FOUR
        5 => mark_word(&mut active, 6, 4, 4),  // FIVE
        6 => mark_word(&mut active, 5, 3, 3),  // SIX
        7 => mark_word(&mut active, 8, 0, 5),  // SEVEN
        8 => mark_word(&mut active, 7, 0, 5),  // EIGHT
        9 => mark_word(&mut active, 4, 7, 4),  // NINE
        10 => mark_word(&mut active, 9, 0, 3), // TEN
        11 => mark_word(&mut active, 7, 5, 6), // ELEVEN
        _ => mark_word(&mut active, 8, 5, 6),  // TWELVE
    }

    WordClockState {
        active,
        minute_pips: rem,
    }
}

/// Japanese Kanji weekday string (`0 = Sunday .. 6 = Saturday`, `#49`).
pub fn kanji_weekday(dow: u32) -> &'static str {
    match dow % 7 {
        0 => "日曜日",
        1 => "月曜日",
        2 => "火曜日",
        3 => "水曜日",
        4 => "木曜日",
        5 => "金曜日",
        _ => "土曜日",
    }
}

pub fn days_in_month(year: i32, month: u32) -> u8 {
    let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm -> `0 = Sunday .. 6 = Saturday`.
pub fn day_of_week(year: i32, month: u32, day: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut y = year;
    let m = month.clamp(1, 12) as usize;
    if m < 3 {
        y -= 1;
    }
    let d = day.clamp(1, 31) as i32;
    (((y + y / 4 - y / 100 + y / 400 + T[m - 1] + d).rem_euclid(7)) as u32) % 7
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarGrid {
    pub first_col: u8,
    pub days: u8,
    pub cells: [u8; 42],
}

/// Builds a 6x7 calendar grid (`cells[i] == 0` for blank slots, `1..=31` for days).
pub fn month_calendar_grid(year: i32, month: u32, sunday_first: bool) -> CalendarGrid {
    let dow_sun0 = day_of_week(year, month, 1) as u8;
    let first_col = if sunday_first {
        dow_sun0
    } else {
        (dow_sun0 + 6) % 7
    };
    let days = days_in_month(year, month);
    let mut cells = [0u8; 42];
    for d in 1..=days {
        let idx = usize::from(first_col) + usize::from(d - 1);
        if idx < 42 {
            cells[idx] = d;
        }
    }
    CalendarGrid {
        first_col,
        days,
        cells,
    }
}

/// Resolves a city name or `UTC±HH[:MM]` string into UTC offset in minutes (`#7`).
pub fn world_city_utc_offset_min(name: &str) -> Option<i32> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix("UTC").or_else(|| upper.strip_prefix("GMT")) {
        let rest = rest.trim();
        if rest.is_empty() {
            return Some(0);
        }
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let body = rest.trim_start_matches(['+', '-']);
        if let Some((h, m)) = body.split_once(':') {
            let hh = h.parse::<i32>().ok()?.clamp(0, 14);
            let mm = m.parse::<i32>().ok()?.clamp(0, 59);
            return Some(sign * (hh * 60 + mm));
        }
        let hh = body.parse::<i32>().ok()?.clamp(0, 14);
        return Some(sign * hh * 60);
    }
    let key: String = upper
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    Some(match key.as_str() {
        "UTC" | "GMT" | "LONDON" | "DUBLIN" | "LISBON" | "REYKJAVIK" | "CASABLANCA" => 0,
        "PARIS" | "BERLIN" | "ROME" | "MADRID" | "AMSTERDAM" | "ZURICH" | "VIENNA" | "PRAGUE"
        | "WARSAW" | "STOCKHOLM" | "OSLO" | "LAGOS" => 60,
        "CAIRO" | "ATHENS" | "ISTANBUL" | "BUCHAREST" | "HELSINKI" | "KYIV" | "JERUSALEM"
        | "JOHANNESBURG" | "BEIRUT" => 120,
        "MOSCOW" | "RIYADH" | "DOHA" | "BAGHDAD" | "NAIROBI" | "KUWAIT" | "ANKARA" => 180,
        "TEHRAN" => 210,
        "DUBAI" | "ABUDHABI" | "BAKU" | "TBILISI" | "YEREVAN" | "MUSCAT" => 240,
        "KABUL" => 270,
        "KARACHI" | "LAHORE" | "ISLAMABAD" | "TASHKENT" | "DUSHANBE" | "ASHGABAT" => 300,
        "DELHI" | "NEWDELHI" | "MUMBAI" | "BENGALURU" | "KOLKATA" | "CHENNAI" | "COLOMBO" => 330,
        "KATHMANDU" => 345,
        "DHAKA" | "ALMATY" | "BISHKEK" => 360,
        "YANGON" => 390,
        "BANGKOK" | "JAKARTA" | "HANOI" | "HOCHIMINH" | "PHNOMPENH" => 420,
        "SINGAPORE" | "HONGKONG" | "BEIJING" | "SHANGHAI" | "TAIPEI" | "KUALALUMPUR"
        | "MANILA" | "PERTH" => 480,
        "TOKYO" | "OSAKA" | "SEOUL" | "PYONGYANG" => 540,
        "ADELAIDE" => 570,
        "SYDNEY" | "MELBOURNE" | "BRISBANE" => 600,
        "AUCKLAND" => 720,
        "HONOLULU" => -600,
        "ANCHORAGE" => -540,
        "LOSANGELES" | "SANFRANCISCO" | "SEATTLE" | "VANCOUVER" | "LASVEGAS" | "PHOENIX" => -480,
        "DENVER" | "SALTLAKECITY" | "CALGARY" => -420,
        "CHICAGO" | "DALLAS" | "HOUSTON" | "MEXICOCITY" | "WINNIPEG" => -360,
        "NEWYORK" | "NYC" | "TORONTO" | "MIAMI" | "BOSTON" | "ATLANTA" | "WASHINGTON"
        | "MONTREAL" | "LIMA" | "BOGOTA" => -300,
        "HALIFAX" | "CARACAS" | "SANTIAGO" => -240,
        "SAOPAULO" | "RIODEJANEIRO" | "BUENOSAIRES" => -180,
        _ => return None,
    })
}

/// Parses up to 3 world cities from `World Clock` param. Returns `(Label, utc_offset_min)`.
pub fn parse_world_cities(param: &str) -> Vec<(String, i32)> {
    let mut out = Vec::new();
    for raw in param.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(off) = world_city_utc_offset_min(raw) {
            out.push((raw.to_ascii_uppercase(), off));
            if out.len() >= 3 {
                break;
            }
        }
    }
    if out.is_empty() {
        out.push(("LONDON".into(), 0));
        out.push(("TOKYO".into(), 540));
    }
    out
}

/// 5x7 monochrome dot-matrix bitmap (`[u8; 7]`, low 5 bits `0b10000` = leftmost pixel).
/// Returns true if the given widget slug accepts a `12h` / `24h` time-format parameter.
pub fn is_clock_format_widget(kind: &str) -> bool {
    matches!(
        kind,
        "mond_clock"
            | "mond_rainmeter"
            | "valli_clock"
            | "glass_pill_clock"
            | "flip_clock"
            | "nothing_clock"
            | "binary_clock"
            | "liquid_glass_hero_clock"
    )
}

/// Parses common user strings requesting 12-hour AM/PM clock display.
pub fn parse_is_12h_param(param: &str) -> bool {
    matches!(
        param.trim().to_ascii_lowercase().as_str(),
        "12h" | "12" | "12hr" | "12-hour" | "ampm" | "am/pm"
    )
}

pub fn dot_glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '↑' => [0x04, 0x0E, 0x15, 0x04, 0x04, 0x04, 0x04],
        '↓' => [0x04, 0x04, 0x04, 0x04, 0x15, 0x0E, 0x04],
        '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        '°' => [0x06, 0x09, 0x09, 0x06, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '▲' => [0x00, 0x04, 0x0E, 0x1F, 0x00, 0x00, 0x00],
        '▼' => [0x00, 0x00, 0x1F, 0x0E, 0x04, 0x00, 0x00],
        '·' => [0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00],
        _ => [0x00; 7],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherGlyphKind {
    Sun,
    PartlyCloudy,
    Cloud,
    Rain,
    Storm,
    Snow,
    Fog,
}

pub fn wmo_weather_info(code: i32) -> (&'static str, WeatherGlyphKind) {
    match code {
        0 => ("CLEAR", WeatherGlyphKind::Sun),
        1 | 2 => ("PARTLY", WeatherGlyphKind::PartlyCloudy),
        3 => ("CLOUDY", WeatherGlyphKind::Cloud),
        45 | 48 => ("FOGGY", WeatherGlyphKind::Fog),
        51 | 53 | 55 | 56 | 57 | 61 | 63 | 65 | 66 | 67 | 80 | 81 | 82 => {
            ("RAIN", WeatherGlyphKind::Rain)
        }
        71 | 73 | 75 | 77 | 85 | 86 => ("SNOW", WeatherGlyphKind::Snow),
        95 | 96 | 99 => ("STORM", WeatherGlyphKind::Storm),
        _ => ("CLEAR", WeatherGlyphKind::Sun),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockEntry {
    pub label: String,
    pub target: String,
}

pub fn parse_dock_entries(param: &str) -> Vec<DockEntry> {
    let source = if param.trim().is_empty() {
        "Explorer=explorer.exe|Browser=https://google.com|Terminal=wt.exe|Notepad=notepad.exe|Calc=calc.exe"
    } else {
        param
    };
    let mut out = Vec::new();
    for part in source.split('|').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some((label, target)) = part.split_once('=') {
            let l = label.trim();
            let t = target.trim();
            if !t.is_empty() {
                out.push(DockEntry {
                    label: if l.is_empty() { t.into() } else { l.into() },
                    target: t.into(),
                });
            }
        } else {
            let label = part
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(part)
                .trim_end_matches(".exe")
                .trim_end_matches(".lnk")
                .to_string();
            out.push(DockEntry {
                label: if label.is_empty() { "App".into() } else { label },
                target: part.into(),
            });
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

pub fn parse_ticker_symbols(param: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in param.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let sym = raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.')
            .collect::<String>()
            .to_ascii_uppercase();
        if !sym.is_empty() && !out.contains(&sym) {
            out.push(sym);
            if out.len() >= 2 {
                break;
            }
        }
    }
    if out.is_empty() {
        out.push("BTC".into());
        out.push("NVDA".into());
    }
    out
}

pub fn is_known_crypto_symbol(sym: &str) -> Option<&'static str> {
    match sym.to_ascii_uppercase().as_str() {
        "BTC" => Some("bitcoin"),
        "ETH" => Some("ethereum"),
        "SOL" => Some("solana"),
        "BNB" => Some("binancecoin"),
        "XRP" => Some("ripple"),
        "DOGE" => Some("dogecoin"),
        "ADA" => Some("cardano"),
        "TON" => Some("the-open-network"),
        "AVAX" => Some("avalanche-2"),
        "LINK" => Some("chainlink"),
        "LTC" => Some("litecoin"),
        "DOT" => Some("polkadot"),
        "TRX" => Some("tron"),
        "SUI" => Some("sui"),
        "PEPE" => Some("pepe"),
        _ => None,
    }
}

/// Safe recursive-descent math expression evaluator for `#20 Translucent Spotlight Pill`.
pub fn eval_spotlight_math(raw: &str) -> Option<f64> {
    let cleaned: String = raw
        .trim()
        .trim_start_matches('=')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if cleaned.is_empty()
        || !cleaned
            .bytes()
            .any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%' | b'('))
    {
        return None;
    }
    let bytes = cleaned.as_bytes();
    let mut pos = 0usize;
    let val = parse_expr(bytes, &mut pos)?;
    if pos != bytes.len() || !val.is_finite() {
        return None;
    }
    Some(val)
}

fn parse_expr(bytes: &[u8], pos: &mut usize) -> Option<f64> {
    let mut acc = parse_term(bytes, pos)?;
    while *pos < bytes.len() {
        match bytes[*pos] {
            b'+' => {
                *pos += 1;
                acc += parse_term(bytes, pos)?;
            }
            b'-' => {
                *pos += 1;
                acc -= parse_term(bytes, pos)?;
            }
            _ => break,
        }
    }
    Some(acc)
}

fn parse_term(bytes: &[u8], pos: &mut usize) -> Option<f64> {
    let mut acc = parse_factor(bytes, pos)?;
    while *pos < bytes.len() {
        match bytes[*pos] {
            b'*' => {
                *pos += 1;
                acc *= parse_factor(bytes, pos)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_factor(bytes, pos)?;
                if rhs.abs() < f64::EPSILON {
                    return None;
                }
                acc /= rhs;
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_factor(bytes, pos)?;
                if rhs.abs() < f64::EPSILON {
                    return None;
                }
                acc %= rhs;
            }
            _ => break,
        }
    }
    Some(acc)
}

fn parse_factor(bytes: &[u8], pos: &mut usize) -> Option<f64> {
    if *pos >= bytes.len() {
        return None;
    }
    if bytes[*pos] == b'+' {
        *pos += 1;
        return parse_factor(bytes, pos);
    }
    if bytes[*pos] == b'-' {
        *pos += 1;
        return Some(-parse_factor(bytes, pos)?);
    }
    if bytes[*pos] == b'(' {
        *pos += 1;
        let inner = parse_expr(bytes, pos)?;
        if *pos >= bytes.len() || bytes[*pos] != b')' {
            return None;
        }
        *pos += 1;
        return Some(inner);
    }
    let start = *pos;
    let mut seen_dot = false;
    while *pos < bytes.len() {
        let b = bytes[*pos];
        if b.is_ascii_digit() {
            *pos += 1;
        } else if b == b'.' && !seen_dot {
            seen_dot = true;
            *pos += 1;
        } else {
            break;
        }
    }
    if *pos == start {
        return None;
    }
    let slice = std::str::from_utf8(&bytes[start..*pos]).ok()?;
    slice.parse::<f64>().ok()
}

pub fn format_math_result(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

// ---------- Phase 7 Pure Logic Helpers (`#50..=#69`) ----------

pub const CURATED_MINIMAL_QUOTES: &[(&str, &str)] = &[
    ("Simplicity is the ultimate sophistication.", "da Vinci"),
    ("Less, but better.", "Dieter Rams"),
    ("Focus is saying no to a hundred good ideas.", "Steve Jobs"),
    ("Order is the shape upon which beauty depends.", "Pearl S. Buck"),
    ("Quiet the mind, and the work becomes sharp.", "Anonymous"),
    ("Remove anything that does not serve the signal.", "Minimalist Note"),
    ("Consistency outperforms intensity.", "Anonymous"),
    ("Good design is as little design as possible.", "Dieter Rams"),
    ("Make it work, make it clear, make it fast.", "Engineering Axiom"),
    ("Calm space creates clear thought.", "Anonymous"),
    ("Small disciplined steps compound silently.", "Anonymous"),
    ("Perfection is achieved when nothing is left to take away.", "Saint-Exupéry"),
];

pub fn parse_countdown_param(param: &str) -> (String, (i32, u32, u32)) {
    let mut parts = param.splitn(2, ',');
    let label = parts.next().unwrap_or("Target").trim();
    let date_s = parts.next().unwrap_or("2027-01-01").trim();
    let mut ds = date_s.split('-');
    let y = ds.next().and_then(|s| s.parse().ok()).unwrap_or(2027);
    let m = ds
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1)
        .clamp(1, 12);
    let d = ds
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1)
        .clamp(1, u32::from(days_in_month(y, m)));
    (
        if label.is_empty() {
            "Target".into()
        } else {
            label.to_string()
        },
        (y, m, d),
    )
}

fn gregorian_jdn(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year);
    let m = i64::from(month);
    let d = i64::from(day);
    let a = (14 - m) / 12;
    let y2 = y + 4800 - a;
    let m2 = m + 12 * a - 3;
    d + (153 * m2 + 2) / 5 + 365 * y2 + y2 / 4 - y2 / 100 + y2 / 400 - 32045
}

pub fn days_until_date(target: (i32, u32, u32), today: (i32, u32, u32)) -> i64 {
    gregorian_jdn(target.0, target.1, target.2) - gregorian_jdn(today.0, today.1, today.2)
}

/// Returns `(year_pct, month_pct, week_pct, day_pct)` in `[0.0, 100.0]`.
pub fn year_month_day_progress(
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
) -> (f32, f32, f32, f32) {
    let is_leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let total_year_days = if is_leap { 366.0 } else { 365.0 };
    let mut doy = 0u32;
    for m in 1..month.clamp(1, 12) {
        doy += u32::from(days_in_month(year, m));
    }
    let dim = u32::from(days_in_month(year, month.clamp(1, 12)));
    let frac_day = ((hour.min(23) * 60 + minute.min(59)) as f32) / 1440.0;
    let cur_doy = (doy + day.clamp(1, dim).saturating_sub(1)) as f32 + frac_day;
    let year_pct = (cur_doy / total_year_days * 100.0).clamp(0.0, 100.0);
    let month_pct =
        ((day.clamp(1, dim).saturating_sub(1) as f32 + frac_day) / dim as f32 * 100.0)
            .clamp(0.0, 100.0);
    // ISO Monday-based weekday from JDN: (jdn + 0) % 7 where 0 = Mon
    let dow_mon = (gregorian_jdn(year, month.clamp(1, 12), day.clamp(1, dim)) % 7) as f32;
    let week_pct = ((dow_mon + frac_day) / 7.0 * 100.0).clamp(0.0, 100.0);
    let day_pct = (frac_day * 100.0).clamp(0.0, 100.0);
    (year_pct, month_pct, week_pct, day_pct)
}

pub fn bcd_clock_columns(hour: u8, minute: u8, second: u8) -> [u8; 6] {
    [
        (hour / 10) & 0x0F,
        (hour % 10) & 0x0F,
        (minute / 10) & 0x0F,
        (minute % 10) & 0x0F,
        (second / 10) & 0x0F,
        (second % 10) & 0x0F,
    ]
}

#[derive(Clone, Debug, PartialEq)]
pub enum SunMoonParam {
    Auto,
    Coords {
        lat: f64,
        lon: f64,
        label: Option<String>,
    },
    City(String),
}

/// Parses the `sun_moon_arc` widget parameter.
///
/// Empty strings, `"auto"`, and the accidental legacy default `"34.5,69.2,Kabul"`
/// resolve to `SunMoonParam::Auto` so existing users automatically switch to their
/// own detected location without losing manual `"Kabul"` city lookups.
pub fn parse_sun_moon_param(param: &str) -> SunMoonParam {
    let trimmed = param.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return SunMoonParam::Auto;
    }
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
    if parts.len() == 3
        && parts[0] == "34.5"
        && parts[1] == "69.2"
        && parts[2].eq_ignore_ascii_case("kabul")
    {
        return SunMoonParam::Auto;
    }
    if parts.len() >= 2 {
        if let (Ok(lat), Ok(lon)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) {
            if lat.is_finite()
                && lon.is_finite()
                && (-90.0..=90.0).contains(&lat)
                && (-180.0..=180.0).contains(&lon)
            {
                let label = parts
                    .get(2)
                    .copied()
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                return SunMoonParam::Coords { lat, lon, label };
            }
        }
    }
    SunMoonParam::City(trimmed.to_string())
}

/// Returns `(sun_arc_progress_0_to_1, moon_illum_0_to_1, moon_phase_name)`.
pub fn solar_lunar_snapshot(
    lat: f64,
    _lon: f64,
    year: i32,
    month: u32,
    day: u32,
    local_hour: f64,
) -> (f32, f32, &'static str) {
    let mut doy = 0u32;
    for m in 1..month.clamp(1, 12) {
        doy += u32::from(days_in_month(year, m));
    }
    doy += day.clamp(1, 31);
    let decl_deg = -23.44 * ((2.0 * std::f64::consts::PI / 365.0) * (f64::from(doy) + 10.0)).cos();
    let lat_rad = lat.clamp(-65.0, 65.0).to_radians();
    let decl_rad = decl_deg.to_radians();
    let cos_ha = (-lat_rad.tan() * decl_rad.tan()).clamp(-0.98, 0.98);
    let half_day_h = cos_ha.acos().to_degrees() / 15.0;
    let sunrise = (12.0 - half_day_h).clamp(1.0, 11.0);
    let sunset = (12.0 + half_day_h).clamp(13.0, 23.0);
    let sun_t = ((local_hour - sunrise) / (sunset - sunrise)).clamp(0.0, 1.0) as f32;

    // Lunar synodic phase relative to known new moon JDN 2451550.1 (2000-01-06).
    let jdn = gregorian_jdn(year, month.clamp(1, 12), day.clamp(1, 31)) as f64 + (local_hour - 12.0) / 24.0;
    let days_since = jdn - 2_451_550.1;
    let synodic = 29.530_588_853;
    let phase = ((days_since % synodic) + synodic) % synodic / synodic;
    let illum = (0.5 * (1.0 - (2.0 * std::f64::consts::PI * phase).cos())) as f32;
    let label = match phase {
        p if !(0.06..0.94).contains(&p) => "NEW",
        p if p < 0.22 => "WAXING CRESC",
        p if p < 0.29 => "FIRST QTR",
        p if p < 0.46 => "WAXING GIB",
        p if p < 0.55 => "FULL",
        p if p < 0.72 => "WANING GIB",
        p if p < 0.79 => "LAST QTR",
        _ => "WANING CRESC",
    };
    (sun_t, illum.clamp(0.0, 1.0), label)
}

pub fn parse_lrc_lines(text: &str) -> Vec<(f32, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix('[') else {
            continue;
        };
        let Some((ts, body)) = rest.split_once(']') else {
            continue;
        };
        let Some((min_s, sec_s)) = ts.split_once(':') else {
            continue;
        };
        let (Ok(m), Ok(s)) = (min_s.parse::<f32>(), sec_s.parse::<f32>()) else {
            continue;
        };
        let lyric = body.trim();
        if !lyric.is_empty() {
            out.push((m * 60.0 + s, lyric.to_string()));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

pub fn active_lrc_window(lines: &[(f32, String)], elapsed_s: f32) -> (&str, &str, &str) {
    if lines.is_empty() {
        return ("", "No synced lyrics", "");
    }
    let idx = lines
        .iter()
        .rposition(|(t, _)| *t <= elapsed_s)
        .unwrap_or(0);
    let prev = if idx > 0 { lines[idx - 1].1.as_str() } else { "" };
    let cur = lines[idx].1.as_str();
    let next = lines.get(idx + 1).map(|(_, s)| s.as_str()).unwrap_or("");
    (prev, cur, next)
}

pub fn parse_github_contribution_levels(html: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let needle = "data-level=\"";
    let mut rest = html;
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        if let Some(ch) = after.as_bytes().first().copied() {
            if (b'0'..=b'4').contains(&ch) {
                out.push(ch - b'0');
            }
        }
        rest = after;
    }
    out
}

pub fn parse_fx_rates(json_text: &str, pairs: &[&str]) -> Vec<(String, f64)> {
    let Ok(val) = Json::parse(json_text) else {
        return Vec::new();
    };
    let rates = val
        .get("rates")
        .or_else(|| val.get("data").and_then(|d| d.get("rates")));
    let Some(obj) = rates else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for &sym in pairs {
        let key = sym.trim().to_ascii_uppercase();
        if let Some(n) = obj.num_field(&key).or_else(|| {
            obj.str_field(&key)
                .and_then(|s| s.parse::<f64>().ok())
        }) {
            if n.is_finite() && n > 0.0 {
                out.push((key, n));
            }
        }
    }
    out
}

/// Splits a custom quote parameter (`"Quote — Author | Quote 2 - Author 2"`) into `(quote, author)`.
/// Falls back to author `"CUSTOM"` when omitted.
pub fn parse_quote_entry(raw: &str, index: usize) -> (String, String) {
    let entries: Vec<&str> = raw
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if entries.is_empty() {
        return (String::new(), "CUSTOM".into());
    }
    let chosen = entries[index % entries.len()];
    if let Some((q, a)) = chosen.rsplit_once(" — ").or_else(|| chosen.rsplit_once(" - ")) {
        let q = q.trim();
        let a = a.trim();
        if !q.is_empty() && !a.is_empty() {
            return (q.to_string(), a.to_string());
        }
    }
    (chosen.to_string(), "CUSTOM".into())
}


#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomWidgetManifest {
    pub title: String,
    pub entry_rel: String,
    pub entry_path: std::path::PathBuf,
    pub width: u16,
    pub height: u16,
}

fn validate_widget_rel_entry(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Error::new("Widget entry path is empty"));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(Error::new("Widget entry path must be relative"));
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' {
        return Err(Error::new("Widget entry path must not include drive prefix"));
    }
    let normalized = trimmed.replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return Err(Error::new("Widget entry path must not contain '..'"));
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return Err(Error::new("Widget entry path is empty"));
    }
    Ok(parts.join("/"))
}

/// Parses a local HTML/CSS/JS custom desktop widget folder supporting `widget.json`,
/// `SucroseInfo.json`, or a bare `index.html`.
pub fn parse_custom_widget_manifest(dir: &std::path::Path) -> Result<CustomWidgetManifest> {
    if !dir.is_dir() {
        return Err(Error::new("Widget folder does not exist"));
    }
    let folder_title = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Custom Widget".into());

    let (title, entry_rel, width, height) = if dir.join("widget.json").is_file() {
        let raw = std::fs::read_to_string(dir.join("widget.json"))
            .map_err(|e| Error::new(format!("read widget.json: {e}")))?;
        let val = Json::parse(&raw)?;
        let title = val
            .get("title")
            .or_else(|| val.get("name"))
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| folder_title.clone());
        let entry = val
            .get("entry")
            .or_else(|| val.get("html"))
            .or_else(|| val.get("file"))
            .and_then(Json::as_str)
            .unwrap_or("index.html");
        let w = val
            .get("width")
            .and_then(Json::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.round().clamp(120.0, 1200.0) as u16)
            .unwrap_or(320);
        let h = val
            .get("height")
            .and_then(Json::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.round().clamp(60.0, 900.0) as u16)
            .unwrap_or(180);
        (title, validate_widget_rel_entry(entry)?, w, h)
    } else if dir.join("SucroseInfo.json").is_file() {
        let raw = std::fs::read_to_string(dir.join("SucroseInfo.json"))
            .map_err(|e| Error::new(format!("read SucroseInfo.json: {e}")))?;
        let val = Json::parse(&raw)?;
        let title = val
            .get("Title")
            .or_else(|| val.get("title"))
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| folder_title.clone());
        let entry = val
            .get("Source")
            .or_else(|| val.get("source"))
            .and_then(Json::as_str)
            .unwrap_or("index.html");
        let w = val
            .get("Width")
            .or_else(|| val.get("width"))
            .and_then(Json::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.round().clamp(120.0, 1200.0) as u16)
            .unwrap_or(320);
        let h = val
            .get("Height")
            .or_else(|| val.get("height"))
            .and_then(Json::as_f64)
            .filter(|v| v.is_finite())
            .map(|v| v.round().clamp(60.0, 900.0) as u16)
            .unwrap_or(180);
        (title, validate_widget_rel_entry(entry)?, w, h)
    } else if dir.join("index.html").is_file() {
        (folder_title, "index.html".to_string(), 320, 180)
    } else {
        return Err(Error::new(
            "Folder must contain widget.json, SucroseInfo.json, or index.html",
        ));
    };

    let entry_path = dir.join(entry_rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    if !entry_path.is_file() {
        return Err(Error::new(format!(
            "Custom widget entry file not found: {entry_rel}"
        )));
    }
    Ok(CustomWidgetManifest {
        title,
        entry_rel,
        entry_path,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_contains_all_55_widgets() {
        let expected: [u8; 56] = [
            1, 2, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 19, 20, 21, 22, 25, 26, 27, 29,
            30, 31, 32, 33, 34, 35, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64,
            65, 66, 67, 68, 69, 70, 71, 72, 73, 74,
        ];
        let mut actual: Vec<u8> = WIDGET_CATALOG.iter().map(|e| e.number).collect();
        actual.sort_unstable();
        assert_eq!(actual.len(), 56);
        assert_eq!(actual.as_slice(), &expected);
        for e in WIDGET_CATALOG {
            assert_eq!(find_catalog(e.slug).map(|c| c.number), Some(e.number));
            assert_eq!(
                find_catalog(&format!("#{}", e.number)).map(|c| c.slug),
                Some(e.slug)
            );
        }
    }

    #[test]
    fn phase7_pure_widget_helpers_work() {
        let (lbl, dt) = parse_countdown_param("Launch,2027-01-01");
        assert_eq!(lbl, "Launch");
        assert_eq!(days_until_date(dt, (2026, 12, 25)), 7);
        assert_eq!(days_until_date((2024, 3, 1), (2024, 2, 28)), 2); // leap year

        let (yp, mp, wp, dp) = year_month_day_progress(2026, 1, 1, 12, 0);
        assert!((dp - 50.0).abs() < 0.1);
        assert!(yp < 1.0 && mp < 5.0 && (0.0..=100.0).contains(&wp));

        assert_eq!(bcd_clock_columns(23, 59, 8), [2, 3, 5, 9, 0, 8]);

        let (sun_t, moon_i, phase) = solar_lunar_snapshot(34.5, 69.2, 2026, 12, 25, 12.0);
        assert!((0.0..=1.0).contains(&sun_t));
        assert!((0.0..=1.0).contains(&moon_i));
        assert!(!phase.is_empty());

        let lrc = parse_lrc_lines("[00:10.00]Line A\n[00:25.50]Line B\n[00:40.00]Line C");
        assert_eq!(active_lrc_window(&lrc, 26.0), ("Line A", "Line B", "Line C"));

        let gh = parse_github_contribution_levels(r#"<td data-level="0"></td><td data-level="4"></td>"#);
        assert_eq!(gh, vec![0, 4]);

        let fx = parse_fx_rates(r#"{"rates":{"EUR":0.92,"GBP":"0.79"}}"#, &["EUR", "GBP"]);
        assert_eq!(fx.len(), 2);
        assert!((fx[0].1 - 0.92).abs() < 1e-6);
    }

    #[test]
    fn default_widgets_settings_include_mond_clock_and_parse_empty_array() {
        let def = WidgetsSettings::default();
        assert!(def.enabled);
        assert!(!def.global_locked);
        assert!(def.any_active());
        assert_eq!(def.widgets.len(), 1);
        let w = &def.widgets[0];
        assert_eq!(w.uid, "mond_clock_1");
        assert_eq!(w.kind, "mond_clock");
        assert_eq!((w.x, w.y, w.scale_pct), (639, 28, 126));
        assert_eq!(w.surface, "clear");
        assert_eq!(w.accent_rgb, 0x00F5_F5F7);
        assert_eq!(w.opacity_pct, 0);
        assert_eq!(w.param, "24h");
        assert!(!w.locked && w.enabled);

        let empty = Json::parse(r#"{"schema":1,"enabled":false,"widgets":[]}"#).unwrap();
        let parsed = WidgetsSettings::parse(&empty).unwrap();
        assert!(!parsed.enabled);
        assert!(parsed.widgets.is_empty());
        assert!(!parsed.any_active());
    }

    #[test]
    fn settings_json_roundtrip_and_starter_pack() {
        let mut s = WidgetsSettings::starter_pack(1920, 1080);
        assert!(s.enabled);
        assert_eq!(s.widgets.len(), 5);
        s.global_locked = true;
        s.widgets[0].accent_rgb = 0xEF4444;
        s.widgets[0].scale_pct = 135;
        s.widgets[0].opacity_pct = 42;
        s.widgets[0].surface = "glass".into();
        let parsed = WidgetsSettings::parse(&Json::parse(&s.json().dump()).unwrap()).unwrap();
        assert_eq!(parsed, s);
    }

    #[test]
    fn word_clock_highlights_accurate_phrases() {
        let s0 = word_clock_state(16, 0);
        assert!(s0.active[0][0] && s0.active[0][1]); // IT
        assert!(s0.active[0][3] && s0.active[0][4]); // IS
        assert!(s0.active[6][0] && s0.active[6][3]); // FOUR
        assert!(s0.active[9][5] && s0.active[9][10]); // OCLOCK
        assert_eq!(s0.minute_pips, 0);

        let s42 = word_clock_state(16, 42);
        // 42 -> bucket 40 ("TWENTY TO FIVE"), pips = 2
        assert!(s42.active[2][0] && s42.active[2][5]); // TWENTY
        assert!(s42.active[3][9] && s42.active[3][10]); // TO
        assert!(s42.active[6][4] && s42.active[6][7]); // FIVE
        assert_eq!(s42.minute_pips, 2);
    }

    #[test]
    fn month_calendar_grid_handles_leap_feb_and_dec_2026() {
        // 2024-02 had 29 days, Feb 1 2024 was Thursday -> col 3 (Mon=0)
        let feb24 = month_calendar_grid(2024, 2, false);
        assert_eq!(feb24.days, 29);
        assert_eq!(feb24.first_col, 3);
        assert_eq!(feb24.cells[3], 1);
        assert_eq!(feb24.cells[3 + 28], 29);

        // 2026-12-14 is Monday -> Dec 1 2026 is Tuesday (col 1 Mon-first)
        let dec26 = month_calendar_grid(2026, 12, false);
        assert_eq!(dec26.days, 31);
        assert_eq!(dec26.first_col, 1);
        assert_eq!(dec26.cells[14], 14);
    }

    #[test]
    fn math_eval_world_tz_and_dots_work() {
        assert_eq!(eval_spotlight_math("=24*365"), Some(8760.0));
        assert_eq!(eval_spotlight_math("(12 + 8) / 4"), Some(5.0));
        assert_eq!(eval_spotlight_math("10 / 0"), None);
        assert_eq!(eval_spotlight_math("notepad"), None);

        assert_eq!(world_city_utc_offset_min("London"), Some(0));
        assert_eq!(world_city_utc_offset_min("Tokyo"), Some(540));
        assert_eq!(world_city_utc_offset_min("Kabul"), Some(270));
        assert_eq!(world_city_utc_offset_min("UTC-5:30"), Some(-330));

        assert_eq!(dot_glyph_5x7('0')[0], 0x0E);
        assert_eq!(kanji_weekday(1), "月曜日");
    }

    #[test]
    fn snap_position_stays_inside_work_area() {
        let (x, y) = snap_position("bottom-right", 240, 100, 100, 50, 1920, 1040);
        assert_eq!(x, 100 + 1920 - 240 - 28);
        assert_eq!(y, 50 + 1040 - 100 - 28);
    }

    #[test]
    fn widget_visibility_and_preset_store_roundtrip() {
        let mut s = WidgetsSettings::starter_pack(1920, 1080);
        s.widgets[0].visibility = "music".into();
        s.widgets[1].visibility = "battery".into();
        let parsed = WidgetsSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed.widgets[0].visibility, "music");
        assert_eq!(parsed.widgets[1].visibility, "battery");

        let mut store = WidgetPresetStore::default();
        store.save_preset("Minimal", s.widgets.clone());
        assert_eq!(store.presets.len(), 1);
        let store_p = WidgetPresetStore::parse(&Json::parse(&store.json().dump()).unwrap()).unwrap();
        assert_eq!(store_p.find("minimal").unwrap().widgets.len(), 5);
        assert!(store.remove("Minimal"));
        assert!(store.presets.is_empty());
    }

    #[test]
    fn parse_quote_entry_splits_multiple_quotes_and_authors() {
        let raw = "Stay focused — Seneca | Ship small things - Maker | Just breathe";
        assert_eq!(
            parse_quote_entry(raw, 0),
            ("Stay focused".into(), "Seneca".into())
        );
        assert_eq!(
            parse_quote_entry(raw, 1),
            ("Ship small things".into(), "Maker".into())
        );
        assert_eq!(
            parse_quote_entry(raw, 2),
            ("Just breathe".into(), "CUSTOM".into())
        );
        assert_eq!(
            parse_quote_entry(raw, 3),
            ("Stay focused".into(), "Seneca".into())
        );
        assert_eq!(parse_quote_entry("   ", 0), ("".into(), "CUSTOM".into()));
    }

    #[test]
    fn parse_sun_moon_param_migrates_legacy_default_and_parses_all_forms() {
        assert_eq!(parse_sun_moon_param(""), SunMoonParam::Auto);
        assert_eq!(parse_sun_moon_param("   "), SunMoonParam::Auto);
        assert_eq!(parse_sun_moon_param("auto"), SunMoonParam::Auto);
        assert_eq!(parse_sun_moon_param("AUTO"), SunMoonParam::Auto);
        assert_eq!(parse_sun_moon_param("34.5,69.2,Kabul"), SunMoonParam::Auto);
        assert_eq!(parse_sun_moon_param("34.5, 69.2, kabul"), SunMoonParam::Auto);
        assert_eq!(
            parse_sun_moon_param("28.6,77.2,New Delhi"),
            SunMoonParam::Coords {
                lat: 28.6,
                lon: 77.2,
                label: Some("New Delhi".into()),
            }
        );
        assert_eq!(
            parse_sun_moon_param("51.5,-0.1"),
            SunMoonParam::Coords {
                lat: 51.5,
                lon: -0.1,
                label: None,
            }
        );
        assert_eq!(
            parse_sun_moon_param("Tokyo"),
            SunMoonParam::City("Tokyo".into())
        );
        assert_eq!(
            parse_sun_moon_param("Kabul"),
            SunMoonParam::City("Kabul".into())
        );
    }

    #[test]
    fn default_centered_centers_mond_clock_and_leaves_unlocked() {
        for ww in [1280, 1366, 1707, 1920, 2560, 3440] {
            let s = WidgetsSettings::default_centered(ww);
            assert!(s.enabled);
            let w = &s.widgets[0];
            assert_eq!(w.kind, "mond_clock");
            assert!(!w.locked);
            let cw = i32::from(w.scaled_size().0);
            let expected = ((ww - cw) / 2).max(24);
            assert_eq!(w.x, expected);
        }
    }

    #[test]
    fn migrate_legacy_default_clock_only_updates_untouched_legacy_clock() {
        let mut legacy = WidgetsSettings::default();
        legacy.widgets[0].x = 639;
        legacy.widgets[0].y = 28;
        legacy.widgets[0].locked = true;
        assert!(legacy.migrate_legacy_default_clock(1920));
        assert!(!legacy.widgets[0].locked);
        let (cw, _) = legacy.widgets[0].scaled_size();
        assert_eq!(legacy.widgets[0].x, (1920 - i32::from(cw)) / 2);
        // Second call is a no-op.
        assert!(!legacy.migrate_legacy_default_clock(1920));

        // Never re-adds a clock when user removed all widgets or disabled widgets.
        let mut empty = WidgetsSettings {
            enabled: false,
            global_locked: false,
            widgets: Vec::new(),
        };
        assert!(!empty.migrate_legacy_default_clock(1920));
        assert!(empty.widgets.is_empty());
    }

    #[test]
    fn clock_format_helpers_and_dot_arrow_glyphs_work() {
        for slug in [
            "mond_clock",
            "mond_rainmeter",
            "valli_clock",
            "glass_pill_clock",
            "flip_clock",
            "nothing_clock",
            "binary_clock",
            "liquid_glass_hero_clock",
        ] {
            assert!(is_clock_format_widget(slug), "{slug}");
        }
        assert!(!is_clock_format_widget("photo_frame"));
        for p in ["12h", "12H", " 12 ", "12hr", "12-hour", "ampm", "AM/PM"] {
            assert!(parse_is_12h_param(p), "{p}");
        }
        for p in ["", "24h", "24"] {
            assert!(!parse_is_12h_param(p), "{p}");
        }
        assert_ne!(dot_glyph_5x7('↑'), [0; 7]);
        assert_ne!(dot_glyph_5x7('↓'), [0; 7]);
        assert_ne!(dot_glyph_5x7('/'), [0; 7]);
    }

    #[test]
    fn widget_instance_auto_snap_roundtrips_and_defaults_true_for_legacy_json() {
        let entry = find_catalog("mond_rainmeter").unwrap();
        let mut w = WidgetInstance::from_catalog(entry, "mr_1".into(), 100, 120);
        assert!(w.auto_snap);
        w.auto_snap = false;
        let parsed = WidgetInstance::parse(&w.json()).unwrap();
        assert!(!parsed.auto_snap);

        let legacy = Json::parse(r#"{"uid":"legacy_1","kind":"mond_clock","x":80,"y":60}"#).unwrap();
        let parsed_legacy = WidgetInstance::parse(&legacy).unwrap();
        assert!(parsed_legacy.auto_snap);
    }

    #[test]
    fn compute_widget_auto_snap_snaps_start_center_end_on_x_and_y_axes() {
        let work = SnapRect { x: 0, y: 0, w: 1920, h: 1040 };
        let sibling = SnapRect { x: 200, y: 300, w: 300, h: 120 }; // x: 200 / 350 / 500, y: 300 / 360 / 420

        // Start-to-start on X and Y
        let r_start = compute_widget_auto_snap(
            SnapRect { x: 207, y: 306, w: 180, h: 80 },
            &[sibling],
            work,
            10,
        );
        assert_eq!((r_start.x, r_start.y), (200, 300));
        assert!(r_start.snapped_x && r_start.snapped_y && r_start.guides.len() == 2);

        // Center-to-center on X and Y
        let r_center = compute_widget_auto_snap(
            SnapRect { x: 255, y: 312, w: 200, h: 80 }, // cx=355 (delta -5), cy=352 (delta +8)
            &[sibling],
            work,
            10,
        );
        assert_eq!((r_center.x, r_center.y), (250, 320));
        assert!(r_center.snapped_x && r_center.snapped_y);

        // End-to-end on X and Y
        let r_end = compute_widget_auto_snap(
            SnapRect { x: 308, y: 349, w: 200, h: 80 }, // end_x=508 (delta -8), end_y=429 (delta -9)
            &[sibling],
            work,
            10,
        );
        assert_eq!((r_end.x, r_end.y), (300, 340));
        assert!(r_end.snapped_x && r_end.snapped_y);

        // Start-to-end adjacent docking on X and Y
        let r_dock = compute_widget_auto_snap(
            SnapRect { x: 506, y: 413, w: 140, h: 90 }, // start_x=506 -> 500, start_y=413 -> 420
            &[sibling],
            work,
            10,
        );
        assert_eq!((r_dock.x, r_dock.y), (500, 420));

        // Monitor center snap (work center x=960, y=520)
        let r_mon = compute_widget_auto_snap(
            SnapRect { x: 866, y: 465, w: 200, h: 100 }, // cx=966 -> 960, cy=515 -> 520
            &[],
            work,
            10,
        );
        assert_eq!((r_mon.x, r_mon.y), (860, 470));

        // Outside threshold -> no snap, no guides
        let r_free = compute_widget_auto_snap(
            SnapRect { x: 640, y: 640, w: 180, h: 80 },
            &[sibling],
            work,
            10,
        );
        assert_eq!((r_free.x, r_free.y), (640, 640));
        assert!(!r_free.snapped_x && !r_free.snapped_y && r_free.guides.is_empty());
    }

    #[test]
    fn widgets_parse_tolerates_unknown_keys_and_salvages_valid_entries() {
        let raw = r#"{
            "schema": 1,
            "enabled": true,
            "global_locked": false,
            "future_top_level": 123,
            "widgets": [
                {"uid":"q1","kind":"quote_banner","x":120,"y":80,"param":"Stay sharp","future_flag":true},
                {"uid":"bad1","kind":"removed_future_widget","x":10,"y":10},
                {"uid":"bad2","kind":"mond_clock","scale_pct":"oops"},
                {"uid":"c1","kind":"mond_clock","x":300,"y":40,"extra_nested":{"a":1}}
            ]
        }"#;
        let json = Json::parse(raw).unwrap();
        let parsed = WidgetsSettings::parse(&json).expect("valid entries must survive");
        assert!(parsed.enabled);
        assert_eq!(parsed.widgets.len(), 2);
        assert_eq!(parsed.widgets[0].uid, "q1");
        assert_eq!(parsed.widgets[0].param, "Stay sharp");
        assert_eq!(parsed.widgets[1].uid, "c1");
        assert!(WidgetsSettings::parse(&Json::array()).is_err());
    }

    #[test]
    fn custom_widget_manifest_supports_widget_json_sucrose_index_and_blocks_traversal() {
        let base = std::env::temp_dir().join(format!("lw-wgt-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        // widget.json
        let d1 = base.join("w1");
        std::fs::create_dir_all(&d1).unwrap();
        std::fs::write(d1.join("main.html"), b"<div>hi</div>").unwrap();
        std::fs::write(
            d1.join("widget.json"),
            r#"{"title":"Clock JS","entry":"main.html","width":400,"height":160}"#,
        )
        .unwrap();
        let m1 = parse_custom_widget_manifest(&d1).unwrap();
        assert_eq!(m1.title, "Clock JS");
        assert_eq!(m1.entry_rel, "main.html");
        assert_eq!((m1.width, m1.height), (400, 160));
        assert!(m1.entry_path.is_file());

        // SucroseInfo.json (also tests clamping)
        let d2 = base.join("w2");
        std::fs::create_dir_all(&d2).unwrap();
        std::fs::write(d2.join("desk.html"), b"<div>sucrose</div>").unwrap();
        std::fs::write(
            d2.join("SucroseInfo.json"),
            r#"{"Title":"Sucrose Clock","Source":"desk.html","Width":40,"Height":2000}"#,
        )
        .unwrap();
        let m2 = parse_custom_widget_manifest(&d2).unwrap();
        assert_eq!(m2.title, "Sucrose Clock");
        assert_eq!(m2.entry_rel, "desk.html");
        assert_eq!((m2.width, m2.height), (120, 900));

        // bare index.html fallback
        let d3 = base.join("w3");
        std::fs::create_dir_all(&d3).unwrap();
        std::fs::write(d3.join("index.html"), b"<div>bare</div>").unwrap();
        let m3 = parse_custom_widget_manifest(&d3).unwrap();
        assert_eq!(m3.entry_rel, "index.html");
        assert_eq!((m3.width, m3.height), (320, 180));

        // Path traversal rejected
        let d4 = base.join("w4");
        std::fs::create_dir_all(&d4).unwrap();
        std::fs::write(
            d4.join("widget.json"),
            r#"{"title":"Evil","entry":"../escape.html"}"#,
        )
        .unwrap();
        assert!(parse_custom_widget_manifest(&d4).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }
}

