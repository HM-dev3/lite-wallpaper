use litewall_core::config::{Command, Config, OutputAssignment, MESSAGE_LIMIT};
use litewall_core::coverage::Rect;
use litewall_core::host::{
    choose_host_backend, foreground_geometry, host_qualified, HostBackend, HostSignals,
};
use litewall_core::ipc::bounded_reply;
use litewall_core::json::Json;
use litewall_core::library_logic::relink_library_entries;
use litewall_core::adaptive::HardwareTier;
use litewall_core::optimizer::{
    auto_optimizes_on_apply, keeps_original, optimizer_actions, optimizer_target,
    optimizer_target_for_tier, original_of_automatic_copy, partial_copy_name, stale_partial_copy,
    unlink_prepared_copy, AssetEvidence, KEEP_ORIGINAL,
};
use litewall_core::output_selection::{
    edid_panel_key, enrich_output_identity, heal_config_assignments, merge_assignment,
    resolve_outputs, resolve_target, PRIMARY_TARGET,
};
use litewall_core::output_topology::OutputMapping;
use litewall_core::playlist::{Playlist, PlaylistCursor, Rng};
use litewall_core::restore_journal::{
    find_restore_journal_entry, resolve_restore_target_monitor, AttachedMonitorIdentity,
};
use litewall_core::settings::{performance_preset, PlaybackSettings};
use litewall_core::speed::{speed_fraction, speed_from_fraction, SPEED_PRESETS};
use litewall_core::status::{format_control_error, output_status};
use std::cell::Cell;
use std::time::{Duration, SystemTime};

#[test]
fn use_original_choice_survives_repeated_apply_and_relink() {
    let mut original = Json::object();
    original
        .set("path", "clip.mp4")
        .set("revision", "1")
        .set("bytes", 10.0);
    let mut entries = vec![original];
    assert!(!keeps_original(&entries, "clip.mp4"));
    entries[0].set(KEEP_ORIGINAL, true);
    // Reading the choice must not consume it: issue #25 reverted on the second Apply.
    assert!(keeps_original(&entries, "clip.mp4"));
    assert!(keeps_original(&entries, "clip.mp4"));
    assert!(!keeps_original(&entries, "other.mp4"));

    let mut moved = Json::object();
    moved
        .set("path", "moved.mp4")
        .set("revision", "1")
        .set("bytes", 10.0);
    let mut library = Json::Array(entries);
    assert!(relink_library_entries(&mut library, "clip.mp4", &mut moved));
    let mut entries = library.as_array().cloned().unwrap();
    assert!(keeps_original(&entries, "moved.mp4"));
    entries[0].set(KEEP_ORIGINAL, false);
    assert!(!keeps_original(&entries, "moved.mp4"));
}

#[test]
fn quality_presets_play_the_original_instead_of_a_1080p30_copy() {
    for (preset, optimizes) in [
        ("balanced", true),
        ("efficiency", true),
        ("quality", false),
        ("always", false),
    ] {
        let mode = performance_preset(preset).unwrap().behavior.adaptive_mode;
        assert_eq!(auto_optimizes_on_apply(&[], "clip.mp4", &mode), optimizes, "{preset}");
    }

    let mut original = Json::object();
    original.set("path", "clip.mp4");
    let mut copy = Json::object();
    copy.set("path", "copy.mp4").set("original_path", "clip.mp4");
    let mut entries = vec![copy, original];
    assert_eq!(original_of_automatic_copy(&entries, "copy.mp4"), Some(1));
    assert_eq!(original_of_automatic_copy(&entries, "clip.mp4"), None);
    // "Use copy" is an explicit choice, so a quality preset must not undo it.
    entries[1].set(KEEP_ORIGINAL, false);
    assert_eq!(original_of_automatic_copy(&entries, "copy.mp4"), None);
}

#[test]
fn removing_a_prepared_copy_unlinks_its_original() {
    let mut other = Json::object();
    other.set("path", "other.mp4").set("prepared_path", "keep.mp4");
    let mut original = Json::object();
    original
        .set("path", "clip.mp4")
        .set("prepared_path", "copy.mp4")
        .set("prepared_revision", "7");
    let mut entries = vec![other, original];
    assert_eq!(unlink_prepared_copy(&mut entries, "clip.mp4"), Some(1));
    assert_eq!(entries[1].str_field("prepared_path"), Some(""));
    assert_eq!(entries[1].str_field("prepared_revision"), Some(""));
    assert_eq!(entries[0].str_field("prepared_path"), Some("keep.mp4"));
    assert_eq!(unlink_prepared_copy(&mut entries, "gone.mp4"), None);
}

#[test]
fn playback_settings_validation_and_round_trip() {
    let fresh = PlaybackSettings::default();
    assert_eq!(
        fresh.behavior,
        performance_preset("balanced").unwrap().behavior
    );
    assert!(fresh.behavior.hotkeys);
    assert_eq!(fresh.fps_cap, 30);
    assert_eq!(
        fresh.behavior.pause_apps,
        vec![
            "code.exe".to_string(),
            "devenv.exe".to_string(),
            "obs64.exe".to_string()
        ]
    );
    assert_eq!(fresh.behavior.day_hour, 6);
    assert_eq!(fresh.behavior.night_hour, 18);
    let mut cleared_apps = fresh.clone();
    cleared_apps.behavior.pause_apps.clear();
    assert!(PlaybackSettings::parse(&cleared_apps.json())
        .unwrap()
        .behavior
        .pause_apps
        .is_empty());
    assert_eq!(fresh.rate_milli, 1000);
    assert!(fresh.visual.neutral());
    let mut customized = fresh.json();
    customized.set("speed", 2.0);
    if let Some(behavior) = customized.get_mut("behavior") {
        behavior.set("fullscreen", "keep");
        behavior.set("focus", "pause");
        behavior.set("power", "normal");
    }
    let preserved = PlaybackSettings::parse(&customized).unwrap();
    assert_eq!(preserved.rate_milli, 2000);
    assert_eq!(preserved.behavior.fullscreen, "keep");
    assert_eq!(preserved.behavior.focus, "pause");
    assert_eq!(preserved.behavior.power, "normal");
    let mut options = fresh.clone();
    options.rate_milli = 500;
    options.visual.values = [25, -25, 50, 75, 100];
    options.behavior.fullscreen = "release".into();
    assert_eq!(PlaybackSettings::parse(&options.json()).unwrap(), options);
    options.behavior.power = "pause".into();
    assert_eq!(options.effective_rate(true), 500);
    options.behavior.power = "reduce".into();
    assert_eq!(options.effective_rate(true), 250);
    assert_eq!(options.effective_rate(false), 500);
    for speed in [0.10, 0.123, 0.25, 0.5, 1.0, 1.23, 3.0, 4.0] {
        let mut value = fresh.json();
        value.set("speed", speed);
        assert_eq!(
            PlaybackSettings::parse(&value).unwrap().rate_milli,
            (speed * 1000.0).round() as i32
        );
    }
    for speed in [0.09, 4.001, 1.0001] {
        let mut value = fresh.json();
        value.set("speed", speed);
        assert!(PlaybackSettings::parse(&value).is_err());
    }
    for json in [
        r#"{"command":"settings","settings":{"speed":0}}"#,
        r#"{"command":"settings","settings":{"visual":{"sharpness":-1}}}"#,
        r#"{"command":"settings","settings":{"behavior":{"covered":"ignore-trust"}}}"#,
    ] {
        assert!(Command::parse(json).is_err());
    }
}

