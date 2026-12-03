use litewall_core::admission::Admission;
use litewall_core::blocker::{playback_blocker, BlockerInput};
use litewall_core::coverage::*;
use litewall_core::policy::*;
use litewall_core::resource_gate::ResourceGate;
use litewall_core::session_gate::{session_locked, SessionGate, SessionObservation};
use litewall_core::startup_trace::{Stage, StartupTrace};
use litewall_core::Result;

#[test]
fn startup_trace_phases_are_monotonic_and_immutable() {
    let startup = StartupTrace::new();
    let initial = startup.json();
    assert_eq!(initial.str_field("phase"), Some("Starting"));
    assert!(!startup.presented());
    assert!(matches!(
        initial.get("first_successful_present_us"),
        Some(Json::Null)
    ));
    startup.mark(Stage::ConfigLoaded);
    startup.waiting_for_shell();
    assert_eq!(startup.json().str_field("phase"), Some("WaitingForShell"));
    startup.mark(Stage::Mapping);
    assert_eq!(startup.json().str_field("phase"), Some("MappingDisplay"));
    startup.mark(Stage::Host);
    assert_eq!(startup.json().str_field("phase"), Some("PreparingPlayback"));
    assert!(!startup.presented());
    startup.mark(Stage::Present);
    let first = startup.json();
    let stamp = first.num_field("first_successful_present_us").unwrap();
    startup.mark(Stage::Present);
    startup.waiting_for_shell();
    startup.mark(Stage::MediaFoundation);
    let later = startup.json();
    assert!(startup.presented());
    assert_eq!(later.str_field("phase"), Some("FirstPresent"));
    assert_eq!(later.num_field("first_successful_present_us"), Some(stamp));
    assert!(stamp >= first.num_field("host_ready_us").unwrap());
    let boot = first.get("boot_monotonic_us").unwrap();
    assert!(
        boot.num_field("first_successful_present_us").unwrap()
            >= boot.num_field("runtime_entry_us").unwrap()
    );
}

#[test]
fn independent_gates_clear_only_their_own_bit() {
    for mask in 0u32..1024 {
        let policy = Policy::new(mask);
        assert_eq!(policy.eligible(), mask == 0);
        for gate in [
            PAUSED,
            FULLSCREEN,
            DISPLAY_OFF,
            LOCKED,
            SUSPENDING,
            SAVER,
            REMOTE,
            INVALID_HOST,
            STOPPING,
            DESKTOP_COVERED,
        ] {
            let mut next = policy;
            next.set(gate, false);
            assert_eq!(next.eligible(), mask & !gate == 0);
        }
    }
}

#[test]
fn coverage_event_membership_and_coalescer() {
    let mut facts = EventFacts {
        witness: true,
        identity_known: true,
        visible: false,
        helper_lifetime: true,
        ..Default::default()
    };
    assert_eq!(event_action(facts), EventAction::Revoke);
    facts.witness = false;
    facts.anchor = true;
    assert_eq!(event_action(facts), EventAction::Revoke);
    let mut facts = EventFacts {
        accepted: true,
        identity_known: true,
        helper_lifetime: true,
        ..Default::default()
    };
    assert_eq!(event_action(facts), EventAction::Ignore);
    facts.identity_known = false;
    assert_eq!(event_action(facts), EventAction::Revoke);
    facts.identity_known = true;
    facts.visible = true;
    assert_eq!(event_action(facts), EventAction::Discover);
    facts.ordering = true;
    assert_eq!(event_action(facts), EventAction::Revoke);
    facts.ordering = false;
    facts.helper_lifetime = false;
    facts.visible = false;
    assert_eq!(event_action(facts), EventAction::Discover);

    let mut hints = Coalescer::default();
    hints.lease_changed(100);
    assert!(hints.dirty);
    assert!(hints.publish(
        hints.event_generation,
        hints.lease_generation,
        State::Covered,
        u64::MAX
    ));
    let epoch = hints.event_generation;
    hints.discover(200);
    let discovery = hints.discovery_generation;
    assert_eq!(hints.event_generation, epoch);
    assert_eq!(hints.state, State::Covered);
    assert!(hints.dirty);
    hints.discover(300);
    assert!(!hints.publish(epoch, hints.lease_generation, State::Covered, discovery));
    assert!(hints.publish(
        epoch,
        hints.lease_generation,
        State::Covered,
        hints.discovery_generation
    ));
    hints.invalidate(400, false);
    assert_ne!(hints.event_generation, epoch);
    assert_eq!(hints.state, State::Unknown);
}

