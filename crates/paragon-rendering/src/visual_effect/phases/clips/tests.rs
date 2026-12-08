use super::*;

/// An instant effect's duration type.
const INSTANT: i32 = DURATION_INSTANT;
/// A lasting duration type that is neither instant nor temporary (permanent, 3).
const PERMANENT: i32 = 3;

/// The lengths of a tree's clips, in the order cast, impact, duration, cessation.
fn impact_only(seconds: [f32; CLIP_PHASES]) -> bool {
    ClipLengths::new(seconds).impact_only()
}

/// The fit of a duration given, and answered, in seconds that are whole milliseconds.
fn fitted_duration(seconds: [f32; CLIP_PHASES], duration_type: i32, duration: f32) -> Option<(i32, f32)> {
    ClipLengths::new(seconds)
        .fitted_duration(duration_type, (duration * 1000.0) as i32)
        .map(|(kind, ms)| (kind, ms as f32 / 1000.0))
}

/// When a visual effect's duration is fitted to its visual, the engine shall work in whole milliseconds, each
/// clip's length cut to a millisecond before the clips are added or taken off the effect's own whole milliseconds.
/// [EffectsManager::FitDurationToVisual 0x0079FA70; CCObject::AnimationLength 0x00694E50]
#[test]
fn a_fitted_duration_is_whole_milliseconds_clip_by_clip() {
    let clips = ClipLengths::new([0.0, 1.2345, 0.5678, 0.2509]);
    assert_eq!(
        clips.fitted_duration(INSTANT, 0),
        Some((DURATION_TEMPORARY, 1234 + 567))
    );
    assert_eq!(
        clips.fitted_duration(DURATION_TEMPORARY, 4999),
        Some((DURATION_TEMPORARY, 4999 - 250))
    );
}

/// `GetStopMode` (0x007E9AD0), case by case: an impact of 1 ms or more and no duration of one is stop mode 1;
/// lengths are whole milliseconds, truncated (`GetLengthMs` 0x00A38ED0), and a negative one (`MISSING_NODE_MS`) is
/// no clip (the signed tests at 0x007E9ADD and 0x007E9AED). The cast and cessation are not asked.
#[test]
fn the_stop_mode_is_an_impact_without_a_duration() {
    let missing = paragon_math::time::MISSING_NODE_MS as f32 / 1000.0;
    let cases: &[(&str, [f32; CLIP_PHASES], bool)] = &[
        ("an impact alone", [0.0, 1.0, 0.0, 0.0], true),
        ("the cast and cessation not asked", [2.0, 0.5, 0.0, 3.0], true),
        ("a single millisecond of impact", [0.0, 0.001, 0.0, 0.0], true),
        ("a duration", [0.0, 1.0, 2.0, 0.0], false),
        ("a duration alone", [0.0, 0.0, 2.0, 0.0], false),
        ("a single millisecond of duration", [0.0, 1.0, 0.001, 0.0], false),
        ("neither", [0.0; CLIP_PHASES], false),
        ("a cast and cessation alone", [1.0, 0.0, 0.0, 1.0], false),
        ("a duration under 1 ms is none", [0.0, 1.0, 0.0009, 0.0], true),
        ("an impact under 1 ms is none", [0.0, 0.0009, 0.0, 0.0], false),
        ("a missing duration", [0.0, 1.0, missing, 0.0], true),
        ("a missing impact", [0.0, missing, 0.0, 0.0], false),
        ("both missing", [0.0, missing, missing, 0.0], false),
    ];
    for &(case, seconds, only) in cases {
        assert_eq!(impact_only(seconds), only, "{case}");
    }
}

/// `FitDurationToVisual` (0x0079FA70), case by case: the duration type and duration an effect leaves with, from its
/// clips (cast, impact, duration, cessation), its type and its duration.
#[test]
fn a_visuals_clips_fit_the_effects_duration() {
    let temporary = |seconds: f32| Some((DURATION_TEMPORARY, seconds));
    let cases: &[(&str, [f32; CLIP_PHASES], i32, f32, Option<(i32, f32)>)] = &[
        // `JNZ 0x0079fc05` at 0x0079FACD.
        (
            "an impact-only instant effect is left",
            [0.0, 1.0, 0.0, 0.5],
            INSTANT,
            4.0,
            None,
        ),
        (
            "a cast and impact instant one is left",
            [2.0, 1.5, 0.0, 0.0],
            INSTANT,
            0.0,
            None,
        ),
        // +0x28 = 2 at 0x0079FBCB, +0x2C at 0x0079FBD2: the cast, cessation and old duration not counted.
        (
            "an instant one lasts its impact and duration",
            [4.0, 1.0, 2.0, 8.0],
            INSTANT,
            16.0,
            temporary(3.0),
        ),
        (
            "a duration clip without an impact",
            [0.0, 0.0, 2.5, 0.0],
            INSTANT,
            0.0,
            temporary(2.5),
        ),
        // `JZ 0x0079fc05` at 0x0079FADC.
        (
            "a lasting one with a duration is left",
            [0.0, 1.0, 2.0, 0.5],
            PERMANENT,
            0.0,
            None,
        ),
        (
            "a lasting one with a duration alone is left",
            [0.0, 0.0, 2.0, 0.0],
            PERMANENT,
            7.0,
            None,
        ),
        // 0x0079FBC0..0x0079FBD2.
        (
            "a lasting impact-only one is made temporary",
            [0.0, 1.5, 0.0, 0.5],
            PERMANENT,
            0.0,
            temporary(1.5),
        ),
        // 0x0079FBA0, never below 0 (0x0079FBA7..0x0079FBB1), not capped at its clips.
        (
            "a temporary one ends its cessation early",
            [0.0, 1.0, 2.0, 0.5],
            DURATION_TEMPORARY,
            10.0,
            temporary(9.5),
        ),
        (
            "not below 0",
            [0.0, 1.0, 2.0, 0.5],
            DURATION_TEMPORARY,
            0.25,
            temporary(0.0),
        ),
        (
            "exactly 0",
            [0.0, 1.0, 2.0, 0.5],
            DURATION_TEMPORARY,
            0.5,
            temporary(0.0),
        ),
        // `CMP EBX,EDI; JL` at 0x0079FB68, `JNS` at 0x0079FB70.
        (
            "an impact-only temporary one is capped at its clips",
            [0.0, 1.0, 0.0, 0.25],
            DURATION_TEMPORARY,
            10.0,
            temporary(0.75),
        ),
        (
            "shorter than its clips: its own",
            [0.0, 1.0, 0.0, 0.25],
            DURATION_TEMPORARY,
            0.5,
            temporary(0.25),
        ),
        (
            "a cessation past its clips",
            [0.0, 1.0, 0.0, 2.0],
            DURATION_TEMPORARY,
            10.0,
            temporary(0.0),
        ),
        // `TEST EAX,EAX; JGE` at 0x0079FAFE, 0x0079FB20, 0x0079FB4B.
        (
            "a negative impact counts as none",
            [0.0, -1.0, 2.0, 0.0],
            INSTANT,
            0.0,
            temporary(2.0),
        ),
        (
            "a negative cessation counts as none",
            [0.0, 1.0, 2.0, -0.5],
            DURATION_TEMPORARY,
            10.0,
            temporary(10.0),
        ),
    ];
    for &(case, seconds, duration_type, duration, fitted) in cases {
        assert_eq!(fitted_duration(seconds, duration_type, duration), fitted, "{case}");
    }
}