#[test]
fn config_round_trip_and_validation() {
    let mut config = Config {
        kind: "video".into(),
        path: "D:/video.mp4".into(),
        poster: "D:/frame.png".into(),
        ..Default::default()
    };
    let dump = config.json().dump();
    assert_eq!(Config::parse(&config.json()).unwrap().json().dump(), dump);
    let mut missing = config.json();
    missing.set("poster", "");
    assert!(Config::parse(&missing).is_err());
    let mut wrong_schema = config.json();
    wrong_schema.set("schema", "1");
    assert!(Config::parse(&wrong_schema).is_err());
    let legacy = config.json();
    let migrated = Config::parse(&legacy).unwrap();
    assert!(!migrated.active);
    assert_eq!(migrated.assignment("display-A").path, "D:/video.mp4");
    let a = migrated.assignment("display-A");
    let mut b = migrated.assignment("display-B");
    b.path = "B.mp4".into();
    b.settings = performance_preset("always").unwrap();
    b.fit = "fit".into();
    config.assignments = vec![a.clone(), b.clone()];
    config.active = true;
    let round = Config::parse(&config.json()).unwrap();
    assert_eq!(round.assignments, config.assignments);
    assert!(round.active);
    let mut invalid = config.json();
    if let Some(assignments) = invalid.get_mut("assignments").and_then(Json::as_array_mut) {
        assignments.push(a.json());
    }
    assert!(Config::parse(&invalid).is_err());
    let mut duplicate = config.json();
    if let Some(assignments) = duplicate
        .get_mut("assignments")
        .and_then(Json::as_array_mut)
    {
        assignments[1] = a.json();
    }
    assert!(Config::parse(&duplicate).is_err());
    assert_eq!(
        performance_preset("efficiency").unwrap().behavior.covered,
        "pause"
    );
    assert_eq!(
        performance_preset("efficiency")
            .unwrap()
            .behavior
            .fullscreen,
        "release"
    );
    assert_eq!(
        performance_preset("balanced").unwrap().behavior.power,
        "reduce"
    );
    assert_eq!(
        performance_preset("always").unwrap().behavior.covered,
        "keep"
    );
    assert!(performance_preset("turbo").is_err());
    let mut command = Command::default();
    command.verb = "assign".into();
    command.assignments = vec![a.clone(), b];
    assert_eq!(
        Command::parse(&command.json().dump()).unwrap().assignments,
        command.assignments
    );
    command.verb = "playlist".into();
    command.playlist = "id".into();
    assert_eq!(
        Command::parse(&command.json().dump()).unwrap().playlist,
        "id"
    );
}