#[test]
fn coverage_union_cases() {
    let target = Rect::new(-100, -50, 900, 950);
    struct Case {
        rectangles: Vec<Rect>,
        expected: u64,
    }
    let cases = vec![
        Case {
            rectangles: vec![],
            expected: 0,
        },
        Case {
            rectangles: vec![Rect::new(-100, -50, 400, 950)],
            expected: 500_000,
        },
        Case {
            rectangles: vec![
                Rect::new(-100, -50, 400, 950),
                Rect::new(400, -50, 900, 950),
            ],
            expected: 1_000_000,
        },
        Case {
            rectangles: vec![
                Rect::new(-100, -50, 500, 950),
                Rect::new(300, -50, 900, 950),
            ],
            expected: 1_000_000,
        },
        Case {
            rectangles: vec![
                Rect::new(-100, -50, 377, 950),
                Rect::new(377, -50, 900, 950),
            ],
            expected: 1_000_000,
        },
        Case {
            rectangles: vec![target, target, Rect::new(0, 0, 10, 10)],
            expected: 1_000_000,
        },
        Case {
            rectangles: vec![Rect::new(-200, -200, 1000, 1000)],
            expected: 1_000_000,
        },
        Case {
            rectangles: vec![Rect::new(0, 0, 50, 50)],
            expected: 2_500,
        },
        Case {
            rectangles: vec![Rect::new(1, 1, 1, 99)],
            expected: 0,
        },
        Case {
            rectangles: vec![Rect::new(900, 0, 1000, 100)],
            expected: 0,
        },
        Case {
            rectangles: vec![Rect::new(-100, -50, 899, 950)],
            expected: 999_000,
        },
        Case {
            rectangles: vec![
                Rect::new(-100, -50, 399, 950),
                Rect::new(400, -50, 900, 950),
            ],
            expected: 999_000,
        },
        Case {
            rectangles: vec![
                Rect::new(-100, -50, 200, 950),
                Rect::new(200, -50, 650, 950),
                Rect::new(650, -50, 900, 950),
            ],
            expected: 1_000_000,
        },
        Case {
            rectangles: vec![Rect::new(-100, -50, 900, 900)],
            expected: 950_000,
        },
    ];
    for case in cases {
        let result = classify(&case.rectangles, target, false, true);
        assert_eq!(result.covered_area, case.expected);
        assert_eq!(result.state == State::Covered, case.expected == 1_000_000);
    }
    assert_eq!(classify(&[], target, true, true).state, State::Unknown);
    assert_eq!(
        classify(&[target], target, true, true).state,
        State::Covered
    );
    assert_eq!(
        classify(&[target], target, false, false).state,
        State::Unknown
    );
    let excess = vec![target; RECTANGLE_LIMIT + 1];
    assert_eq!(classify(&excess, target, false, true).state, State::Unknown);
    let extreme = Rect::new(i32::MIN, i32::MIN, i32::MAX, i32::MAX);
    assert_eq!(
        classify(&[extreme], extreme, false, true).covered_area,
        18_446_744_065_119_617_025
    );

    let candidate = Candidate::ordinary();
    assert_eq!(filter(&candidate), Filter::Accept);
    for key in 0..7 {
        let mut candidate = Candidate::ordinary();
        match key {
            0 => candidate.own = true,
            1 => candidate.shell = true,
            2 => candidate.iconic = true,
            3 => candidate.cloaked = true,
            4 => candidate.off_output = true,
            5 => candidate.root = false,
            _ => candidate.visible = false,
        }
        assert_eq!(filter(&candidate), Filter::Ignore);
    }
    let mut candidate = Candidate::ordinary();
    candidate.uncertain_opacity = true;
    assert_eq!(filter(&candidate), Filter::Uncertain);
    let mut candidate = Candidate::ordinary();
    candidate.uncertain_shape = true;
    assert_eq!(filter(&candidate), Filter::Uncertain);
    let mut candidate = Candidate::ordinary();
    candidate.metadata_valid = false;
    assert_eq!(filter(&candidate), Filter::Uncertain);

    let mut coalescer = Coalescer::default();
    coalescer.lease_changed(0);
    assert!(coalescer.due(0));
    assert!(coalescer.publish(
        coalescer.event_generation,
        coalescer.lease_generation,
        State::Covered,
        u64::MAX
    ));
    assert!(!coalescer.dirty && coalescer.deadline == i64::MAX);
    coalescer.invalidate(100, false);
    let deadline = coalescer.deadline;
    for index in 0..10_000 {
        coalescer.invalidate(101 + index, false);
    }
    assert_eq!(coalescer.deadline, deadline);
    assert_eq!(coalescer.state, State::Unknown);
    assert!(!coalescer.due(50_099) && coalescer.due(50_100));
    let event = coalescer.event_generation;
    let lease = coalescer.lease_generation;
    coalescer.lease_changed(11_000);
    assert!(!coalescer.publish(event, lease, State::Covered, u64::MAX));
    let event = coalescer.event_generation;
    let lease = coalescer.lease_generation;
    coalescer.invalidate(12_000, true);
    assert!(!coalescer.publish(event, lease, State::Covered, u64::MAX));
    assert!(coalescer.due(12_000));
    coalescer.cancel();
    assert!(!coalescer.dirty && coalescer.state == State::Unknown);
}

