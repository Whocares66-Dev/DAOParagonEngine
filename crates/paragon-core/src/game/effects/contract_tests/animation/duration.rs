//! How applying an animated effect fits its duration to the clip.

use super::*;

fn knockdown_rows() -> Fixture {
    Fixture::default()
        .tables(TableRows::default().with(&KNOCKDOWN_ROWS))
        .clips(knockdown_clips())
}

/// One case of an instant apply: the appearance, the type, the script's seconds, and the duration type and duration
/// (whole ms) it is listed with, within the tolerance (the clip's seconds truncated to whole milliseconds may lose
/// one).
struct InstantCase {
    case: &'static str,
    appearance: i32,
    kind: i32,
    seconds: f32,
    duration_type: i32,
    ms: i32,
    tolerance: i32,
}

/// When an instant effect whose animation ranks above 0 is applied to a creature, the effects manager shall immediately
/// make it temporary for its clip's length in the creature's tree. [ApplyEffect
/// 0x007A0E30, 0x007A11DC to 0x007A1225; CCObject::AnimationLength 0x00694E50]
#[test]
fn an_instant_animated_effect_becomes_temporary_for_its_clip() {
    let rows = knockdown_rows();
    #[rustfmt::skip]
    let cases = [
        InstantCase { case: "the knockdown in appearance 27's tree", appearance: 27, kind: KNOCKDOWN, seconds: 5.0, duration_type: DURATION_TEMPORARY, ms: 1167, tolerance: 1 },
        InstantCase { case: "the knockdown in any other tree", appearance: 0, kind: KNOCKDOWN, seconds: 0.0, duration_type: DURATION_TEMPORARY, ms: 1367, tolerance: 1 },
        InstantCase { case: "an effect with no animation stays instant", appearance: 0, kind: TYPE_DAMAGE, seconds: 0.0, duration_type: DURATION_INSTANT, ms: 0, tolerance: 0 },
    ];
    for InstantCase {
        case,
        appearance,
        kind,
        seconds,
        duration_type,
        ms,
        tolerance,
    } in cases
    {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        w.model_state_mut(c).unwrap().appearance = appearance;
        apply_by(&mut w, Some(&rows), c, c, kind, DURATION_INSTANT, seconds);
        let e = &list_of(&w, c)[0];
        assert_eq!(e.duration_type, duration_type, "{case}");
        assert!((e.duration_ms - ms).abs() <= tolerance, "{case}: {}", e.duration_ms);
    }
    // The paralysis' handler answers the apply before its clip step (the `JMP` to 0x007A12C0 after 0x007A0F18).
    let mut e = held(TYPE_PARALYZE, DURATION_INSTANT, 0, 0, FIRST_ID);
    e.animation = 148;
    let (w, c) = held_paralysis(e);
    let listed = &list_of(&w, c)[0];
    assert_eq!(
        (listed.duration_type, listed.duration_ms),
        (DURATION_INSTANT, 0),
        "a paralysis stays instant"
    );
}

/// If an instant animated effect is applied while its holder lists an effect of its type, valid or ended, then the
/// effects manager shall immediately list it invalid. [ApplyEffect 0x007A0E30, the test at 0x007A120D;
/// SEffectsHolder::HasEffectOfType 0x0079F6C0 matches by type alone]
#[test]
fn a_second_instant_animated_effect_of_a_listed_type_is_refused() {
    let data = Fixture::default()
        .tables(
            TableRows::default()
                .int(136, "Priority", KNOCKDOWN, 981)
                .int(136, "Animation", KNOCKDOWN, 148),
        )
        .clips(Clips::default().length(ANY, 148, 1.5));
    // The first standing.
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(KNOCKDOWN, false), (KNOCKDOWN, true)],
        "the first stands: refused"
    );
    assert_eq!(get_effects(&mut w, c).len(), 1, "no script is given the refused one");
    // The first ended and still listed.
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    remove_kind(&mut w, c, KNOCKDOWN);
    assert_eq!(listed(&w, c), [(KNOCKDOWN, true)], "ended, listed until the update");
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(KNOCKDOWN, true), (KNOCKDOWN, true)],
        "an ended one listed: refused"
    );
    update(&mut w, Some(&data), c);
    assert!(list_of(&w, c).is_empty());
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(KNOCKDOWN, false)],
        "the list clear of the type: it stands"
    );
}

/// One case of a temporary apply: the tables, the type, the script's seconds, the duration listed (whole ms) and its
/// tolerance.
struct TemporaryCase<'a>(&'static str, &'a dyn Data, i32, f32, i32, i32);