#[test]
fn command_validation_and_bounded_replies() {
    let rejects = |raw: &str| Command::parse(raw).is_err();
    assert!(rejects("[]"));
    assert!(rejects("{broken}"));
    assert!(rejects(&"x".repeat(MESSAGE_LIMIT + 1)));
    assert!(rejects(r#"{"command":"format-drive"}"#));
    assert!(rejects(r#"{"command":"status","extra":1}"#));
    assert!(rejects(r#"{"command":"status","run_for":-1}"#));
    assert!(rejects(r#"{"command":"status","run_for":1.5}"#));
    assert!(rejects(r#"{"command":"set-video","path":"x.mp4"}"#));
    assert!(rejects("{\"command\":\"status\",\"path\":\"a\\u0000b\"}"));
    assert!(rejects(r#"{"command":"status","output":1}"#));
    assert!(rejects(r#"{"command":"status","identity":[]}"#));
    assert!(rejects(r#"{"command":"status","inject":"topology"}"#));
    let mut read = |path: &str| -> litewall_core::Result<Json> {
        match path {
            "assign.json" => {
                let mut a = OutputAssignment::default();
                a.monitor = "panel".into();
                a.path = "a.mp4".into();
                a.poster = "a.png".into();
                Ok(Json::Array(vec![a.json()]))
            }
            "settings.json" => Ok(PlaybackSettings::default().json()),
            _ => Err(litewall_core::Error::new("missing")),
        }
    };
    let command = litewall_core::config::command_from_args(
        &[
            "--set-video".into(),
            "D:/Unicode-\u{2603}.mp4".into(),
            "--poster".into(),
            "D:/frame.png".into(),
            "--fit".into(),
            "fit".into(),
            "--run-for".into(),
            "60".into(),
        ],
        &mut read,
    )
    .unwrap();
    assert_eq!(command.verb, "set-video");
    assert_eq!(command.fit, "fit");
    assert_eq!(command.run_for, 60);
    assert!(litewall_core::config::command_from_args(
        &["--pause".into(), "--resume".into()],
        &mut read
    )
    .is_err());
    assert_eq!(
        Command::parse(&command.json().dump())
            .unwrap()
            .json()
            .dump(),
        command.json().dump()
    );
    let assign = litewall_core::config::command_from_args(
        &["--assign-file".into(), "assign.json".into()],
        &mut read,
    )
    .unwrap();
    assert_eq!(assign.verb, "assign");
    assert_eq!(assign.assignments.len(), 1);
    let settings = litewall_core::config::command_from_args(
        &[
            "--settings-file".into(),
            "settings.json".into(),
            "--set-video".into(),
            "x.mp4".into(),
            "--poster".into(),
            "x.png".into(),
        ],
        &mut read,
    );
    // The settings file option does not choose a verb; the later verb is still one command.
    assert!(settings.is_ok(), "{settings:?}");

    let mut small = Json::object();
    small.set("ok", true).set("state", "playing");
    assert!(bounded_reply(small.clone()).dump().len() <= MESSAGE_LIMIT);
    assert_eq!(bounded_reply(small).str_field("state"), Some("playing"));
    let boundary = |padding: usize| {
        let mut candidate = Json::object();
        candidate
            .set("ok", true)
            .set("padding", "y".repeat(padding));
        candidate
    };
    let framing = boundary(1).dump().len() - 1;
    let mut exact = Json::object();
    exact.set("ok", true);
    exact.set("padding", "y".repeat(MESSAGE_LIMIT - framing));
    assert_eq!(exact.dump().len(), MESSAGE_LIMIT);
    assert_eq!(bounded_reply(exact.clone()).dump().len(), MESSAGE_LIMIT);
    assert!(!bounded_reply(exact).contains("truncated"));
    let mut over = Json::object();
    over.set("ok", true)
        .set("state", "playing")
        .set("padding", "z".repeat(MESSAGE_LIMIT));
    let bounded = bounded_reply(over);
    assert!(bounded.dump().len() <= MESSAGE_LIMIT);
    assert!(bounded.bool_field("truncated") == Some(true));
    assert_eq!(bounded.bool_field("ok"), Some(false));
    assert!(bounded.num_field("response_bytes").unwrap() > MESSAGE_LIMIT as f64);
    assert_eq!(bounded.str_field("state"), Some("playing"));
    let mut enormous = Json::object();
    enormous
        .set("ok", true)
        .set("padding", "q".repeat(MESSAGE_LIMIT * 8));
    assert!(bounded_reply(enormous).dump().len() <= MESSAGE_LIMIT);
}

#[test]
fn playlist_rotation_and_cursor() {
    let mut playlist = Playlist {
        id: "id".into(),
        name: "Playlist".into(),
        items: vec!["A".into(), "B".into(), "C".into()],
        seconds: 10,
        shuffle: false,
        looped: false,
        rotation_mode: String::new(),
    };
    assert_eq!(
        Playlist::parse(&playlist.json()).unwrap().items,
        playlist.items
    );
    let mut rng = Rng::new(42);
    let mut cursor = PlaylistCursor::default();
    cursor.reset(&playlist, 0, &mut rng);
    assert_eq!(cursor.move_(&playlist, 1), Some(1));
    assert_eq!(cursor.move_(&playlist, -1), Some(0));
    assert_eq!(cursor.move_(&playlist, -1), None);
    cursor.reset(&playlist, 2, &mut rng);
    assert_eq!(cursor.move_(&playlist, 1), None);
    playlist.looped = true;
    cursor.reset(&playlist, 2, &mut rng);
    assert_eq!(cursor.move_(&playlist, 1), Some(0));
    playlist.shuffle = true;
    cursor.reset(&playlist, 0, &mut rng);
    let mut seen = std::collections::BTreeSet::new();
    seen.insert(0);
    for _ in 0..2 {
        seen.insert(cursor.move_(&playlist, 1).unwrap());
    }
    assert_eq!(seen.len(), 3);
    assert_eq!(cursor.move_(&playlist, 1), Some(0));
    let mut invalid = playlist.json();
    invalid.set("seconds", 1);
    assert!(Playlist::parse(&invalid).is_err());
    let mut duplicate = playlist.json();
    if let Some(items) = duplicate.get_mut("items").and_then(Json::as_array_mut) {
        items.push("A".into());
    }
    assert!(Playlist::parse(&duplicate).is_err());
}

#[test]
fn speed_mapping_is_monotonic_and_preset_exact() {
    assert_eq!(speed_fraction(100), 0.0);
    assert!((speed_fraction(1000) - 0.5).abs() < 1e-12);
    assert_eq!(speed_fraction(4000), 1.0);
    for speed in SPEED_PRESETS {
        assert_eq!(speed_from_fraction(speed_fraction(speed)), speed);
    }
    let mut last = -1.0;
    for speed in 100..=4000 {
        let position = speed_fraction(speed);
        assert!(position > last);
        last = position;
    }
}

#[test]
fn optimizer_sizing_matches_display_and_fit() {
    let plan = optimizer_target(
        3840, 2160, 60, 1, 48_000_000, 2560, 1440, 144.0, "balanced", "fill",
    );
    assert_eq!(
        (plan.width, plan.height, plan.numerator, plan.denominator),
        (2560, 1440, 60, 1)
    );
    let plan = optimizer_target(
        3840, 2160, 60, 1, 48_000_000, 2560, 1440, 144.0, "quality", "fill",
    );
    assert_eq!((plan.width, plan.height), (3840, 2160));
    let plan = optimizer_target(
        1920,
        1080,
        24000,
        1001,
        4_000_000,
        2560,
        1440,
        60.0,
        "efficient",
        "fill",
    );
    assert_eq!(
        (plan.width, plan.height, plan.numerator, plan.denominator),
        (1920, 1080, 24000, 1001)
    );
    let plan = optimizer_target(
        3840,
        2160,
        60000,
        1001,
        40_000_000,
        2560,
        1440,
        60.0,
        "efficient",
        "fill",
    );
    assert_eq!(
        (plan.width, plan.height, plan.numerator, plan.denominator),
        (1920, 1080, 60000, 2002)
    );
    let plan = optimizer_target(
        1920, 1080, 60, 1, 8_000_000, 1920, 1080, 30.0, "balanced", "fill",
    );
    assert_eq!((plan.numerator, plan.denominator), (60, 2));
    let plan = optimizer_target(
        3840, 2160, 60, 1, 48_000_000, 3440, 1440, 60.0, "balanced", "fill",
    );
    assert_eq!((plan.width, plan.height), (3440, 1936));
    let plan = optimizer_target(
        3840, 2160, 60, 1, 48_000_000, 3440, 1440, 60.0, "balanced", "fit",
    );
    assert_eq!((plan.width, plan.height), (2560, 1440));
    let plan = optimizer_target(
        3840, 2160, 60, 1, 48_000_000, 3440, 1440, 60.0, "balanced", "stretch",
    );
    assert_eq!((plan.width, plan.height), (3440, 1440));
    let plan = optimizer_target(
        1280, 720, 30, 1, 4_000_000, 3440, 1440, 60.0, "balanced", "fill",
    );
    assert_eq!((plan.width, plan.height), (1280, 720));
    let plan = optimizer_target(
        3840, 2160, 60, 1, 48_000_000, 3440, 1440, 60.0, "quality", "fit",
    );
    assert_eq!((plan.width, plan.height), (3840, 2160));
    assert_eq!(
        optimizer_target(3840, 2160, 60, 1, 48_000_000, 0, 0, 60.0, "balanced", "fill").width,
        3840
    );
    let fps = |n: u32, d: u32, preset: &str, refresh: f64| {
        let target = optimizer_target(
            1920, 1080, n, d, 8_000_000, 1920, 1080, refresh, preset, "fill",
        );
        f64::from(target.numerator) / f64::from(target.denominator)
    };
    assert!(fps(45, 1, "efficient", 60.0) > 29.9 && fps(45, 1, "efficient", 60.0) < 30.1);
    assert!(fps(34500, 1000, "efficient", 60.0) > 29.9);
    assert!(
        fps(60000, 1001, "efficient", 60.0) > 29.9 && fps(60000, 1001, "efficient", 60.0) < 30.0
    );
    assert_eq!(fps(50, 1, "efficient", 60.0), 25.0);
    assert!(
        fps(24000, 1001, "efficient", 60.0) < 23.98 && fps(24000, 1001, "efficient", 60.0) > 23.97
    );
    assert_eq!(fps(60, 1, "balanced", 60.0), 60.0);
}

#[test]
fn optimizer_partial_and_action_rules() {
    let copy_name = partial_copy_name("Clip", 4242, 17);
    assert_eq!(copy_name, "Clip-4242-17.partial.mp4");
    assert_ne!(partial_copy_name("Clip", 4242, 18), copy_name);
    let now = SystemTime::now();
    assert!(stale_partial_copy(
        &copy_name,
        "Clip",
        now - Duration::from_secs(7200),
        now
    ));
    assert!(!stale_partial_copy(
        &copy_name,
        "Clip",
        now - Duration::from_secs(300),
        now
    ));
    assert!(!stale_partial_copy(
        "Clip.mp4",
        "Clip",
        now - Duration::from_secs(7200),
        now
    ));
    assert!(!stale_partial_copy(
        "Other-1-1.partial.mp4",
        "Clip",
        now - Duration::from_secs(7200),
        now
    ));
    assert!(!stale_partial_copy(
        "Clip.partial.mp4",
        "Clip",
        now - Duration::from_secs(7200),
        now
    ));

    let mut original = Json::object();
    original
        .set("path", "old.mp4")
        .set("bytes", 100)
        .set("revision", "revision-a")
        .set("prepared_path", "prepared.mp4")
        .set("prepared_revision", "copy-a")
        .set("favorite", true);
    let mut prepared = Json::object();
    prepared
        .set("path", "prepared.mp4")
        .set("original_path", "old.mp4")
        .set("revision", "copy-a");
    let entries = vec![original.clone(), prepared.clone()];
    let source_present = Cell::new(true);
    let copy_present = Cell::new(true);
    let source_fresh = Cell::new(true);
    let copy_fresh = Cell::new(true);
    let probe = |item: &Json| {
        let copy = item.str_field("path") == Some("prepared.mp4");
        let exists = if copy {
            copy_present.get()
        } else {
            source_present.get()
        };
        AssetEvidence {
            exists,
            readable: exists,
            fresh: if copy {
                copy_fresh.get()
            } else {
                source_fresh.get()
            },
            playable: true,
            managed: copy,
        }
    };
    let actions = optimizer_actions(&entries, "old.mp4", probe, true, false, false, &Json::Null);
    assert!(actions.play_original && actions.play_prepared && !actions.relink);
    assert!(actions.remove && !actions.convert && !actions.cancel);
    copy_present.set(false);
    let actions = optimizer_actions(&entries, "old.mp4", probe, true, false, false, &Json::Null);
    assert!(!actions.play_prepared && actions.play_original && actions.remove);
    copy_present.set(true);
    copy_fresh.set(false);
    assert!(
        !optimizer_actions(&entries, "old.mp4", probe, true, false, false, &Json::Null)
            .play_prepared
    );
    copy_fresh.set(true);
    source_fresh.set(false);
    assert!(
        !optimizer_actions(&entries, "old.mp4", probe, true, false, false, &Json::Null)
            .play_prepared
    );
    source_fresh.set(true);
    source_present.set(false);
    let actions = optimizer_actions(
        &entries,
        "prepared.mp4",
        probe,
        true,
        false,
        false,
        &Json::Null,
    );
    assert!(actions.relink && !actions.play_original && actions.play_prepared);
    assert_eq!(actions.original, 0);
    source_present.set(true);
    assert!(
        !optimizer_actions(
            &entries,
            "prepared.mp4",
            probe,
            true,
            false,
            false,
            &Json::Null
        )
        .relink
    );
    let mut stale_entry = entries.clone();
    stale_entry[0].set("prepared_revision", "stale-copy");
    assert!(
        !optimizer_actions(
            &stale_entry,
            "old.mp4",
            probe,
            true,
            false,
            false,
            &Json::Null
        )
        .play_prepared
    );
    let mut proposal = Json::object();
    proposal
        .set("source", "old.mp4")
        .set("revision", "revision-a")
        .set("conversion_useful", true);
    assert!(optimizer_actions(&entries, "old.mp4", probe, true, false, false, &proposal).convert);
    assert!(!optimizer_actions(&entries, "old.mp4", probe, true, true, false, &proposal).convert);
    let actions = optimizer_actions(&entries, "old.mp4", probe, false, true, true, &proposal);
    assert!(actions.cancel && !actions.play_original && !actions.play_prepared);
    assert!(!actions.remove && !actions.convert);
}

#[test]
fn library_relink_preserves_or_detaches_prepared_links() {
    let mut original = Json::object();
    original
        .set("path", "old.mp4")
        .set("bytes", 100)
        .set("revision", "revision-a")
        .set("prepared_path", "prepared.mp4")
        .set("prepared_revision", "copy-a")
        .set("favorite", true);
    let mut prepared = Json::object();
    prepared
        .set("path", "prepared.mp4")
        .set("original_path", "old.mp4");
    let mut entries = Json::Array(vec![original.clone(), prepared.clone()]);
    let mut replacement = Json::object();
    replacement
        .set("path", "moved.mp4")
        .set("bytes", 100)
        .set("revision", "revision-a");
    assert!(relink_library_entries(
        &mut entries,
        "old.mp4",
        &mut replacement
    ));
    assert_eq!(entries.as_array().unwrap().len(), 2);
    assert_eq!(replacement.str_field("prepared_path"), Some("prepared.mp4"));
    assert_eq!(
        entries.as_array().unwrap()[1].str_field("original_path"),
        Some("moved.mp4")
    );
    let mut entries = Json::Array(vec![original.clone(), prepared.clone()]);
    replacement.set("revision", "different-video");
    assert!(relink_library_entries(
        &mut entries,
        "old.mp4",
        &mut replacement
    ));
    assert!(replacement.str_field("prepared_path").unwrap().is_empty());
    assert!(entries.as_array().unwrap()[1]
        .str_field("original_path")
        .unwrap()
        .is_empty());
    assert_eq!(replacement.bool_field("favorite"), Some(true));
    let mut full = Json::Array(vec![original.clone()]);
    for index in 1..64 {
        let mut entry = Json::object();
        entry.set("path", format!("{index}.mp4"));
        full.as_array_mut().unwrap().push(entry);
    }
    replacement.set("path", "moved.mp4");
    replacement.set("revision", "revision-a");
    assert!(relink_library_entries(
        &mut full,
        "old.mp4",
        &mut replacement
    ));
    assert_eq!(full.as_array().unwrap().len(), 64);
}

#[test]
fn restore_journal_migrates_only_unique_identities() {
    let mut rows = Json::array();
    let mut r0 = Json::object();
    r0.set("monitor", "\\\\?\\DISPLAY#OLD#uid4353")
        .set("original", "C:\\orig.jpg")
        .set("owned", "C:\\owned.png")
        .set("pending", "")
        .set("identity", "gpu0:100:200:1");
    rows.push(r0);
    let mut r1 = Json::object();
    r1.set("monitor", "\\\\?\\DISPLAY#EXT#uid999")
        .set("original", "C:\\ext.jpg")
        .set("owned", "C:\\owned2.png")
        .set("pending", "");
    rows.push(r1);
    let attached = vec!["\\\\?\\DISPLAY#NEW#uid512".to_string()];
    let mapped = vec![AttachedMonitorIdentity {
        monitor: "\\\\?\\DISPLAY#NEW#uid512".into(),
        stable_identity: "gpu0:100:200:1".into(),
    }];
    assert_eq!(
        find_restore_journal_entry(
            &rows,
            "\\\\?\\DISPLAY#NEW#uid512",
            "gpu0:100:200:1",
            &attached
        ),
        Some(0)
    );
    assert_eq!(
        resolve_restore_target_monitor(&rows, 0, &attached, &mapped),
        "\\\\?\\DISPLAY#NEW#uid512"
    );
    assert!(resolve_restore_target_monitor(&rows, 1, &attached, &mapped).is_empty());
    let first_row = rows.as_array().unwrap()[0].clone();
    rows.as_array_mut().unwrap().push(first_row);
    assert_eq!(
        find_restore_journal_entry(
            &rows,
            "\\\\?\\DISPLAY#NEW#uid512",
            "gpu0:100:200:1",
            &attached
        ),
        None
    );
    let mut live = Json::array();
    live.push(rows.as_array().unwrap()[0].clone());
    let both = vec![
        "\\\\?\\DISPLAY#OLD#uid4353".to_string(),
        "\\\\?\\DISPLAY#NEW#uid512".to_string(),
    ];
    assert_eq!(
        find_restore_journal_entry(&live, "\\\\?\\DISPLAY#NEW#uid512", "gpu0:100:200:1", &both),
        None
    );
}

#[test]
fn status_text_and_error_cleanup() {
    let mut status = Json::object();
    status
        .set("dynamic", true)
        .set("ready", true)
        .set("presenting", false);
    assert_eq!(output_status(&status, 0, false), "Starting wallpaper");
    assert_eq!(output_status(&status, 0, true), "Restoring wallpaper");
    status.set("presenting", true);
    assert_eq!(output_status(&status, 0, true), "Playing");
    assert_eq!(
        output_status(
            &status,
            litewall_core::policy::PAUSED | litewall_core::policy::FULLSCREEN,
            false
        ),
        "Paused"
    );
    assert_eq!(
        output_status(&status, litewall_core::policy::SAVER, false),
        "Suspended: power"
    );
    assert_eq!(
        output_status(&status, litewall_core::policy::DESKTOP_COVERED, false),
        "Suspended: covered"
    );
    assert_eq!(
        output_status(&status, litewall_core::policy::FOCUSED_APP, false),
        "Suspended: focused app"
    );
    assert_eq!(
        output_status(&status, litewall_core::policy::LOCKED, false),
        "Suspended: system"
    );
    status.set("dynamic", false).set("poster_verified", true);
    assert_eq!(output_status(&status, 0, false), "Static fallback");
    status.set("policy_released", true);
    assert_eq!(
        output_status(&status, 0, false),
        "Suspended: fullscreen / maximized"
    );
    status.set("waiting_desktop", true);
    assert_eq!(output_status(&status, 0, true), "Waiting for desktop");
    let mut span = Json::object();
    span.set("dynamic", false)
        .set("poster_verified", false)
        .set("blocker", "wallpaper-position");
    assert_eq!(
        output_status(&span, 0, false),
        "Static: Windows fit is Span"
    );
    assert_eq!(
        format_control_error(
            "open local video HRESULT=3222098450 Windows has no compatible decoder for this video."
                .into()
        )
        .find("HRESULT="),
        None
    );
    assert!(format_control_error(
        "open local video HRESULT=3222098450 Windows has no compatible decoder for this video."
            .into()
    )
    .contains("Windows has no compatible decoder"));
    assert_eq!(
        format_control_error("open local video HRESULT=2147500037".into()),
        "open local video. Try again or choose another video."
    );
    assert_eq!(
        format_control_error("commit config Win32=32".into()),
        "commit config."
    );
}

#[test]
fn host_selection_geometry_and_qualification() {
    assert_eq!(
        choose_host_backend(HostSignals {
            identity: true,
            unique: true,
            icons_visible: true,
            icons_cover: true,
            direct_icons: true,
            raised: true,
            layered_icons: true,
            worker_behind: true,
        }),
        HostBackend::RaisedProgman
    );
    assert_eq!(
        choose_host_backend(HostSignals {
            identity: true,
            unique: true,
            icons_visible: true,
            icons_cover: true,
            direct_icons: true,
            raised: true,
            layered_icons: true,
            worker_behind: false,
        }),
        HostBackend::Unsupported
    );
    assert_eq!(
        choose_host_backend(HostSignals {
            identity: true,
            unique: true,
            icons_visible: true,
            icons_cover: true,
            direct_icons: false,
            raised: false,
            layered_icons: false,
            worker_behind: true,
        }),
        HostBackend::ClassicWorkerW
    );
    assert_eq!(
        choose_host_backend(HostSignals {
            identity: true,
            unique: true,
            icons_visible: false,
            icons_cover: true,
            direct_icons: true,
            raised: true,
            layered_icons: true,
            worker_behind: true,
        }),
        HostBackend::RaisedProgman
    );
    assert_eq!(
        choose_host_backend(HostSignals {
            identity: true,
            unique: true,
            icons_visible: false,
            icons_cover: true,
            direct_icons: false,
            raised: false,
            layered_icons: false,
            worker_behind: true,
        }),
        HostBackend::ClassicWorkerW
    );
    assert_eq!(
        choose_host_backend(HostSignals {
            identity: false,
            unique: true,
            icons_visible: true,
            icons_cover: true,
            raised: false,
            worker_behind: true,
            ..Default::default()
        }),
        HostBackend::Unsupported
    );
    assert!(host_qualified(true, 1, true, true));
    assert!(host_qualified(true, 2, true, true));
    assert!(host_qualified(true, 8, true, true));
    assert!(!host_qualified(true, 9, true, true));
    assert!(!host_qualified(false, 1, true, true));
    assert!(host_qualified(true, 1, true, false));
    assert!(!host_qualified(true, 2, true, false));
    assert!(!host_qualified(true, 1, false, false));

    let monitor = Rect::new(0, 0, 2560, 1440);
    let work = Rect::new(0, 0, 2560, 1368);
    let geometry = foreground_geometry(work, monitor, monitor, work, true, 6);
    assert!(!geometry.fullscreen && geometry.maximized);
    assert!(
        foreground_geometry(
            Rect::new(4, 3, 2556, 1364),
            monitor,
            monitor,
            work,
            false,
            6
        )
        .maximized
    );
    assert!(
        foreground_geometry(Rect::new(50, 50, 800, 600), monitor, monitor, work, true, 6).maximized
    );
    let geometry = foreground_geometry(
        Rect::new(50, 50, 800, 600),
        monitor,
        monitor,
        work,
        false,
        6,
    );
    assert!(!geometry.fullscreen && !geometry.maximized);
    let geometry =
        foreground_geometry(work, Rect::new(2560, 0, 5120, 1440), monitor, work, true, 6);
    assert!(!geometry.fullscreen && !geometry.maximized);
    assert!(foreground_geometry(monitor, monitor, monitor, work, false, 6).fullscreen);
}

#[test]
fn output_identity_resolution_and_merge() {
    let out = |monitor: &str, identity: &str, primary: bool, left: i32| {
        let mut mapping = OutputMapping::default();
        mapping.monitor = monitor.into();
        mapping.stable_identity = identity.into();
        mapping.primary = primary;
        mapping.bounds = Rect::new(left, 0, left + 1920, 1080);
        mapping.supported = true;
        mapping.adapter = 1;
        mapping.source = if left != 0 { 1 } else { 0 };
        mapping.refresh_numerator = 60;
        mapping.anchor = 1;
        mapping.shell_birth = 1;
        mapping
    };
    let now = vec![
        out("panel-new", "gpu:1:1:0", true, 0),
        out("ext-new", "gpu:2:2:0", false, 1920),
    ];
    let mut saved = OutputAssignment::default();
    saved.monitor = "panel-old".into();
    saved.identity = "gpu:1:1:0".into();
    saved.path = "a.mp4".into();
    saved.poster = "a.png".into();
    let mut config = Config {
        kind: "video".into(),
        path: "a.mp4".into(),
        poster: "a.png".into(),
        assignments: vec![saved.clone()],
        active: true,
        ..Default::default()
    };
    let mut no_identity = saved.clone();
    no_identity.identity.clear();
    let mut legacy = config.clone();
    legacy.assignments = vec![no_identity];
    let stale = resolve_outputs(&legacy, &now);
    assert!(stale.concrete.assignments.is_empty() && stale.unresolved.len() == 1);
    let fixed = resolve_outputs(&config, &now);
    assert_eq!(fixed.concrete.assignments.len(), 1);
    assert_eq!(fixed.concrete.assignments[0].monitor, "panel-new");
    let mut healed = config.clone();
    let resolution = resolve_outputs(&healed, &now);
    assert!(enrich_output_identity(&mut healed, &resolution));
    assert_eq!(healed.assignments[0].monitor, "panel-new");
    assert_eq!(healed.assignments[0].identity, "gpu:1:1:0");
    let stable = resolve_outputs(&healed, &now);
    assert!(!enrich_output_identity(&mut healed, &stable));
    let exact = resolve_target("ext-new", "", &now, true).unwrap();
    assert_eq!(exact.stable_identity, "gpu:2:2:0");
    assert!(resolve_target("gone", "same", &now, true).is_none());
    let mut list = vec![saved.clone()];
    let mut next = saved.clone();
    next.monitor = "panel-new".into();
    next.path = "c.mp4".into();
    merge_assignment(&mut list, next);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].monitor, "panel-new");
    let mut other = OutputAssignment::default();
    other.monitor = "ext-new".into();
    other.identity = "gpu:2:2:0".into();
    other.path = "d.mp4".into();
    merge_assignment(&mut list, other.clone());
    assert_eq!(list.len(), 2);
    other.path = "e.mp4".into();
    merge_assignment(&mut list, other);
    assert_eq!(list[1].path, "e.mp4");
    config.assignments = vec![saved.clone()];
    assert_eq!(
        Config::parse(&config.json()).unwrap().assignments,
        config.assignments
    );
    let mut command = Command::default();
    command.verb = "set-video".into();
    command.path = "x.mp4".into();
    command.poster = "x.png".into();
    command.output = "panel-new".into();
    command.identity = "gpu:1:1:0".into();
    assert_eq!(
        Command::parse(&command.json().dump()).unwrap().identity,
        "gpu:1:1:0"
    );
    assert!(Command::parse(&Command::default().json().dump())
        .unwrap()
        .identity
        .is_empty());
    let _ = PRIMARY_TARGET;
}

#[test]
fn identity_links_are_safe() {
    assert!(litewall_core::build::safe_link(
        "https://example.com/support"
    ));
    assert!(litewall_core::build::safe_link(
        "https://github.com/sponsors/developer"
    ));
    assert!(!litewall_core::build::safe_link("javascript:alert(1)"));
    assert!(!litewall_core::build::safe_link(
        "https://user:secret@example.com"
    ));
    assert!(!litewall_core::build::safe_link(
        "https://example.com/\nfile"
    ));
    assert!(!litewall_core::build::safe_link("file:///C:/"));
    assert!(!litewall_core::build::safe_link("https://localhost/"));
    assert!(!litewall_core::build::safe_link("https://127.0.0.1/"));
    assert_eq!(
        litewall_core::build::metadata().str_field("version"),
        Some(litewall_core::build::VERSION)
    );
    assert_eq!(litewall_core::build::COMMIT.len(), 40);
}

#[test]
fn v2_audio_fps_cap_center_gif_and_monitor_modes() {
    use litewall_core::settings::AudioSettings;
    let mut cfg = Config {
        kind: "gif".into(),
        path: "D:/loop.gif".into(),
        fit: "center".into(),
        monitor_mode: "span".into(),
        ..Default::default()
    };
    cfg.settings.fps_cap = 60;
    cfg.settings.audio = AudioSettings {
        muted: false,
        volume: 75,
        auto_mute_other_audio: true,
        auto_mute_fullscreen: true,
    };
    for count in 1..=8 {
        let mut assign = OutputAssignment::default();
        assign.monitor = format!("DISPLAY{count}");
        assign.path = format!("D:/{count}.mp4");
        assign.poster = format!("D:/{count}.png");
        assign.fit = "center".into();
        cfg.assignments.push(assign);
    }
    let round = Config::parse(&cfg.json()).unwrap();
    assert_eq!(round, cfg);
    assert!(PlaybackSettings::parse(&Json::parse(r#"{"fps_cap":45}"#).unwrap()).is_err());
    assert!(PlaybackSettings::parse(&Json::parse(r#"{"audio":{"volume":101}}"#).unwrap()).is_err());
    let mut legacy = Json::object();
    legacy.set("speed", 1.5);
    let parsed_legacy = PlaybackSettings::parse(&legacy).unwrap();
    assert_eq!(parsed_legacy.fps_cap, 30);
    assert!(parsed_legacy.audio.muted);
    assert_eq!(parsed_legacy.audio.volume, 50);

    let mut dummy = |_p: &str| Err(litewall_core::Error::new("none"));
    let cmd = litewall_core::config::command_from_args(
        &[
            "--set-video".into(),
            "D:/a.mp4".into(),
            "--poster".into(),
            "D:/a.png".into(),
            "--fit".into(),
            "center".into(),
            "--fix-fit".into(),
        ],
        &mut dummy,
    )
    .unwrap();
    assert_eq!(cmd.verb, "set-video");
    assert_eq!(cmd.fit, "center");
    assert!(cmd.fix_fit);
}

#[test]
fn deep_audit_core_fixes_and_automation_logic() {
    use litewall_core::blocker::{playback_blocker, BlockerInput};
    use litewall_core::coverage::Certificate;
    use litewall_core::host::backdrop_is_uncertain;
    use litewall_core::output_topology::{
        OutputMapping, OutputOperations, OutputTopology, OutputView,
    };
    use litewall_core::policy::{Policy, Timeline, APP_RULE, INVALID_HOST};
    use litewall_core::presenters::{Busy, PresenterDispatcher, PresenterIdentity};
    use litewall_core::resource_gate::ResourceGate;
    use litewall_core::settings::{
        evaluate_auto_switch, format_pause_apps_csv, matches_pause_app, matches_pause_app_linux,
        normalize_pause_app_linux, parse_pause_apps_csv, BehaviorSettings,
    };
    use litewall_core::status::{format_control_error, output_status};
    use litewall_core::traits::ResourceIdentity;

    // 1. JSON 64KB + UTF-8 BOM + escaped quotes/unicode roundtrip
    let mut big = String::from("\u{feff}{\"big\":\"");
    for i in 0..64000 {
        big.push((b'a' + (i % 26) as u8) as char);
    }
    big.push_str("\",\"utf\":\"\\u2603\"}");
    let parsed_big = Json::parse(&big).unwrap();
    assert_eq!(parsed_big.str_field("big").unwrap().len(), 64000);
    assert_eq!(parsed_big.str_field("utf").unwrap(), "☃");

    // 2. DWMSBT_AUTO (0), DWMSBT_NONE (1), and Mica (2/4, static wallpaper sample) are opaque
    //    to live desktop motion; only DWMSBT_TRANSIENTWINDOW (3, Acrylic) is uncertain.
    assert!(!backdrop_is_uncertain(0, 0));
    assert!(!backdrop_is_uncertain(0, 1));
    assert!(!backdrop_is_uncertain(0, 2));
    assert!(backdrop_is_uncertain(0, 3));
    assert!(!backdrop_is_uncertain(0, 4));

    // 3. OutputTopology keeps INVALID_HOST on unsupported/failed outputs
    struct NoopOps;
    impl OutputOperations for NoopOps {
        fn retire(&mut self, _view: &OutputView) {}
        fn poster(&mut self, _mapping: &OutputMapping) -> bool {
            false
        }
        fn build(&mut self, _view: &OutputView) -> u64 {
            0
        }
    }
    let topo = OutputTopology::new();
    let ticket = topo.begin(&[], true, Some(100));
    let unsupported = OutputMapping {
        monitor: "M1".into(),
        bounds: litewall_core::coverage::Rect::new(0, 0, 1920, 1080),
        refresh_numerator: 60,
        refresh_denominator: 1,
        supported: false,
        ..Default::default()
    };
    let mut ops = NoopOps;
    assert!(topo.commit(ticket, &[unsupported], &mut ops, Some(101)));
    let outputs = topo.outputs();
    let out0 = outputs[0].borrow();
    assert_ne!(
        out0.media.admission.read(false, Some(102)).gates & INVALID_HOST,
        0
    );

    // 4. PresenterDispatcher available(!eligible) + completed() busy reset
    let mut disp = PresenterDispatcher::new();
    let pid = PresenterIdentity {
        output: litewall_core::presenters::OutputIdentity {
            id: 1,
            incarnation: 1,
        },
        presenter: 1,
        adapter: ResourceIdentity {
            id: 1,
            generation: 1,
        },
        producer: ResourceIdentity {
            id: 1,
            generation: 1,
        },
    };
    let st = disp.add(pid);
    st.pending = true;
    st.eligible = true;
    st.capacity_ready = true;
    assert_eq!(disp.busy(pid), Busy::Waiting);
    disp.find_mut(pid).unwrap().eligible = false;
    assert!(!disp.available(pid));
    assert!(!disp.find(pid).unwrap().capacity_waiting);
    disp.find_mut(pid).unwrap().eligible = true;
    assert!(disp.completed(pid));
    assert_eq!(disp.busy(pid), Busy::Waiting);

    // 5. Timeline::default().rate() does not panic
    let mut tl = Timeline::default();
    assert_eq!(tl.rate_milli, 1000);
    tl.rate(500, None).unwrap();

    // 6. ResourceGate sustained low memory refreshes dwell anchor
    let mut rg = ResourceGate::default();
    assert!(rg.observe(true, true, 0, false));
    assert!(!rg.observe(true, true, 2_900_000, false));
    assert!(!rg.observe(true, false, 3_500_000, false) && rg.active());
    assert!(rg.observe(true, false, 6_000_000, false) && !rg.active());

    // 7. Optimizer gcd(0,0) guard and portrait cap
    let degenerate = optimizer_target(1920, 1080, 0, 0, 0, 1920, 1080, 60.0, "balanced", "fill");
    assert!(degenerate.denominator > 0 && degenerate.numerator > 0);
    let portrait = optimizer_target(1080, 1920, 60, 1, 20_000_000, 1080, 1920, 60.0, "efficient", "fill");
    assert_eq!((portrait.width, portrait.height), (1080, 1920));

    // 8. safe_link accepts wallpaperwaves & motionbgs and blocks obfuscated local targets
    assert!(litewall_core::build::safe_link("https://wallpaperwaves.com/"));
    assert!(litewall_core::build::safe_link("https://motionbgs.com/"));
    assert!(!litewall_core::build::safe_link("https://localhost./"));
    assert!(!litewall_core::build::safe_link("https://sub.localhost/"));
    assert!(!litewall_core::build::safe_link("https://192.168.1.1/"));
    assert!(!litewall_core::build::safe_link("https://example.com/\x07bad"));

    // 9. Command::json preserves settings for set-gif/set-image & --fix-fit order independent
    let mut gif_cmd = Command::default();
    gif_cmd.verb = "set-gif".into();
    gif_cmd.path = "D:/loop.gif".into();
    gif_cmd.settings.fps_cap = 30;
    let parsed_gif = Command::parse(&gif_cmd.json().dump()).unwrap();
    assert_eq!(parsed_gif.settings.fps_cap, 30);

    let mut read_none = |_: &str| Err(litewall_core::Error::new("nope"));
    let fix_first = litewall_core::config::command_from_args(
        &[
            "--fix-fit".into(),
            "--set-image".into(),
            "D:/wall.png".into(),
        ],
        &mut read_none,
    )
    .unwrap();
    assert_eq!(fix_first.verb, "set-image");
    assert!(fix_first.fix_fit);

    let fix_only =
        litewall_core::config::command_from_args(&["--fix-fit".into()], &mut read_none).unwrap();
    assert_eq!(fix_only.verb, "fix-fit");

    for verb in ["register-startup", "unregister-startup", "query-startup"] {
        let arg = format!("--{verb}");
        let cmd = litewall_core::config::command_from_args(&[arg], &mut read_none).unwrap();
        assert_eq!(cmd.verb, verb);
    }

    // 10. Status, bare HRESULT stripping, APP_RULE, pause apps & auto-switch helpers
    assert_eq!(output_status(&Json::object(), APP_RULE, false), "Suspended: app rule");
    assert_eq!(
        playback_blocker(&BlockerInput {
            gates: APP_RULE,
            dynamic: true,
            ..Default::default()
        })
        .code,
        "app-rule"
    );
    assert_eq!(
        format_control_error("HRESULT=2147942405".into()),
        "Try again or choose another video."
    );
    let _ = (Policy::default(), Certificate::default());

    let parsed_apps = parse_pause_apps_csv("C:\\Games\\valorant.exe, obs64, \"discord.exe\", obs64");
    assert_eq!(parsed_apps, vec!["valorant.exe", "obs64.exe", "discord.exe"]);
    assert_eq!(
        format_pause_apps_csv(&parsed_apps),
        "valorant.exe, obs64.exe, discord.exe"
    );
    assert!(matches_pause_app(&parsed_apps, "C:\\OBS\\OBS64.EXE"));
    assert!(!matches_pause_app(&parsed_apps, "notepad.exe"));

    assert_eq!(
        normalize_pause_app_linux("C:\\OBS\\obs64.exe").as_deref(),
        Some("obs")
    );
    assert_eq!(
        normalize_pause_app_linux("/usr/bin/blender").as_deref(),
        Some("blender")
    );
    assert!(matches_pause_app_linux(
        &parsed_apps,
        "/usr/bin/obs"
    ));
    assert!(matches_pause_app_linux(
        &["blender.exe".into()],
        "blender-bin"
    ));
    assert!(!matches_pause_app_linux(&parsed_apps, "kate"));

    let mut auto = BehaviorSettings::default();
    auto.auto_switch_mode = "theme".into();
    auto.day_path = "D:/day.mp4".into();
    auto.night_path = "D:/night.mp4".into();
    assert_eq!(evaluate_auto_switch(&auto, true, 12), Some(("D:/day.mp4", "")));
    assert_eq!(evaluate_auto_switch(&auto, false, 12), Some(("D:/night.mp4", "")));
    auto.auto_switch_mode = "schedule".into();
    auto.day_hour = 7;
    auto.night_hour = 19;
    assert_eq!(evaluate_auto_switch(&auto, false, 7), Some(("D:/day.mp4", "")));
    assert_eq!(evaluate_auto_switch(&auto, true, 19), Some(("D:/night.mp4", "")));
    assert_eq!(evaluate_auto_switch(&auto, true, 3), Some(("D:/night.mp4", "")));
}

#[test]
fn heal_config_assignments_recovers_poisoned_primary_duplicate() {
    use litewall_core::output_selection::heal_config_assignments;
    let attached = vec![OutputMapping {
        monitor: "\\\\?\\display#tmx1400#5&2b4d4553&0&uid4353#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}".into(),
        stable_identity: "\\\\?\\pci#ven_10de&dev_24a0:47185:5120:0".into(),
        primary: true,
        supported: true,
        bounds: Rect::new(0, 0, 2560, 1440),
        ..Default::default()
    }];

    let mut stale = OutputAssignment::default();
    stale.monitor = attached[0].monitor.clone();
    stale.path = "C:\\Users\\test\\celestial-veil.mp4".into();
    stale.poster = "C:\\Users\\test\\celestial.png".into();
    stale.settings.behavior.auto_switch_mode = "theme".into();
    stale.settings.visual.values = [-29, 58, 43, 0, 0];

    let mut latest = OutputAssignment::default();
    latest.monitor = PRIMARY_TARGET.into();
    latest.identity = attached[0].stable_identity.clone();
    latest.path = "C:\\Users\\test\\crown-of-midnight.mp4".into();
    latest.poster = "C:\\Users\\test\\crown.png".into();
    latest.fit = "fit".into();
    latest.settings.behavior.auto_switch_mode = "off".into();
    latest.settings.behavior.pause_apps = vec!["code.exe".into(), "obs64.exe".into()];
    latest.settings.visual.values = [0, 0, -3, 0, 15];

    let mut config = Config {
        kind: "video".into(),
        path: stale.path.clone(),
        poster: stale.poster.clone(),
        output: PRIMARY_TARGET.into(),
        settings: stale.settings.clone(),
        assignments: vec![stale, latest.clone()],
        active: true,
        ..Default::default()
    };

    assert!(heal_config_assignments(&mut config, &attached));
    assert_eq!(config.assignments.len(), 1);
    assert_eq!(config.assignments[0].monitor, attached[0].monitor);
    assert_eq!(config.assignments[0].identity, attached[0].stable_identity);
    assert_eq!(config.assignments[0].path, latest.path);
    assert_eq!(config.assignments[0].settings.behavior.auto_switch_mode, "off");
    assert_eq!(config.path, latest.path);
    assert_eq!(config.poster, latest.poster);
    assert_eq!(config.fit, "fit");
    assert_eq!(config.settings, latest.settings);
    assert!(config.output.is_empty());

    let resolution = resolve_outputs(&config, &attached);
    assert!(resolution.unresolved.is_empty());
    assert_eq!(resolution.concrete.assignments.len(), 1);
    assert_eq!(resolution.concrete.assignments[0].path, latest.path);

    // Calling again is a no-op
    assert!(!heal_config_assignments(&mut config, &attached));
}

#[test]
fn heal_config_assignments_preserves_disconnected_secondary_monitor() {
    use litewall_core::output_selection::heal_config_assignments;
    let attached = vec![OutputMapping {
        monitor: "DISPLAY-1".into(),
        stable_identity: "gpu:1:1:0".into(),
        primary: true,
        supported: true,
        bounds: Rect::new(0, 0, 1920, 1080),
        ..Default::default()
    }];

    let mut d1 = OutputAssignment::default();
    d1.monitor = "DISPLAY-1".into();
    d1.identity = "gpu:1:1:0".into();
    d1.path = "D:/one.mp4".into();
    d1.poster = "D:/one.png".into();

    let mut d2 = OutputAssignment::default();
    d2.monitor = "DISPLAY-2-UNPLUGGED".into();
    d2.identity = "gpu:2:2:0".into();
    d2.path = "D:/two.mp4".into();
    d2.poster = "D:/two.png".into();

    let mut config = Config {
        kind: "video".into(),
        path: d1.path.clone(),
        poster: d1.poster.clone(),
        assignments: vec![d1, d2],
        active: true,
        ..Default::default()
    };

    assert!(!heal_config_assignments(&mut config, &attached));
    assert_eq!(config.assignments.len(), 2);
    assert_eq!(config.assignments[1].monitor, "DISPLAY-2-UNPLUGGED");
    assert_eq!(config.assignments[1].path, "D:/two.mp4");
}

#[test]
fn merge_assignment_resolved_prevents_primary_duplicates() {
    use litewall_core::output_selection::merge_assignment_resolved;
    let attached = vec![OutputMapping {
        monitor: "\\\\?\\display#primary".into(),
        stable_identity: "gpu:primary:0".into(),
        primary: true,
        supported: true,
        bounds: Rect::new(0, 0, 2560, 1440),
        ..Default::default()
    }];

    let mut initial = OutputAssignment::default();
    initial.monitor = attached[0].monitor.clone();
    initial.path = "D:/first.mp4".into();
    initial.poster = "D:/first.png".into();

    let mut list = vec![initial];
    let mut incoming = OutputAssignment::default();
    incoming.monitor = PRIMARY_TARGET.into();
    incoming.identity = attached[0].stable_identity.clone();
    incoming.path = "D:/second.mp4".into();
    incoming.poster = "D:/second.png".into();

    merge_assignment_resolved(&mut list, incoming, &attached);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].monitor, attached[0].monitor);
    assert_eq!(list[0].identity, attached[0].stable_identity);
    assert_eq!(list[0].path, "D:/second.mp4");
}

#[test]
fn custom_hotkey_bindings_parse_roundtrip_and_default_omission() {
    use litewall_core::settings::parse_hotkey_binding;
    let defaults = PlaybackSettings::default();
    let default_json = defaults.json();
    let behavior_obj = default_json.get("behavior").unwrap();
    for k in ["hotkey_pause", "hotkey_mute", "hotkey_next", "hotkey_prev"] {
        assert!(behavior_obj.get(k).is_none());
    }

    let b1 = parse_hotkey_binding("ctrl + shift + f9").unwrap();
    assert_eq!(b1.canonical(), "Ctrl+Shift+F9");
    let b2 = parse_hotkey_binding("Win + Alt + ArrowLeft").unwrap();
    assert_eq!(b2.canonical(), "Win+Alt+Left");
    assert!(parse_hotkey_binding("P").is_none()); // missing modifier
    assert!(parse_hotkey_binding("Ctrl++P").is_none());
    assert!(parse_hotkey_binding("Ctrl+F13").is_none());

    // Pause apps default list should serialize cleanly even before customization.
    assert!(behavior_obj.get("pause_apps").is_some());
    let mut custom = PlaybackSettings::default();
    custom.behavior.hotkey_pause = "ctrl+shift+p".into();
    custom.behavior.hotkey_next = "win+alt+right".into();
    let round = PlaybackSettings::parse(&custom.json()).unwrap();
    assert_eq!(round.behavior.hotkey_pause, "Ctrl+Shift+P");
    assert_eq!(round.behavior.hotkey_next, "Win+Alt+Right");
    assert!(round.behavior.hotkey_mute.is_empty());

    assert!(PlaybackSettings::parse(
        &Json::parse(r#"{"behavior":{"hotkey_pause":"P"}}"#).unwrap()
    )
    .is_err());

    let v1_json = Json::parse(r#"{"behavior":{"fullscreen":"pause","hotkeys":true}}"#).unwrap();
    let v1_parsed = PlaybackSettings::parse(&v1_json).unwrap();
    assert!(v1_parsed.behavior.hotkey_pause.is_empty());
}

#[test]
fn sync_global_behavior_and_auto_switch_signature_work_consistently() {
    use litewall_core::settings::{
        auto_switch_signature, sync_global_behavior, BehaviorSettings,
    };
    let mut src = BehaviorSettings::default();
    src.fullscreen = "keep".into();
    src.hotkeys = false;
    src.hotkey_pause = "Ctrl+Shift+P".into();
    src.pause_apps = vec!["obs64.exe".into()];
    src.auto_switch_mode = "schedule".into();
    src.day_path = "D:/day.mp4".into();
    src.night_path = "D:/night.mp4".into();
    src.day_hour = 6;
    src.night_hour = 20;

    let mut dst = BehaviorSettings::default();
    dst.fullscreen = "release".into();
    sync_global_behavior(&mut dst, &src);
    assert_eq!(dst.fullscreen, "release"); // per-display gate stays independent
    assert!(!dst.hotkeys);
    assert_eq!(dst.hotkey_pause, "Ctrl+Shift+P");
    assert_eq!(dst.pause_apps, vec!["obs64.exe".to_string()]);
    assert_eq!(dst.auto_switch_mode, "schedule");
    assert_eq!(dst.day_hour, 6);
    assert_eq!(dst.night_hour, 20);

    let sig1 = (
        auto_switch_signature(&dst).0.to_string(),
        auto_switch_signature(&dst).5,
    );
    dst.hotkeys = true;
    dst.pause_apps.push("code.exe".into());
    let sig2 = (
        auto_switch_signature(&dst).0.to_string(),
        auto_switch_signature(&dst).5,
    );
    assert_eq!(sig1, sig2);
}

#[test]
fn single_monitor_primary_target_switches_repeatedly_even_without_primary_flag() {
    use litewall_core::config::{Config, OutputAssignment};
    use litewall_core::output_selection::{
        merge_assignment_resolved, resolve_outputs, resolve_target, PRIMARY_TARGET,
    };
    use litewall_core::output_topology::OutputMapping;

    let sole_unflagged = vec![OutputMapping {
        monitor: r"\\?\DISPLAY#SINGLE#0001".into(),
        stable_identity: "id-single-1".into(),
        primary: false,
        ..Default::default()
    }];
    assert_eq!(
        resolve_target(PRIMARY_TARGET, "", &sole_unflagged, true).map(|m| m.monitor.as_str()),
        Some(r"\\?\DISPLAY#SINGLE#0001")
    );
    assert!(resolve_target(PRIMARY_TARGET, "", &sole_unflagged, false).is_none());

    let mut cfg = Config::default();
    let targets = [
        (PRIMARY_TARGET, "C:/first.mp4"),
        (PRIMARY_TARGET, "C:/second.mp4"),
        (r"\\?\DISPLAY#SINGLE#0001", "C:/third.mp4"),
        (PRIMARY_TARGET, "C:/fourth.mp4"),
    ];
    for (target_key, step) in targets {
        let mut next = OutputAssignment {
            monitor: target_key.into(),
            path: step.into(),
            poster: format!("{step}.png"),
            fit: "fill".into(),
            ..Default::default()
        };
        if let Some(m) = resolve_target(&next.monitor, "", &sole_unflagged, true) {
            next.monitor = m.monitor.clone();
            next.identity = m.stable_identity.clone();
        }
        merge_assignment_resolved(&mut cfg.assignments, next, &sole_unflagged);
        assert_eq!(cfg.assignments.len(), 1);
        let res = resolve_outputs(&cfg, &sole_unflagged);
        assert_eq!(res.concrete.assignments.len(), 1);
        assert_eq!(res.concrete.assignments[0].path, step);
    }
}

#[test]
fn transition_duration_defaults_roundtrips_syncs_and_validates() {
    use litewall_core::settings::{
        sync_global_behavior, BehaviorSettings, DEFAULT_TRANSITION_MS, MAX_TRANSITION_MS,
    };

    let defaults = PlaybackSettings::default();
    assert_eq!(defaults.behavior.transition_ms, DEFAULT_TRANSITION_MS);
    assert_eq!(DEFAULT_TRANSITION_MS, 500);

    // Omitting transition_ms in legacy JSON falls back to DEFAULT_TRANSITION_MS.
    let legacy = Json::parse(r#"{"behavior":{"fullscreen":"pause"}}"#).unwrap();
    assert_eq!(
        PlaybackSettings::parse(&legacy).unwrap().behavior.transition_ms,
        DEFAULT_TRANSITION_MS
    );

    for ms in [0u32, 300, 500, 1000, MAX_TRANSITION_MS] {
        let mut s = PlaybackSettings::default();
        s.behavior.transition_ms = ms;
        let round = PlaybackSettings::parse(&s.json()).unwrap();
        assert_eq!(round.behavior.transition_ms, ms);
    }

    for bad in [
        r#"{"behavior":{"transition_ms":-1}}"#,
        r#"{"behavior":{"transition_ms":2001}}"#,
        r#"{"behavior":{"transition_ms":12.5}}"#,
        r#"{"behavior":{"transition_ms":"300"}}"#,
    ] {
        assert!(
            PlaybackSettings::parse(&Json::parse(bad).unwrap()).is_err(),
            "{bad}"
        );
    }

    let mut src = BehaviorSettings::default();
    src.transition_ms = 1000;
    let mut dst = BehaviorSettings::default();
    dst.transition_ms = 0;
    sync_global_behavior(&mut dst, &src);
    assert_eq!(dst.transition_ms, 1000);
}

#[test]
fn adaptive_mode_roundtrips_syncs_validates_and_scales_optimizer_by_tier() {
    use litewall_core::settings::{sync_global_behavior, BehaviorSettings};

    let defaults = PlaybackSettings::default();
    assert_eq!(defaults.behavior.adaptive_mode, "auto");
    assert_eq!(
        performance_preset("quality").unwrap().behavior.adaptive_mode,
        "quality"
    );
    assert_eq!(
        performance_preset("efficiency")
            .unwrap()
            .behavior
            .adaptive_mode,
        "eco"
    );
    assert_eq!(
        performance_preset("balanced")
            .unwrap()
            .behavior
            .adaptive_mode,
        "auto"
    );

    for mode in ["auto", "quality", "eco"] {
        let mut s = PlaybackSettings::default();
        s.behavior.adaptive_mode = mode.into();
        let parsed = PlaybackSettings::parse(&s.json()).unwrap();
        assert_eq!(parsed.behavior.adaptive_mode, mode);
    }
    assert!(PlaybackSettings::parse(
        &Json::parse(r#"{"behavior":{"adaptive_mode":"turbo"}}"#).unwrap()
    )
    .is_err());

    let mut src = BehaviorSettings::default();
    src.adaptive_mode = "eco".into();
    let mut dst = BehaviorSettings::default();
    sync_global_behavior(&mut dst, &src);
    assert_eq!(dst.adaptive_mode, "eco");

    // 16:9 4K60 source scaled by HardwareTier in efficient preset
    let modern = optimizer_target_for_tier(
        3840,
        2160,
        60,
        1,
        40_000_000,
        1920,
        1080,
        60.0,
        "efficient",
        "fill",
        HardwareTier::Modern,
    );
    let standard = optimizer_target_for_tier(
        3840,
        2160,
        60,
        1,
        40_000_000,
        1920,
        1080,
        60.0,
        "efficient",
        "fill",
        HardwareTier::Standard,
    );
    let legacy = optimizer_target_for_tier(
        3840,
        2160,
        60,
        1,
        40_000_000,
        1920,
        1080,
        60.0,
        "efficient",
        "fill",
        HardwareTier::Legacy,
    );
    assert_eq!((modern.width, modern.height), (1920, 1080));
    assert_eq!((standard.width, standard.height), (1600, 900));
    assert_eq!((legacy.width, legacy.height), (1280, 720));
    assert_eq!((legacy.numerator, legacy.denominator), (60, 3));
    assert!(legacy.bitrate < standard.bitrate && standard.bitrate < modern.bitrate);

    // 9:16 portrait 4K60 source keeps portrait orientation per tier
    let legacy_portrait = optimizer_target_for_tier(
        2160,
        3840,
        60,
        1,
        40_000_000,
        1080,
        1920,
        60.0,
        "efficient",
        "fill",
        HardwareTier::Legacy,
    );
    assert_eq!((legacy_portrait.width, legacy_portrait.height), (720, 1280));
}

#[test]
fn edid_panel_key_matches_hybrid_gpu_mux_switch_without_ambiguity() {
    assert_eq!(
        edid_panel_key(r"\\?\pci#ven_10de&dev_24a0:47185:5120:0"),
        Some("47185:5120")
    );
    assert_eq!(
        edid_panel_key(r"\\?\pci#ven_1002&dev_1681:47185:5120:0"),
        Some("47185:5120")
    );
    assert_eq!(edid_panel_key(r"\\?\pci#ven_10de:0:0:0"), None);
    assert_eq!(edid_panel_key(r"\\?\pci#ven_10de:47185:0:0"), None);

    let igpu = OutputMapping {
        monitor: r"\\?\display#tmx1400#igpu".into(),
        stable_identity: r"\\?\pci#ven_1002&dev_1681:47185:5120:0".into(),
        primary: true,
        supported: true,
        ..Default::default()
    };
    let mut cfg = Config::default();
    let mut old_dgpu = OutputAssignment::default();
    old_dgpu.monitor = r"\\?\display#tmx1400#dgpu".into();
    old_dgpu.identity = r"\\?\pci#ven_10de&dev_24a0:47185:5120:0".into();
    old_dgpu.path = "wall.mp4".into();
    let mut dup_igpu = OutputAssignment::default();
    dup_igpu.monitor = igpu.monitor.clone();
    dup_igpu.identity = igpu.stable_identity.clone();
    dup_igpu.path = "wall-new.mp4".into();
    cfg.assignments = vec![old_dgpu.clone(), dup_igpu];

    // Single matching EDID resolves the dGPU entry onto the active iGPU output and deduplicates.
    assert_eq!(
        resolve_target(
            &old_dgpu.monitor,
            &old_dgpu.identity,
            std::slice::from_ref(&igpu),
            false
        ),
        Some(&igpu)
    );
    assert!(heal_config_assignments(&mut cfg, std::slice::from_ref(&igpu)));
    assert_eq!(cfg.assignments.len(), 1);
    assert_eq!(cfg.assignments[0].path, "wall-new.mp4");

    // Two identical monitors sharing the same EDID must NOT cross-match.
    let second_same_edid = OutputMapping {
        monitor: r"\\?\display#tmx1400#second".into(),
        stable_identity: r"\\?\pci#ven_1002&dev_1681:47185:5120:1".into(),
        primary: false,
        supported: true,
        ..Default::default()
    };
    assert_eq!(
        resolve_target(
            &old_dgpu.monitor,
            &old_dgpu.identity,
            &[igpu.clone(), second_same_edid],
            false
        ),
        None
    );

    // Zero EDID never falls back across adapters.
    let zero_edid = OutputMapping {
        monitor: r"\\?\display#generic#1".into(),
        stable_identity: r"\\?\pci#ven_1002:0:0:0".into(),
        primary: true,
        supported: true,
        ..Default::default()
    };
    assert_eq!(
        resolve_target(
            r"\\?\display#generic#old",
            r"\\?\pci#ven_10de:0:0:0",
            &[zero_edid],
            false
        ),
        None
    );
}