#[test]
fn sufficient_witnesses_are_deterministic() {
    let target = Rect::new(0, 0, 100, 100);
    for layout in [
        vec![target],
        vec![Rect::new(0, 0, 50, 100), Rect::new(50, 0, 100, 100)],
        vec![
            Rect::new(0, 0, 33, 100),
            Rect::new(33, 0, 66, 100),
            Rect::new(66, 0, 100, 100),
        ],
        vec![
            Rect::new(0, 0, 50, 50),
            Rect::new(50, 0, 100, 50),
            Rect::new(0, 50, 50, 100),
            Rect::new(50, 50, 100, 100),
        ],
    ] {
        assert_eq!(sufficient(&layout, target).len(), layout.len());
    }
    let overlap = vec![
        Rect::new(0, 0, 60, 100),
        Rect::new(40, 0, 100, 100),
        Rect::new(1, 1, 2, 2),
        Rect::new(0, 0, 60, 100),
    ];
    let selected = sufficient(&overlap, target);
    assert_eq!(selected, vec![0, 1]);
    assert!(sufficient(&overlap[..1], target).is_empty());

    let token = Token {
        output: 1,
        shell: 2,
        host: 3,
        session: 4,
        event: 5,
        output_id: 0,
        topology: 0,
    };
    let mut certificate = Certificate::default();
    assert!(certificate.issue(token, token, 100, 101, 1, true));
    assert!(!certificate.due(100 + CERTIFICATE_AGE_US - 1) && certificate.due(100 + CERTIFICATE_AGE_US));
    certificate.revoke();
    assert!(!certificate.positive && certificate.expires_at == i64::MAX);
    let issue2 = 100 + CERTIFICATE_AGE_US;
    assert!(certificate.issue(token, token, issue2, issue2 + 200, 1, true));
    assert_eq!(certificate.expires_at, issue2 + CERTIFICATE_AGE_US);
    assert!(!certificate.issue(token, token, 100, issue2, 1, true));
    for member in 0..5 {
        let mut changed = token;
        match member {
            0 => changed.output += 1,
            1 => changed.shell += 1,
            2 => changed.host += 1,
            3 => changed.session += 1,
            _ => changed.event += 1,
        }
        let mut check = Certificate::default();
        assert!(!check.issue(token, changed, 100, 101, 1, true));
    }
    for count in [0usize, RECTANGLE_LIMIT + 1] {
        let mut check = Certificate::default();
        assert!(!check.issue(token, token, 100, 101, count, true));
    }
    let mut check = Certificate::default();
    assert!(!check.issue(token, token, 100, 101, 1, false));
    assert!(!check.issue(token, token, -1, 1, 1, true));
    assert!(!check.issue(token, token, 100, 99, 1, true));
    assert!(check.issue(token, token, 100, 101, 1, true));
    let serial = check.serial;
    check.revoke();
    assert_ne!(check.serial, serial);
    assert!(!check.due(i64::MAX));
    assert_eq!(check.expires_at, i64::MAX);
}