/// When a temporary effect whose animation ranks above 0 is applied or applied again to a creature, the effects manager
/// shall immediately add its clip's length to its duration unless the clip loops. [ApplyEffect
/// 0x007A0E30: the add at 0x007A1203 and 0x007A1244, IsAnimationLooping 0x00695390]
#[test]
fn a_temporary_animated_effect_is_lengthened_by_a_clip_that_plays_once() {
    let (overwhelm, cone, knockdown) = (overwhelm_rows(), cone_rows(), knockdown_rows());
    let looping = Tree {
        rows: overwhelm_rows(),
        loops: true,
    };
    let cases = [
        TemporaryCase(
            // The float 3.567 s is 3566.9999 ms, rounded to 3567 by the game thread's 24-bit x87 before
            // `GetLengthMs` (0x00A38ED0) truncates it (device flags 0x00865610).
            "2,000 ms and the overwhelm's 3,567",
            &overwhelm,
            OVERWHELMING,
            2.0,
            5567,
            0,
        ),
        TemporaryCase("the cone's looping row adds nothing", &cone, CONE_CASTING, 1.5, 1500, 0),
        TemporaryCase(
            "a clip whose tree node loops adds nothing",
            &looping,
            OVERWHELMING,
            2.0,
            2000,
            0,
        ),
        TemporaryCase(
            "the knockdown's 0.5 s and its 1.367 s",
            &knockdown,
            KNOCKDOWN,
            0.5,
            1867,
            1,
        ),
        TemporaryCase("the stun's looping row adds nothing", &knockdown, STUN, 2.0, 2000, 0),
    ];
    for TemporaryCase(case, data, kind, seconds, ms, tolerance) in cases {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        apply_by(&mut w, Some(data), c, c, kind, DURATION_TEMPORARY, seconds);
        let got = list_of(&w, c)[0].duration_ms;
        assert!((got - ms).abs() <= tolerance, "{case}: {got}");
    }
    // Applied again: the clip is added again, the elapsed time left.
    let clips = Clips::default().length(ANY, ANY, 2.0);
    let mut w = World::default();
    let c = drawn(&mut w, "");
    let knock = EffectData {
        animation: 148,
        priority: 981,
        duration_ms: 500,
        elapsed_ms: 300,
        ..held(KNOCKDOWN, DURATION_TEMPORARY, 0, c, 1)
    };
    *w.effects_mut(c).unwrap() = vec![knock].into();
    w.clock_mut().now = 4.0;
    rule(&mut w, Some(&clips), |f| {
        crate::game::effects::suspend::apply_all_effects(&mut f.game, c, Notify::Quiet);
    });
    let e = &list_of(&w, c)[0];
    assert_eq!((e.duration_ms, e.elapsed_ms), (2500, 300), "applied again");
}

/// One case of a lengthened effect's end: the duration type, the script's seconds, whether the clip loops, the last
/// update it stands at and the update it ends at (the world's seconds; the clip is 1.5 s, applied at 10.0).
struct EndCase {
    case: &'static str,
    duration_type: i32,
    seconds: f32,
    loops: bool,
    stands: f64,
    ends: f64,
}

/// When a clip has lengthened an effect, the effects holder shall end it with REMOVE_EFFECT at the first of its updates
/// that reaches the duration and the clip, and at none before. [ApplyEffect 0x007A0E30, 0x007A1202 and 0x007A1244;
/// AgeEffect 0x007A0B10]
#[test]
fn a_lengthened_effect_ends_at_the_update_that_reaches_its_duration_and_clip() {
    const CLIP: f32 = 1.5;
    #[rustfmt::skip]
    let cases = [
        EndCase { case: "an instant one: the clip alone", duration_type: DURATION_INSTANT, seconds: 0.0, loops: false, stands: 11.4, ends: 11.5 },
        EndCase { case: "a temporary one: 0.5 s and the clip", duration_type: DURATION_TEMPORARY, seconds: 0.5, loops: false, stands: 11.9, ends: 12.0 },
        EndCase { case: "a temporary one whose clip loops: 0.5 s", duration_type: DURATION_TEMPORARY, seconds: 0.5, loops: true, stands: 10.4, ends: 10.5 },
    ];
    for EndCase {
        case,
        duration_type,
        seconds,
        loops,
        stands,
        ends,
    } in cases
    {
        let data = Tree {
            rows: Fixture::default()
                .tables(
                    TableRows::default()
                        .int(136, "Priority", KNOCKDOWN, 981)
                        .int(136, "Animation", KNOCKDOWN, 148),
                )
                .clips(Clips::default().length(ANY, 148, CLIP)),
            loops,
        };
        let (mut w, c) = holder("keeper");
        w.clock_mut().now = 10.0;
        update(&mut w, None, c);
        apply_kind(&mut w, Some(&data), c, KNOCKDOWN, duration_type, seconds);
        w.clock_mut().now = stands;
        assert!(
            update(&mut w, Some(&data), c).is_empty(),
            "{case}: no event at {stands}"
        );
        assert_eq!(listed(&w, c), [(KNOCKDOWN, false)], "{case}: standing at {stands}");
        w.clock_mut().now = ends;
        let told = update(&mut w, Some(&data), c);
        assert_eq!(
            told.first().map(String::as_str),
            Some(REMOVE_EFFECT_EVENT),
            "{case}: ended at {ends}"
        );
        assert!(list_of(&w, c).is_empty(), "{case}: dropped by that update");
    }
}