#[test]
fn admission_renewal_and_expiry_preserve_independent_bits() {
    let token = Token {
        output: 1,
        shell: 2,
        host: 3,
        session: 4,
        event: 5,
        output_id: 0,
        topology: 0,
    };
    let mut certificate = Certificate::default();
    assert!(certificate.issue(token, token, 100, 101, 1, true));
    let admission = Admission::new(PAUSED | FULLSCREEN | DESKTOP_COVERED, certificate);
    let before = admission.read(false, None);
    admission.acknowledge(before.clone());
    assert!(admission.current_ack(Some(200)));
    let exp1 = 100 + CERTIFICATE_AGE_US;
    let renew_at = exp1 - 12_900;
    let renew_obs = renew_at - 100;
    let exp2 = renew_obs + CERTIFICATE_AGE_US;
    assert!(admission.renew(&certificate, renew_obs, token, Some(renew_at), None));
    let renewed = admission.read(false, None);
    assert_eq!(renewed.lease.serial, certificate.serial);
    assert_eq!(renewed.lease.expires_at, exp2);
    assert_eq!(renewed.gates, before.gates);
    assert!(!admission.current_ack(Some(renew_at)));
    assert!(admission.read(true, Some(exp1)).lease.positive);
    assert!(!admission.renew(&certificate, renew_obs, token, Some(renew_at), None));
    assert_eq!(
        admission.read(true, Some(exp2)).gates,
        PAUSED | FULLSCREEN
    );
    assert!(!admission.renew(&renewed.lease, exp2 - 10, token, Some(exp2 + 1), None));
    let mut replacement = certificate;
    assert!(replacement.issue(token, token, exp2 + 100, exp2 + 101, 1, true));
    assert!(admission.issue(&replacement, Some(exp2 + 101)));
    admission.acknowledge(before.clone());
    assert!(!admission.current_ack(Some(exp2 + 102)));
    assert!(!admission.acknowledged(admission.read(false, None).revision));
    let capture = admission.read(false, None).lease;
    admission.mask(PAUSED | FULLSCREEN, Some(exp2 + 103));
    assert!(!admission.renew(&capture, exp2 + 104, token, Some(exp2 + 105), None));
    for member in 0..5 {
        let domain = Admission::new(DESKTOP_COVERED, certificate);
        let mut changed = token;
        match member {
            0 => changed.output += 1,
            1 => changed.shell += 1,
            2 => changed.host += 1,
            3 => changed.session += 1,
            _ => changed.event += 1,
        }
        assert!(!domain.renew(&certificate, renew_obs, changed, Some(renew_at), None));
    }
    let stall = Admission::new(DESKTOP_COVERED, certificate);
    assert_eq!(stall.read(true, Some(exp1)).effective(exp1), 0);
    let expiry = stall.snapshot().last_expiry;
    assert_eq!(expiry.serial, certificate.serial);
    assert_eq!(expiry.deadline, exp1);
    assert_eq!(expiry.at, exp1);
    assert_eq!(expiry.gates, 0);
    assert!(!stall.renew(&certificate, renew_obs, token, Some(exp1 + 1), None));
    let timed = Admission::new(DESKTOP_COVERED, certificate);
    let mut timing = litewall_core::admission::RenewalTiming::default();
    assert!(timed.renew(
        &certificate,
        renew_obs,
        token,
        Some(renew_at),
        Some(&mut timing)
    ));
    assert_eq!(timing.entered, renew_at);
    assert_eq!(timing.locked, renew_at);
    assert_eq!(timing.decision, renew_at);
    assert_eq!(timing.revision, timed.read(false, None).revision);
    let timed_lease = timed.read(false, None).lease;
    assert!(!timed.renew(
        &timed_lease,
        exp2 - 10,
        token,
        Some(exp2),
        Some(&mut timing)
    ));
    assert_eq!(timing.decision, exp2);
    assert!(!timed.read(false, None).lease.positive);
    let old_result = Admission::new(DESKTOP_COVERED, certificate);
    assert!(!old_result.renew(&certificate, 0, token, Some(renew_at), None));
    assert!(!old_result.renew(&certificate, renew_obs, token, Some(renew_obs - 1), None));
    for mask in 0u32..512 {
        let independent = Admission::new(mask | DESKTOP_COVERED, certificate);
        independent.mask(mask | DESKTOP_COVERED, Some(200));
        assert!(independent.renew(&certificate, renew_obs, token, Some(renew_at), None));
        assert_eq!(independent.read(true, Some(exp2)).gates, mask);
    }
}

#[test]
fn session_and_resource_gates_are_event_driven() {
    let stale = SessionObservation {
        info_valid: true,
        active: true,
        flags_unlock: false,
        desktop_accessible: true,
        lock_screen_foreground: false,
    };
    assert!(!session_locked(&stale));
    assert!(session_locked(&SessionObservation {
        info_valid: true,
        active: true,
        flags_unlock: false,
        desktop_accessible: true,
        lock_screen_foreground: true,
    }));
    assert!(!session_locked(&SessionObservation {
        info_valid: true,
        active: true,
        flags_unlock: true,
        desktop_accessible: true,
        lock_screen_foreground: true,
    }));
    assert!(session_locked(&SessionObservation {
        info_valid: false,
        active: false,
        flags_unlock: false,
        desktop_accessible: true,
        lock_screen_foreground: true,
    }));
    let mut gate = SessionGate::default();
    let t = 1_000_000;
    assert!(
        gate.observe(
            &SessionObservation {
                info_valid: true,
                active: true,
                flags_unlock: false,
                desktop_accessible: false,
                lock_screen_foreground: false,
            },
            t
        ) && gate.locked()
    );
    assert!(!gate.due(t + 100_000) && gate.due(t + 250_000));
    assert!(
        gate.observe(
            &SessionObservation {
                info_valid: true,
                active: true,
                flags_unlock: false,
                desktop_accessible: true,
                lock_screen_foreground: false,
            },
            t + 300_000
        ) && !gate.locked()
    );
    assert!(!gate.due(t + 10_000_000));
    assert!(!session_locked(&SessionObservation {
        info_valid: true,
        active: true,
        flags_unlock: true,
        desktop_accessible: false,
        lock_screen_foreground: false,
    }));
    assert!(session_locked(&SessionObservation {
        info_valid: true,
        active: false,
        flags_unlock: true,
        desktop_accessible: true,
        lock_screen_foreground: false,
    }));
    assert!(
        !session_locked(&SessionObservation {
            info_valid: false,
            active: false,
            flags_unlock: false,
            desktop_accessible: true,
            lock_screen_foreground: false,
        }) && session_locked(&SessionObservation {
            info_valid: false,
            active: false,
            flags_unlock: false,
            desktop_accessible: false,
            lock_screen_foreground: false,
        })
    );

    let mut gate = ResourceGate::default();
    assert!(gate.observe(true, true, 0, false) && gate.active());
    assert!(!gate.observe(true, true, 1_000_000, false) && gate.active());
    assert!(!gate.observe(true, false, 2_000_000, false) && gate.active());
    assert!(!gate.observe(true, true, 3_000_000, false) && gate.active());
    assert!(gate.due(4_000_000));
    assert!(gate.observe(true, false, ResourceGate::DWELL_US + 3_000_001, false) && !gate.active());
    assert!(!gate.due(100_000_000));
    let mut forced = ResourceGate::default();
    assert!(forced.observe(true, true, 0, false));
    assert!(forced.observe(true, false, 1_000, true) && !forced.active());
    let mut genuine = ResourceGate::default();
    assert!(genuine.observe(true, true, 0, false));
    assert!(!genuine.observe(true, true, 1_000, true) && genuine.active());
    let mut unknown = ResourceGate::default();
    assert!(unknown.observe(false, false, 0, false));
    assert!(unknown.active());
    assert!(!unknown.observe(false, false, 50_000_000, true) && unknown.active());

    let mut blocker = BlockerInput {
        dynamic: true,
        ..Default::default()
    };
    assert!(playback_blocker(&blocker).code.is_empty());
    blocker.gates = LOCKED;
    assert_eq!(playback_blocker(&blocker).code, "session-locked");
    blocker.gates = RESOURCE_PRESSURE | LOCKED;
    assert_eq!(playback_blocker(&blocker).code, "low-memory");
    blocker.gates = PAUSED;
    assert_eq!(playback_blocker(&blocker).code, "paused");
    blocker.gates = FULLSCREEN;
    assert_eq!(playback_blocker(&blocker).code, "fullscreen");
    blocker.gates = DESKTOP_COVERED;
    assert_eq!(playback_blocker(&blocker).code, "covered");
    blocker.gates = SAVER;
    assert_eq!(playback_blocker(&blocker).code, "power");
    blocker.gates = DISPLAY_OFF;
    assert_eq!(playback_blocker(&blocker).code, "system");
    assert!(!playback_blocker(&blocker).text.is_empty());
    assert_eq!(
        playback_blocker(&BlockerInput {
            unresolved_display: true,
            ..Default::default()
        })
        .code,
        "display-unresolved"
    );
    let static_blob = playback_blocker(&BlockerInput {
        failure: "graphics budget exceeded".into(),
        ..Default::default()
    });
    assert_eq!(static_blob.code, "static-fallback");
    assert!(static_blob.text.contains("graphics budget exceeded"));
    assert_eq!(
        playback_blocker(&BlockerInput {
            waiting_desktop: true,
            ..Default::default()
        })
        .code,
        "waiting-desktop"
    );
}

use litewall_core::Json;

#[test]
fn timeline_source_and_wall_clocks() {
    let throws = |result: Result<()>| result.is_err();
    for origin in [0i64, 666_666, -666_666] {
        let mut timeline = Timeline::new();
        timeline.observe(origin, 333_333).unwrap();
        assert_eq!(timeline.deadline(origin, 10_000_000).unwrap(), 10_000_000);
        timeline.observe(origin + 333_333, 333_333).unwrap();
        assert_eq!(
            timeline.deadline(origin + 333_333, 10_000_001).unwrap(),
            10_333_333
        );
        for iteration in 0..200 {
            let boundary =
                timeline.wall_epoch + timeline.end_relative - timeline.active_relative_anchor;
            timeline.loop_().unwrap();
            let next_origin = origin + iteration * 7;
            timeline.observe(next_origin, 333_333).unwrap();
            assert_eq!(
                timeline.deadline(next_origin, boundary - 1).unwrap(),
                boundary
            );
            assert_eq!(timeline.source_origin_pts, next_origin);
            timeline.observe(next_origin + 333_333, 333_333).unwrap();
            assert_eq!(
                timeline.deadline(next_origin + 333_333, boundary).unwrap(),
                boundary + 333_333
            );
        }
    }
    for origin in [666_666i64, 333_333] {
        let period = if origin == 666_666 { 333_333 } else { 166_666 };
        let mut timeline = Timeline::new();
        let mut last_due = 0;
        for iteration in 0..20 {
            for frame in 0..120 {
                let pts = origin + frame * period;
                timeline.observe(pts, period).unwrap();
                let due = timeline.deadline(pts, 1_000_000_000).unwrap();
                if iteration != 0 && frame == 0 {
                    assert_eq!(due - last_due, period);
                }
                last_due = due;
            }
            timeline.loop_().unwrap();
        }
    }
    for pause_frame in [0i64, 1, 2] {
        let mut timeline = Timeline::new();
        for frame in 0..3i64 {
            timeline.observe(700 + frame * 100, 100).unwrap();
            let _ = timeline.deadline(700 + frame * 100, 1000);
            if frame == pause_frame {
                timeline.resume();
                assert_eq!(timeline.deadline(700 + frame * 100, 9000).unwrap(), 9000);
                assert_eq!(timeline.source_origin_pts, 700);
                assert_eq!(timeline.active_relative_anchor, frame * 100);
                timeline.resume();
                assert_eq!(
                    timeline.deadline(700 + frame * 100, 10_000).unwrap(),
                    10_000
                );
            }
        }
        let boundary = timeline.wall_epoch + 300 - timeline.active_relative_anchor;
        timeline.loop_().unwrap();
        timeline.observe(-70, 100).unwrap();
        assert_eq!(timeline.deadline(-70, boundary - 1).unwrap(), boundary);
    }
    let mut stalled = Timeline::new();
    stalled.observe(33, 10).unwrap();
    let _ = stalled.deadline(33, 100);
    stalled.loop_().unwrap();
    stalled.observe(80, 10).unwrap();
    assert_eq!(stalled.deadline(80, 1000).unwrap(), 1000);
    assert_eq!(stalled.underruns, 1);
    stalled.observe(90, 10).unwrap();
    assert_eq!(stalled.deadline(90, 1000).unwrap(), 1010);
    let mut dropped = Timeline::new();
    dropped.observe(5, 10).unwrap();
    let _ = dropped.deadline(5, 100);
    dropped.observe(15, 10).unwrap();
    dropped.observe(25, 10).unwrap();
    dropped.loop_().unwrap();
    dropped.observe(500, 10).unwrap();
    assert_eq!(dropped.deadline(500, 100).unwrap(), 130);
    let mut invalid = Timeline::new();
    assert!(throws(invalid.loop_()));
    assert!(invalid.deadline(0, 1).is_err());
    for duration in [0i64, -1] {
        assert!(invalid.observe(0, duration).is_err());
    }
    invalid.observe(50, 10).unwrap();
    let _ = invalid.deadline(50, 100);
    assert!(invalid.observe(40, 10).is_err());
    assert!(invalid.observe(50, 10).is_err());
    assert!(invalid.deadline(50, -1).is_err());
    let mut overflow = Timeline::new();
    overflow.observe(i64::MIN, 1).unwrap();
    assert!(overflow.observe(i64::MAX, 1).is_err());
    let mut wall_overflow = Timeline::new();
    wall_overflow.observe(0, 2).unwrap();
    let _ = wall_overflow.deadline(0, i64::MAX - 1);
    assert!(wall_overflow.loop_().is_err());
    let mut endpoint = Timeline::new();
    endpoint.observe(0, 1).unwrap();
    assert!(endpoint.observe(i64::MAX, 1).is_err());

    let mut seek_token = Generations::new();
    let mut seek_demand = Demand::default();
    seek_demand.token = seek_token;
    seek_demand.due = Some(1);
    for seek in 0..50i64 {
        seek_token.media_changed();
        let mut timeline = Timeline::new();
        timeline.observe(800 + seek, 100).unwrap();
        assert_eq!(timeline.deadline(800 + seek, 1000).unwrap(), 1000);
        assert!(!seek_demand.ready(&Policy::new(0), &seek_token, 1000, true));
        seek_demand.token = seek_token;
    }
}

#[test]
fn timeline_rate_and_variable_cadence() {
    for speed in [
        50, 100, 250, 500, 750, 1000, 1230, 1250, 1500, 2000, 3000, 4000,
    ] {
        for origin in [-33i64, 0, 666_666] {
            let mut timeline = Timeline::new();
            timeline.rate(speed, None).unwrap();
            timeline.observe(origin, 1_000_000).unwrap();
            let start = timeline.deadline(origin, 10_000_000).unwrap();
            timeline.observe(origin + 1_000_000, 1_000_000).unwrap();
            let next = timeline.deadline(origin + 1_000_000, 10_000_000).unwrap();
            assert_eq!(next - start, 1_000_000_000i64 / i64::from(speed));
            timeline.loop_().unwrap();
            timeline.observe(origin + 77, 1_000_000).unwrap();
            let seam = timeline.deadline(origin + 77, next).unwrap();
            assert!((seam - (next + 1_000_000_000i64 / i64::from(speed))).abs() <= 1);
            timeline.resume();
            assert_eq!(
                timeline.deadline(origin + 77, 50_000_000).unwrap(),
                50_000_000
            );
            assert_eq!(timeline.source_origin_pts, origin + 77);
            let changed = if speed == 500 { 2000 } else { 500 };
            timeline.rate(changed, None).unwrap();
            assert_eq!(
                timeline.deadline(origin + 77, 60_000_000).unwrap(),
                60_000_000
            );
            timeline.observe(origin + 1_000_077, 1_000_000).unwrap();
            assert_eq!(
                timeline.deadline(origin + 1_000_077, 60_000_000).unwrap(),
                60_000_000 + 1_000_000_000i64 / i64::from(changed)
            );
        }
    }
    let mut live = Timeline::new();
    live.observe(-100, 100).unwrap();
    let _ = live.deadline(-100, 1000);
    live.observe(0, 100).unwrap();
    live.rate(500, Some(1050)).unwrap();
    assert_eq!(live.deadline(0, 1050).unwrap(), 1150);
    assert_eq!(live.source_origin_pts, -100);
    live.observe(100, 100).unwrap();
    assert_eq!(live.deadline(100, 1050).unwrap(), 1350);

    let mut future = Timeline::new();
    future.observe(0, 100).unwrap();
    let _ = future.deadline(0, 1000);
    future.loop_().unwrap();
    future.observe(50, 100).unwrap();
    assert_eq!(future.deadline(50, 1050).unwrap(), 1100);
    future.rate(500, Some(1050)).unwrap();
    assert_eq!(future.deadline(50, 1050).unwrap(), 1150);

    let mut variable = Timeline::new();
    variable.observe(-200, 100).unwrap();
    assert_eq!(variable.deadline(-200, 1000).unwrap(), 1000);
    variable.observe(-100, 250).unwrap();
    assert_eq!(variable.deadline(-100, 1001).unwrap(), 1100);
    variable.observe(150, 50).unwrap();
    assert_eq!(variable.deadline(150, 1100).unwrap(), 1350);
    variable.loop_().unwrap();
    variable.observe(5000, 200).unwrap();
    assert_eq!(variable.deadline(5000, 1360).unwrap(), 1400);
    variable.resume();
    variable.observe(5200, 40).unwrap();
    assert_eq!(variable.deadline(5200, 2000).unwrap(), 2000);
    assert_eq!(variable.source_origin_pts, 5000);
}

#[test]
fn demand_requires_due_content_and_current_generations() {
    let mut current = Generations::new();
    let old = current;
    current.host_lost();
    assert_ne!(current, old);
    assert_eq!(current.shell, 2);
    assert_eq!(current.host, 2);
    assert_eq!(current.graphics, 2);
    assert_eq!(current.media, 2);
    let device = current;
    current.device_lost();
    assert_eq!(current.shell, device.shell);
    assert_eq!(current.host, device.host);
    assert_ne!(current.graphics, device.graphics);
    assert_ne!(current.media, device.media);
    let mut demand = Demand {
        token: current,
        due: None,
    };
    let mut policy = Policy::new(0);
    for now in 0..1000 {
        assert!(!demand.ready(&policy, &current, now, true));
    }
    demand.due = Some(100);
    assert!(!demand.ready(&policy, &current, 99, true));
    assert!(!demand.ready(&policy, &current, 100, false));
    assert!(demand.ready(&policy, &current, 100, true));
    policy.set(PAUSED, true);
    assert!(!demand.ready(&policy, &current, 100, true));
    policy.set(PAUSED, false);
    assert!(!demand.ready(&policy, &device, 100, true));
    demand.cancel();
    assert!(demand.due.is_none());
    let mut budget = RecoveryBudget::default();
    assert!(budget.take() && !budget.take() && !budget.take());
}

#[test]
fn policy_gates_preserve_coverage() {
    let token = Token {
        output: 1,
        shell: 1,
        host: 1,
        session: 1,
        event: 1,
        output_id: 1,
        topology: 1,
    };
    let mut cert = Certificate::default();
    assert!(cert.issue(token, token, 100, 101, 1, true));
    let admission = Admission::new(0, Certificate::default());
    assert!(admission.issue(&cert, Some(102)));
    let rec = admission.set_policy_gates(PAUSED | FULLSCREEN, Some(103));
    assert_eq!(rec.gates & DESKTOP_COVERED, DESKTOP_COVERED);
    assert!(rec.lease.positive);
    let cleared = admission.set_policy_gates(0, Some(104));
    assert_eq!(cleared.gates, DESKTOP_COVERED);
    let revoked = admission.revoke_coverage(Some(105));
    assert_eq!(revoked.gates, 0);
    assert!(!revoked.lease.positive);
}
