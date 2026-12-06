//! The effects' requirements: the animation an effect owns and the command that plays it (`EffectList`'s top,
//! `EffectsManager::ApplyEffect`'s animation step, `CCObject::QueueEffectAnimation` and `QueueExecuteEffect`, the
//! pending-effect block of `CCCreature::Update`, sub-action 51, `ReplayEffectAnimation`, `ResumeEffects`' tail, the
//! paralysis handler) and the sync pair (`sync_pair.rs`).

use super::*;
use crate::ai::movement::set_controller_interaction_count;
use crate::animation::sync_align::{self, SyncRequest};
use crate::game::combat::deathblow::{COLUMN_DWARF_OFFSET, DWARF_APPEARANCE};
use crate::game::commands::{
    ATTACK, CLEARED, COMMAND_COMPLETE, CommandData, DEATHBLOW, PLAY_ANIMATION, SUBACTION_EXECUTE_EFFECT, SUCCESSFUL,
    USE_ABILITY, WAIT,
};
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::animation::{
    DEATH_PRIORITY, PARALYZE_FLAGS, PARALYZE_PRIORITY, PoseClip, TYPE_PARALYZE, animation_priority, death_hold,
    effect_start_row, end_execute_effect, execute_effect_subaction, executing_effect, executing_effect_subactions,
    pose_end_row, remove_effect, shows_an_effect, start_execute_effect, update_execute_effect,
};
use crate::game::effects::life::{EVENT_APPLY, EVENT_REMOVE, Notify};
use crate::game::effects::suspend::EffectAnimationReplay;
use crate::game::effects::sync_pair::{Released, Taken, is_sync, partner, taken_over_by_its_command};
use crate::game::effects::{DURATION_EQUIPPED, TYPE_VISUAL_EFFECT};
use crate::game::performing::PAUSE_ROW;
use crate::game::sync::{TABLE_SYNC_ABILITIES, TYPE_GRABBED, TYPE_GRABBING, TYPE_OVERWHELMED, TYPE_OVERWHELMING};

/// script.ldf's EFFECT_TYPE_KNOCKDOWN (effects.gda: Priority 981, Animation 148) and EFFECT_TYPE_FEIGN_DEATH (Priority
/// 997), the stun (Priority 1, the looping 271) and EffectConeCasting (Priority 2, the looping 258).
const KNOCKDOWN: i32 = 1014;
const FEIGN_DEATH: i32 = 1041;
const STUN: i32 = 1027;
const CONE_CASTING: i32 = 1030;
/// Fixture: an anim_base row that loops and one that plays once (the `Type` bit 0).
const LOOP_ROW: i32 = 600;
const ONE_SHOT_ROW: i32 = 601;
/// Fixture: the abilities of the two uses the execute-effect command clears (an Overwhelm's, a Cone of Cold's).
const OVERWHELM_USE: i32 = 90129;
const CONE_USE: i32 = 13002;

/// effects.gda's stun and feign death rows, and the two anim_base rows.
const ANIM_ROWS: Tables = Tables {
    ints: &[
        (136, "Priority", STUN, 1),
        (136, "Priority", FEIGN_DEATH, 997),
        (0, "Type", LOOP_ROW, 1),
        (0, "Type", ONE_SHOT_ROW, 0),
    ],
    ..Tables::NONE
};

/// An effect of the feign death's type with an animation at a stored priority, temporary.
fn ranked(id: i32, animation: i32, priority: i32) -> EffectData {
    EffectData {
        id,
        kind: FEIGN_DEATH,
        animation,
        priority,
        duration_type: DURATION_TEMPORARY,
        ..EffectData::default()
    }
}

/// A creature in no area listing `effects`, in order.
fn listing(effects: Vec<EffectData>) -> (World, u32) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
    *w.effects_mut(c).unwrap() = effects.into();
    (w, c)
}

/// The id of the effect that owns the creature's animation.
fn top_id(w: &World, c: u32) -> Option<i32> {
    top_animation_effect(w.effects(c).unwrap()).map(|e| e.id)
}

/// A creature in an area of its own world, with no command.
fn idle(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
}

/// A world whose installed tables are commands.gda's add behaviours (row 32, ExecuteEffect's: 2, a hard clear), which
/// `QueueExecuteEffect` (0x00695F20) reads for the override -1 it passes.
fn world_with_commands() -> World {
    let mut w = World::default();
    crate::test_support::install_scripts(
        &mut w,
        crate::test_support::NoScript,
        Some(&crate::game::commands::queue::CommandsGda),
    );
    w
}

/// A command of a type, nothing else set.
fn command(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// A top effect of the stun's type with an animation (7), a priority (5), the duration type given and a creator (9).
fn shown_of_duration(duration_type: i32) -> EffectData {
    EffectData {
        id: 1,
        kind: STUN,
        animation: 7,
        priority: 5,
        duration_type,
        creator: 9,
        ..EffectData::default()
    }
}

/// The creature's update queuing an execute-effect command for `e`, its only effect: the command it got.
fn queued_for(w: &mut World, c: u32, e: EffectData) -> CommandData {
    w.effects_mut(c).unwrap().push(e);
    assert!(update_execute_effect(w, c));
    commands_of(w, c)[0].clone()
}

/// The kinds of the creature's queued commands, in order.
fn queue_kinds(w: &World, c: u32) -> Vec<i32> {
    commands_of(w, c).iter().map(|q| q.kind).collect()
}

// The top: which effect owns the holder's animation.

/// One case of the top: the effects listed, in order, and the id of the top.
struct TopCase {
    case: &'static str,
    effects: Vec<EffectData>,
    top: Option<i32>,
}

/// Whenever an object lists effects, the effect list shall immediately give its animation to the effect of highest
/// animation priority above 0, the later of equals. [EffectList::AddEffect 0x00A64900, FindTopAnimationEffect
/// 0x00A64640: the scan from the back and the `JLE` at 0x00A6469E]
#[test]
fn the_top_is_the_highest_priority_above_0_the_later_of_equals() {
    let death = EffectData {
        duration_type: DURATION_DEATH,
        ..ranked(1, LOOP_ROW, 0)
    };
    let paralysis = EffectData {
        id: 2,
        kind: TYPE_PARALYZE,
        priority: PARALYZE_PRIORITY,
        ..EffectData::default()
    };
    let invalid = EffectData {
        invalid: true,
        ..ranked(2, LOOP_ROW, 9)
    };
    #[rustfmt::skip]
    let cases = [
        TopCase { case: "an empty list has none", effects: vec![], top: None },
        TopCase { case: "0 or below owns nothing", effects: vec![ranked(1, LOOP_ROW, 0), ranked(2, LOOP_ROW, -4)], top: None },
        TopCase { case: "the one above 0", effects: vec![ranked(1, LOOP_ROW, 1), ranked(2, LOOP_ROW, -4)], top: Some(1) },
        TopCase { case: "no animation ranks 0", effects: vec![ranked(1, LOOP_ROW, 2), ranked(2, 0, 9)], top: Some(1) },
        TopCase { case: "a lower one listed later", effects: vec![ranked(1, LOOP_ROW, 5), ranked(2, LOOP_ROW, 3)], top: Some(1) },
        TopCase { case: "the later of equals", effects: vec![ranked(1, LOOP_ROW, 5), ranked(2, LOOP_ROW, 5)], top: Some(2) },
        TopCase { case: "a death's 999 over a later 998", effects: vec![death, paralysis], top: Some(1) },
        TopCase { case: "one made invalid after its listing", effects: vec![ranked(1, LOOP_ROW, 5), invalid], top: Some(2) },
    ];
    for TopCase { case, effects, top } in cases {
        let (w, c) = listing(effects);
        assert_eq!(top_id(&w, c), top, "{case}");
    }
    // The same through the script's applies.
    const LOW: i32 = 1502;
    const EQUAL: i32 = 1501;
    const UNRANKED: i32 = 1503;
    const ROWS: Tables = Tables {
        ints: &[
            (136, "Priority", SCRIPTED, 5),
            (136, "Animation", SCRIPTED, 300),
            (136, "Priority", EQUAL, 5),
            (136, "Animation", EQUAL, 301),
            (136, "Priority", LOW, 3),
            (136, "Animation", LOW, 302),
            (136, "Priority", UNRANKED, 0),
            (136, "Animation", UNRANKED, 303),
        ],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    struct Case {
        case: &'static str,
        kind: i32,
        duration_type: i32,
        after: Option<i32>,
    }
    #[rustfmt::skip]
    let applies: [Case; 5] = [
        Case { case: "priority 0 owns nothing", kind: UNRANKED, duration_type: DURATION_PERMANENT, after: None },
        Case { case: "a row of priority 5 takes it", kind: SCRIPTED, duration_type: DURATION_PERMANENT, after: Some(SCRIPTED) },
        Case { case: "a lower priority does not take it", kind: LOW, duration_type: DURATION_PERMANENT, after: Some(SCRIPTED) },
        Case { case: "the later of equals takes it", kind: EQUAL, duration_type: DURATION_PERMANENT, after: Some(EQUAL) },
        Case { case: "a death-duration effect ranks 999", kind: TYPE_DEATH, duration_type: DURATION_DEATH, after: Some(TYPE_DEATH) },
    ];
    for Case {
        case,
        kind,
        duration_type,
        after,
    } in applies
    {
        apply_kind(&mut w, Some(&ROWS), c, kind, duration_type, 0.0);
        assert_eq!(top(&w, c), after, "applied: {case}");
    }
}

/// One case of an effect's rank: its type, duration type, animation and stored priority, and the rank.
struct RankCase {
    case: &'static str,
    kind: i32,
    duration_type: i32,
    animation: i32,
    priority: i32,
    rank: i32,
}

/// When the effect list ranks an effect, the effect list shall immediately rank a death-duration effect 999, a scripted
/// type with no animation 0, and any other at its stored priority. [CGameEffect::GetAnimationPriority 0x00A65380:
/// 0x00A65386, 0x00A65395; the paralysis handler's 998 at 0x007A05D0]
#[test]
fn an_effects_rank_is_its_stored_priority_a_death_999_a_scripted_type_without_animation_0() {
    #[rustfmt::skip]
    let cases = [
        RankCase { case: "the overwhelm's row", kind: OVERWHELMING, duration_type: DURATION_TEMPORARY, animation: 2019, priority: 10, rank: 10 },
        RankCase { case: "the knockdown's row", kind: KNOCKDOWN, duration_type: DURATION_TEMPORARY, animation: 148, priority: 981, rank: 981 },
        RankCase { case: "a scripted type with no animation", kind: KNOCKDOWN, duration_type: DURATION_TEMPORARY, animation: 0, priority: 981, rank: 0 },
        RankCase { case: "a death-duration effect", kind: TYPE_DEATH, duration_type: DURATION_DEATH, animation: 250, priority: 0, rank: DEATH_PRIORITY },
        RankCase { case: "a paralysis: its handler's", kind: TYPE_PARALYZE, duration_type: DURATION_TEMPORARY, animation: 0, priority: PARALYZE_PRIORITY, rank: 998 },
        RankCase { case: "a native type with none stored", kind: TYPE_VISUAL_EFFECT, duration_type: DURATION_TEMPORARY, animation: 0, priority: 0, rank: 0 },
    ];
    for RankCase {
        case,
        kind,
        duration_type,
        animation,
        priority,
        rank,
    } in cases
    {
        let e = EffectData {
            kind,
            duration_type,
            animation,
            priority,
            ..EffectData::default()
        };
        assert_eq!(animation_priority(&e), rank, "{case}");
    }
    assert_eq!(
        DEATH_PRIORITY,
        PARALYZE_PRIORITY + 1,
        "a death outranks a paralysis by one"
    );
}

/// When an effect is listed invalid, the effect list shall never make it the top until the top is dropped from the
/// list. [EffectList::AddEffect 0x00A64900, the `JNZ` at 0x00A6492B; EffectList::RemoveEffect 0x00A64840]
#[test]
fn an_effect_listed_invalid_is_not_the_top_until_the_top_is_dropped() {
    const LISTED: i32 = 1;
    const REFUSED: i32 = 2;
    let refused = EffectData {
        invalid: true,
        top_skipped: true,
        ..ranked(REFUSED, 250, 997)
    };
    let (mut w, c) = listing(vec![ranked(LISTED, 250, 997), refused]);
    assert_eq!(
        top_id(&w, c),
        Some(LISTED),
        "the later equal, listed invalid, is passed over"
    );
    w.effects_mut(c).unwrap()[0].invalid = true;
    assert_eq!(
        top_id(&w, c),
        Some(LISTED),
        "a top made invalid after its listing stays the top"
    );
    remove_effect(w.effects_mut(c).unwrap(), 0);
    assert_eq!(
        top_id(&w, c),
        Some(REFUSED),
        "the top dropped: found again over every effect"
    );
}

/// After a removal ends the top outside its holder's update, the effect list shall keep it the top until the holder's
/// next update drops it. [EffectList::RemoveEffect 0x00A64840; the flags pass it over at once, 0x00A646E0]
#[test]
fn an_ended_top_owns_the_animation_until_the_holders_update_drops_it() {
    const LOW: i32 = 1502;
    const LOW_FLAGS: i32 = 0x40;
    const ROWS: Tables = Tables {
        ints: &[
            (136, "Priority", SCRIPTED, 5),
            (136, "Animation", SCRIPTED, 300),
            (136, "Flags", SCRIPTED, SHOWN_FLAGS),
            (136, "Priority", LOW, 3),
            (136, "Animation", LOW, 302),
            (136, "Flags", LOW, LOW_FLAGS),
        ],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&ROWS), c, LOW, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, Some(&ROWS), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    assert_eq!(top(&w, c), Some(SCRIPTED));
    remove_kind(&mut w, c, SCRIPTED);
    assert_eq!(flags(&mut w, Some(&ROWS), c), LOW_FLAGS, "its flags are gone at once");
    assert_eq!(top(&w, c), Some(SCRIPTED), "still the top while it is listed");
    update(&mut w, Some(&ROWS), c);
    assert_eq!(
        top(&w, c),
        Some(LOW),
        "the update that drops it gives the animation to the next"
    );
}

// The apply's animation step.

/// One case of an instant apply: the appearance, the type, the script's seconds, and the duration type and duration
/// (whole ms) it is listed with, within the tolerance (the clip's seconds truncated to whole milliseconds may lose one).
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

/// A Data whose creature tree says every clip loops, over the overwhelm's rows.
struct TreeLoops;

impl Data for TreeLoops {
    fn m2da_int(&self, table: i32, column: &str, row: i32, f: &str) -> Option<i32> {
        Data::m2da_int(&overwhelm_rows(), table, column, row, f)
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 0 && column == "AnimName").then(|| format!("anim{row}"))
    }
    fn animation_length(&self, a: i32, g: i32, row: i32) -> Option<f32> {
        Data::animation_length(&overwhelm_rows(), a, g, row)
    }
    fn clip_loops(&self, _: &crate::animation::trees::TreeSet, _: i32) -> crate::animation::ClipNodeLoops {
        Some(Some(true))
    }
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
    let cases = [
        TemporaryCase(
            "2,000 ms and the overwhelm's 3,566",
            &overwhelm,
            OVERWHELMING,
            2.0,
            5566,
            0,
        ),
        TemporaryCase("the cone's looping row adds nothing", &cone, CONE_CASTING, 1.5, 1500, 0),
        TemporaryCase(
            "a clip whose tree node loops adds nothing",
            &TreeLoops,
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
        crate::game::effects::suspend::apply_all_effects(&mut f.game, c, Notify::Quiet)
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

// The execute-effect command queued for an effect.

/// One case of a queuing: the effect, and whether a top above it is listed first.
struct QueueCase {
    case: &'static str,
    e: EffectData,
    under_a_top: bool,
}

/// When an effect whose animation ranks above 0 is applied to an object with no execute-effect command, the
/// execute-effect sub-action shall immediately queue one on it, static, whatever the effect's duration type.
/// [CCObject::QueueEffectAnimation 0x006977C0, the `JZ` at 0x00697817; QueueExecuteEffect 0x00695F20]
#[test]
fn an_effect_whose_animation_ranks_queues_execute_effect_where_none_is() {
    #[rustfmt::skip]
    let cases = [
        QueueCase { case: "a temporary one", e: animated(DURATION_TEMPORARY, 3), under_a_top: false },
        QueueCase { case: "a permanent one", e: animated(DURATION_PERMANENT, 3), under_a_top: false },
        QueueCase { case: "an instant one", e: animated(DURATION_INSTANT, 3), under_a_top: false },
        QueueCase { case: "a death, which ranks 999", e: animated(DURATION_DEATH, 0), under_a_top: false },
        QueueCase { case: "a temporary one under a higher top", e: animated(DURATION_TEMPORARY, 3), under_a_top: true },
        QueueCase { case: "an instant one under a higher top", e: animated(DURATION_INSTANT, 3), under_a_top: true },
        QueueCase { case: "a death under a higher top", e: animated(DURATION_DEATH, 0), under_a_top: true },
    ];
    for QueueCase { case, e, under_a_top } in cases {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        if under_a_top {
            *w.effects_mut(c).unwrap() = vec![animated(DURATION_PERMANENT, 2000)].into();
        }
        queue_effect_animation(&mut w, c, &e);
        assert_eq!(execute_effects(&w, c), 1, "{case}");
        let front = commands_of(&w, c).front().map(|q| (q.kind, q.is_static));
        assert_eq!(front, Some((EXECUTE_EFFECT, true)), "{case}");
    }
    // Any object: every CCObject makes the effects list (`CCObject::CCObject` 0x00699A13, tested at 0x006977C3).
    let mut w = World::default();
    let module = w.module();
    let p = w.add(ObjectType::Placeable, "p", "p", module, Vec3::ZERO);
    queue_effect_animation(&mut w, p, &animated(DURATION_TEMPORARY, 3));
    assert_eq!(execute_effects(&w, p), 1, "a placeable");
    let rows = overwhelm_rows();
    let q = w.add(ObjectType::Placeable, "q", "q", module, Vec3::ZERO);
    w.script_state_mut(q).unwrap().script = "keeper".into();
    apply_by(&mut w, Some(&rows), q, q, OVERWHELMING, DURATION_TEMPORARY, 2.0);
    assert_eq!(execute_effects(&w, q), 1, "a placeable given the overwhelm by a script");
}

/// If an effect's animation priority is 0 or below, then the execute-effect sub-action shall never queue an
/// execute-effect command for it. [QueueEffectAnimation 0x006977C0, the `JLE` at 0x00697807]
#[test]
fn an_effect_whose_animation_does_not_rank_queues_nothing() {
    let no_row = EffectData {
        animation: 0,
        ..animated(DURATION_INSTANT, 5)
    };
    let cases = [
        ("an instant one at priority 0", animated(DURATION_INSTANT, 0)),
        ("a temporary one below 0", animated(DURATION_TEMPORARY, -3)),
        ("a scripted type with no animation", no_row),
    ];
    for (case, e) in cases {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        assert!(animation_priority(&e) <= 0, "{case}");
        queue_effect_animation(&mut w, c, &e);
        assert_eq!(execute_effects(&w, c), 0, "{case}");
    }
    // A damage effect a script applies: no row, no priority; the command under way stays.
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    w.orders_mut(c).unwrap().current = Some(command(WAIT));
    apply_by(
        &mut w,
        Some(&overwhelm_rows()),
        c,
        c,
        TYPE_DAMAGE,
        DURATION_TEMPORARY,
        3.0,
    );
    assert_eq!(
        w.orders(c).unwrap().current.as_ref().map(|q| q.kind),
        Some(WAIT),
        "a damage effect"
    );
    assert!(w.orders(c).unwrap().commands.is_empty(), "a damage effect");
}

/// One case of an object with an execute-effect command: the top's priority (none listed), the effect, and whether a
/// second is queued.
struct BusyCase {
    case: &'static str,
    top: Option<i32>,
    e: EffectData,
    another: bool,
}

/// While an object has an execute-effect command current or queued, the execute-effect sub-action shall queue another
/// only for an instant effect ranking at or above its top. [QueueEffectAnimation 0x006977C0: 0x006977DA, 0x006977E4,
/// the `JGE` at 0x006977F7]
#[test]
fn with_an_execute_effect_there_only_an_instant_at_or_above_the_top_queues_another() {
    #[rustfmt::skip]
    let cases = [
        BusyCase { case: "a temporary one far above the top", top: Some(1), e: animated(DURATION_TEMPORARY, 500), another: false },
        BusyCase { case: "a permanent one far above the top", top: Some(1), e: animated(DURATION_PERMANENT, 500), another: false },
        BusyCase { case: "an instant one equal to the top", top: Some(5), e: animated(DURATION_INSTANT, 5), another: true },
        BusyCase { case: "an instant one above the top", top: Some(5), e: animated(DURATION_INSTANT, 6), another: true },
        BusyCase { case: "an instant one below the top", top: Some(5), e: animated(DURATION_INSTANT, 4), another: false },
        BusyCase { case: "an instant one with no effect listed", top: None, e: animated(DURATION_INSTANT, 50), another: false },
        BusyCase { case: "an instant one over one that does not rank", top: Some(0), e: animated(DURATION_INSTANT, 50), another: false },
    ];
    for BusyCase { case, top, e, another } in cases {
        for queued in [false, true] {
            let mut w = World::default();
            let c = drawn(&mut w, "");
            if let Some(priority) = top {
                *w.effects_mut(c).unwrap() = vec![animated(DURATION_PERMANENT, priority)].into();
            }
            let o = w.orders_mut(c).unwrap();
            if queued {
                o.commands.push_back(execute_effect_command());
            } else {
                o.current = Some(execute_effect_command());
            }
            queue_effect_animation(&mut w, c, &e);
            let want = if another { 2 } else { 1 };
            assert_eq!(execute_effects(&w, c), want, "{case}, the first queued {queued}");
        }
    }
    // A death applied by a script to a creature whose 32 is under way: not instant, so nothing is queued and so nothing
    // cleared (the death handler's slot 0x1C, 0x007A13EC).
    let mut w = World::default();
    let killer = drawn(&mut w, "");
    let victim = drawn(&mut w, "keeper");
    let rows = overwhelm_rows();
    apply_by(&mut w, Some(&rows), victim, victim, STUN, DURATION_TEMPORARY, 4.0);
    w.start_next(victim, &crate::game::NoTables);
    w.add_command(victim, command(WAIT));
    apply_by(&mut w, Some(&rows), killer, victim, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    frame(&mut w, None);
    assert!(w.is_dead(victim));
    let current = current_of(&w, victim).as_ref().map(|q| q.kind);
    assert_eq!(current, Some(EXECUTE_EFFECT), "a death: the 32 under way shows it");
    assert_eq!(queue_kinds(&w, victim), [WAIT], "a death: the queue kept");
}

/// When an execute-effect command is queued, the execute-effect sub-action shall immediately put it in front, static
/// and not the player's, the command under way and each queued command not static dropped. [QueueExecuteEffect
/// 0x00695F20: 0x00695FB0 to 0x00695FB6; QueueNewCommand 0x0073D000 with commands.gda's add behaviour 2]
#[test]
fn the_execute_effect_is_queued_in_front_static_over_a_hard_clear() {
    let mut w = world_with_commands();
    let c = idle(&mut w);
    let behind = CommandData {
        is_static: true,
        ..command(WAIT)
    };
    w.orders_mut(c).unwrap().commands.push_back(behind);
    let queued = queued_for(&mut w, c, shown_of_duration(DURATION_TEMPORARY));
    assert_eq!(
        queue_kinds(&w, c),
        [EXECUTE_EFFECT, WAIT],
        "in front of a static command"
    );
    assert!(queued.is_static && !queued.player_issued, "static, not the player's");
    let mut w = world_with_commands();
    let c = idle(&mut w);
    let kept = CommandData {
        is_static: true,
        ..command(PLAY_ANIMATION)
    };
    let o = w.orders_mut(c).unwrap();
    o.current = Some(command(WAIT));
    o.commands.push_back(command(ATTACK));
    o.commands.push_back(kept);
    queued_for(&mut w, c, shown_of_duration(DURATION_TEMPORARY));
    assert!(current_of(&w, c).is_none(), "the command under way dropped");
    assert_eq!(
        queue_kinds(&w, c),
        [EXECUTE_EFFECT, PLAY_ANIMATION],
        "the static one kept"
    );
    // Taken as current, the 32 is static: a later hard clear leaves it (ClearCurrentCommand 0x0073C730).
    w.start_next(c, &crate::game::NoTables);
    crate::game::commands::queue::queue_command_front(&mut w, c, command(WAIT), 2);
    let current = current_of(&w, c).as_ref().map(|q| q.kind);
    assert_eq!(current, Some(EXECUTE_EFFECT), "under way, it stays");
}

/// One case of a use cleared: the tables, the effect's type and seconds, and the ability used.
struct UseCase {
    case: &'static str,
    rows: Fixture,
    kind: i32,
    seconds: f32,
    ability: i32,
}

/// When an execute-effect command is queued over a use of an ability under way, the execute-effect sub-action shall
/// immediately queue COMMAND_COMPLETE for the use with COMMAND_FAILED_COMMAND_CLEARED and the ability.
/// [QueueExecuteEffect 0x00695F20, ClearAllCommands(1, 0); the werewolf lair's casters, #213; Cone of Cold in Eluvian,
/// 2026-10-30]
#[test]
fn an_execute_effect_queued_over_a_use_ends_it_cleared() {
    #[rustfmt::skip]
    let cases = [
        UseCase { case: "the Overwhelm's caster", rows: overwhelm_rows(), kind: OVERWHELMING, seconds: 2.0, ability: OVERWHELM_USE },
        UseCase { case: "a cone's caster", rows: cone_rows(), kind: CONE_CASTING, seconds: 1.5, ability: CONE_USE },
    ];
    for UseCase {
        case,
        rows,
        kind,
        seconds,
        ability,
    } in cases
    {
        let mut w = world_with_commands();
        let caster = drawn(&mut w, "keeper");
        w.orders_mut(caster).unwrap().current = Some(CommandData {
            kind: USE_ABILITY,
            ints: vec![ability],
            ..Default::default()
        });
        w.orders_mut(caster).unwrap().commands.push_back(command(WAIT));
        apply_by(&mut w, Some(&rows), caster, caster, kind, DURATION_TEMPORARY, seconds);
        assert!(w.orders(caster).unwrap().current.is_none(), "{case}");
        assert_eq!(
            w.orders(caster).unwrap().previous.as_ref().map(|q| q.kind),
            Some(USE_ABILITY),
            "{case}"
        );
        assert_eq!(queue_kinds(&w, caster), [EXECUTE_EFFECT], "{case}: the wait dropped");
        let (_, q) = w.next_due_to().unwrap();
        assert_eq!(q.event.kind, COMMAND_COMPLETE, "{case}");
        assert_eq!(q.event.data.ints(), [USE_ABILITY, CLEARED, ability], "{case}");
    }
}

/// One case of a command's data: the effect, and the ints and objects the command carries.
struct DataCase {
    case: &'static str,
    e: EffectData,
    ints: Vec<i32>,
    objects: Vec<u32>,
}

/// When an execute-effect command is queued for an instant effect, the execute-effect sub-action shall immediately give
/// it int 1 the animation, int 2 the rank and object 1 the creator, else nothing. [QueueExecuteEffect 0x00695F20:
/// 0x00695F71 to 0x00695FA9; Stub::GetDword_0x34 0x00A53690]
#[test]
fn an_instant_effects_execute_effect_carries_its_animation_rank_and_creator() {
    let feign = EffectData {
        duration_type: DURATION_INSTANT,
        ..ranked(1, 250, 997)
    };
    #[rustfmt::skip]
    let cases = [
        DataCase { case: "an instant one", e: shown_of_duration(DURATION_INSTANT), ints: vec![0, 7, 5], objects: vec![OBJECT_INVALID, 9] },
        DataCase { case: "an instant feign death", e: feign, ints: vec![0, 250, 997], objects: vec![OBJECT_INVALID, 0] },
        DataCase { case: "a temporary one", e: shown_of_duration(DURATION_TEMPORARY), ints: vec![], objects: vec![] },
        DataCase { case: "a permanent one", e: shown_of_duration(DURATION_PERMANENT), ints: vec![], objects: vec![] },
    ];
    for DataCase { case, e, ints, objects } in cases {
        let mut w = World::default();
        let c = idle(&mut w);
        let queued = queued_for(&mut w, c, e);
        assert_eq!((queued.ints, queued.objects), (ints, objects), "{case}");
    }
    // A second for an instant knockdown ranking with the top, while the first is under way.
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let rows = overwhelm_rows();
    apply_by(&mut w, Some(&rows), c, c, STUN, DURATION_TEMPORARY, 4.0);
    w.start_next(c, &crate::game::NoTables);
    rule(&mut w, Some(&rows), |f| {
        let mut knock = crate::game::effects::record::new_effect(f.game.world, f.game.tables, KNOCKDOWN, 77);
        knock.duration_type = DURATION_INSTANT;
        crate::game::effects::animation::execute_effect(&mut f.game, c, &knock);
    });
    assert_eq!(
        w.orders(c).unwrap().current.as_ref().map(|q| q.kind),
        Some(EXECUTE_EFFECT),
        "the first under way"
    );
    let second = (
        w.orders(c).unwrap().commands[0].ints.clone(),
        w.orders(c).unwrap().commands[0].objects.clone(),
    );
    assert_eq!(second, (vec![0, 148, 981], vec![OBJECT_INVALID, 77]), "the knockdown's");
}

// The creature's update.

/// What a creature has as its update runs.
#[derive(Clone, Copy)]
enum Before {
    NoEffect,
    /// A valid top, no command.
    ValidTop,
    /// Its only effect a scripted type with no animation: no top.
    UnrankedOnly,
    /// Its top made invalid.
    InvalidTop,
    /// A valid top and its 32 under way.
    ExecuteEffectUnderWay,
    /// A valid top, a wait under way and its 32 queued behind two waits.
    ExecuteEffectQueuedBehind,
    /// A valid top, a wait under way and one queued.
    WaitsOnly,
}

/// When a creature's update runs, the execute-effect sub-action shall immediately queue an execute-effect command for a
/// valid top effect it has none current or queued for, and none otherwise. [CCCreature::Update 0x006BE4B0, 0x006BE6FF
/// to 0x006BE720; CCObject::HasCommandOfType 0x0073C650]
#[test]
fn a_creatures_update_queues_execute_effect_for_a_valid_top_with_none() {
    struct Case {
        case: &'static str,
        before: Before,
        queues: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 7] = [
        Case { case: "no effect", before: Before::NoEffect, queues: false },
        Case { case: "a valid top and no command", before: Before::ValidTop, queues: true },
        Case { case: "an effect with no animation is no top", before: Before::UnrankedOnly, queues: false },
        Case { case: "an invalid top", before: Before::InvalidTop, queues: false },
        Case { case: "its 32 under way", before: Before::ExecuteEffectUnderWay, queues: false },
        Case { case: "its 32 queued anywhere", before: Before::ExecuteEffectQueuedBehind, queues: false },
        Case { case: "other commands only", before: Before::WaitsOnly, queues: true },
    ];
    for Case { case, before, queues } in cases {
        let mut w = world_with_commands();
        let c = w.add(ObjectType::Creature, "c", "", 0, Vec3::ZERO);
        let top = ranked(1, 250, 997);
        match before {
            Before::NoEffect => {}
            Before::ValidTop => w.effects_mut(c).unwrap().push(top),
            Before::UnrankedOnly => w.effects_mut(c).unwrap().push(ranked(1, 0, 997)),
            Before::InvalidTop => w.effects_mut(c).unwrap().push(EffectData { invalid: true, ..top }),
            Before::ExecuteEffectUnderWay => {
                w.effects_mut(c).unwrap().push(top);
                w.orders_mut(c).unwrap().current = Some(command(EXECUTE_EFFECT));
            }
            Before::ExecuteEffectQueuedBehind => {
                w.effects_mut(c).unwrap().push(top);
                let o = w.orders_mut(c).unwrap();
                o.current = Some(command(WAIT));
                o.commands = [WAIT, WAIT, EXECUTE_EFFECT].into_iter().map(command).collect();
            }
            Before::WaitsOnly => {
                w.effects_mut(c).unwrap().push(top);
                let o = w.orders_mut(c).unwrap();
                o.current = Some(command(WAIT));
                o.commands.push_back(command(WAIT));
            }
        }
        let queue_before = queue_kinds(&w, c);
        assert_eq!(update_execute_effect(&mut w, c), queues, "{case}");
        if queues {
            assert_eq!(execute_effects(&w, c), 1, "{case}");
            assert!(!update_execute_effect(&mut w, c), "{case}: none at the next update");
        } else {
            assert_eq!(queue_kinds(&w, c), queue_before, "{case}: the queue as it was");
        }
    }
    // Through a script's apply: the apply queued one, so the update queues none; ended, it comes back.
    let mut w = world_with_commands();
    let c = drawn(&mut w, "keeper");
    apply_by(&mut w, Some(&overwhelm_rows()), c, c, STUN, DURATION_TEMPORARY, 4.0);
    assert!(!update_execute_effect(&mut w, c), "the apply's own is queued");
    w.start_next(c, &crate::game::NoTables);
    w.orders_mut(c).unwrap().current = None;
    w.add_command(c, command(WAIT));
    assert!(
        update_execute_effect(&mut w, c),
        "ended under its standing effect, it comes back"
    );
    assert!(
        w.orders(c).unwrap().commands.len() == 1 && w.orders(c).unwrap().commands[0].is_static,
        "the wait dropped by the add behaviour's clear"
    );
}

/// While a creature's execute-effect command is under way, the execute-effect sub-action shall never begin another at
/// the creature's update or step. [CCCreature::Update 0x006BE714; CCObject::StepCommands 0x0073D320; #240]
#[test]
fn a_32_under_way_is_begun_once() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    // The hero in the area: the creature is at an AI level, so its update runs.
    let hero = w.hero();
    w.put_in_area(hero, area);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.effects_mut(c).unwrap().push(ranked(1, 250, 997));
    assert!(
        start_execute_effect(&mut w, c, &ANIM_ROWS, None),
        "begun at the first update"
    );
    for step in 1..=5 {
        assert!(executing_effect(&w, c), "under way at step {step}");
        assert!(
            !start_execute_effect(&mut w, c, &ANIM_ROWS, None),
            "not begun again at step {step}"
        );
    }
    assert!(commands_of(&w, c).is_empty());
}

/// When the execute-effect sub-action finds no effect of rank above 0 listed, the execute-effect sub-action shall end
/// the command at its next step with COMMAND_COMPLETE (32, success). [CSSubActionHandler::ExecuteEffect 0x007AAC10,
/// 0x007AACB7; Commands::ExecuteEffectEnd 0x00747250; Commands::EndShared 0x00746900]
#[test]
fn the_execute_effect_ends_in_success_once_no_effect_is_left_to_show() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.add_command(
        c,
        CommandData {
            is_static: true,
            ..command(EXECUTE_EFFECT)
        },
    );
    w.effects_mut(c).unwrap().push(EffectData {
        kind: STUN,
        ..ranked(1, 271, 1)
    });
    start_execute_effect(&mut w, c, &ANIM_ROWS, None);
    assert!(executing_effect(&w, c) && shows_an_effect(&w, c));
    // Ended under its standing effect, the 32 comes back on the next update.
    w.complete(&crate::game::NoTables, c, CLEARED);
    start_execute_effect(&mut w, c, &ANIM_ROWS, None);
    assert!(executing_effect(&w, c), "back at the next update");
    while w.next_given_to().is_some() {}
    w.effects_mut(c).unwrap().clear();
    w.effects_mut(c).unwrap().push(ranked(2, 250, 997));
    assert!(shows_an_effect(&w, c), "a feign death holds the 32");
    w.effects_mut(c).unwrap().clear();
    assert!(!shows_an_effect(&w, c), "nothing left to show");
    end_execute_effect(&mut w, &crate::game::NoTables, c);
    assert!(
        w.finished(c) && !executing_effect(&w, c),
        "finished, current until the next step"
    );
    assert!(w.next_given_to().is_none(), "no event before the next step");
    w.advance_step(&crate::game::NoTables);
    assert!(w.orders(c).unwrap().current.is_none());
    assert_eq!(
        w.orders(c).unwrap().previous.as_ref().map(|p| p.kind),
        Some(EXECUTE_EFFECT)
    );
    let (_, q) = w.next_given_to().unwrap();
    assert_eq!(q.event.kind, COMMAND_COMPLETE);
    assert_eq!(q.event.data.ints()[..2], [EXECUTE_EFFECT, SUCCESSFUL]);
    // Only a 32 under way is ended: a wait first is not the 32's to begin, nor its end's to end.
    w.add_command(c, command(WAIT));
    start_execute_effect(&mut w, c, &ANIM_ROWS, None);
    assert!(current_of(&w, c).is_none(), "a wait first is not begun");
    w.start_next(c, &crate::game::NoTables);
    end_execute_effect(&mut w, &crate::game::NoTables, c);
    let current = current_of(&w, c).as_ref().map(|p| p.kind);
    assert_eq!(current, Some(WAIT), "a wait is not ended");
}

/// One case of the death's hold: whether a death is the top, the animation playing, and whether the health is set to 0.
struct HoldCase {
    case: &'static str,
    death_top: bool,
    playing: i32,
    put_to_death: bool,
}

/// When a creature's update finds a valid death top while its health is above 0 and it plays a looping row other than
/// the pause, the execute-effect sub-action shall immediately set its health to 0. [CCCreature::Update 0x006BE725 to
/// 0x006BE76F: 0x006BE730, 0x006BE740, 0x006BE749, 0x006BE75F; SetCurrentHealth 0x006A7DD0]
#[test]
fn a_living_creature_under_a_death_top_is_put_to_death_at_its_update() {
    #[rustfmt::skip]
    let cases = [
        HoldCase { case: "playing the pause", death_top: true, playing: PAUSE_ROW, put_to_death: false },
        HoldCase { case: "playing a one-shot", death_top: true, playing: ONE_SHOT_ROW, put_to_death: false },
        HoldCase { case: "playing a loop", death_top: true, playing: LOOP_ROW, put_to_death: true },
        HoldCase { case: "a loop with no death on top", death_top: false, playing: LOOP_ROW, put_to_death: false },
    ];
    for HoldCase {
        case,
        death_top,
        playing,
        put_to_death,
    } in cases
    {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, false);
        let mut e = EffectData {
            kind: STUN,
            ..ranked(1, 271, 1)
        };
        if death_top {
            e.duration_type = DURATION_DEATH;
        }
        w.effects_mut(c).unwrap().push(e);
        assert_eq!(death_hold(&mut w, c, &ANIM_ROWS, Some(playing)), put_to_death, "{case}");
        assert_eq!(w.creature_dead(c), put_to_death, "{case}");
    }
}

// The pose sub-action 51 shows.

/// When the execute-effect sub-action starts a pose, the execute-effect sub-action shall begin a creature already in
/// the effect's animation state at that state's loop, unless the effect's flag 0 asks for the clip.
/// [CSSubActionHandler::ExecuteEffect 0x007AAC10 at 0x007AACFD; SkipToStateLoop 0x00696060]
#[test]
fn a_pose_starts_at_its_states_loop_for_a_creature_already_in_the_state() {
    let rows = overwhelm_tables(
        TableRows::default()
            .int(ANY, "State", 2019, 2)
            .int(ANY, "State", 2020, 2)
            .int(ANY, "State", 2053, 2)
            .int(ANY, "TransitionTo", 2019, 2020)
            .int(ANY, "Type", 2020, 1),
    );
    struct Case {
        case: &'static str,
        current: i32,
        flag: i32,
        row: i32,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "the same state: its loop", current: 2053, flag: 0, row: 2020 },
        Case { case: "another state: the clip", current: 1, flag: 0, row: 2019 },
        Case { case: "the same state, flag 0 set: the clip itself", current: 2053, flag: 1, row: 2019 },
    ];
    for Case {
        case,
        current,
        flag,
        row,
    } in cases
    {
        let mut w = World::default();
        let c = drawn(&mut w, "c");
        w.effects_mut(c).unwrap().push(EffectData {
            kind: OVERWHELMING,
            animation: 2019,
            priority: 10,
            engine: DataArrays::from(Lists {
                flags: vec![flag],
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(effect_start_row(&w, c, &rows, current), Some(row), "{case}");
    }
}

/// When a pose's effect is gone, the execute-effect sub-action shall immediately give the host as the pose's last row
/// its row's TransitionTo, the next one past a row that loops, and the pause row where the chain gives none.
/// [CSSubActionHandler::ExecuteEffect 0x007AAC10]
#[test]
fn a_pose_ends_on_its_transition_past_a_loop_or_the_pause() {
    const ROWS: Tables = Tables {
        ints: &[
            (crate::tables::anim_base::ID, "TransitionTo", 10, 11),
            (crate::tables::anim_base::ID, "TransitionTo", 20, 21),
            (crate::tables::anim_base::ID, "Type", 21, 1),
            (crate::tables::anim_base::ID, "TransitionTo", 21, 22),
            (crate::tables::anim_base::ID, "TransitionTo", 40, 41),
            (crate::tables::anim_base::ID, "Type", 41, 1),
        ],
        ..Tables::NONE
    };
    struct Case {
        case: &'static str,
        row: i32,
        end: i32,
    }
    #[rustfmt::skip]
    let cases: [Case; 4] = [
        Case { case: "its TransitionTo", row: 10, end: 11 },
        Case { case: "once more past a loop", row: 20, end: 22 },
        Case { case: "no TransitionTo: the pause", row: 30, end: PAUSE_ROW },
        Case { case: "a loop with none after it: the pause", row: 40, end: PAUSE_ROW },
    ];
    let (w, c) = listing(Vec::new());
    for Case { case, row, end } in cases {
        assert_eq!(pose_end_row(&w, &ROWS, c, row), end, "{case}");
    }
    // The holder's model has the clip of row 21 in a tree whose node plays once, though its Type says it loops: whether
    // it loops is the holder's (`CCObject::IsAnimationLooping` 0x00695390, the tree's flag before the table), so the
    // pose ends on it.
    struct OnceNode;
    impl Data for OnceNode {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            Data::m2da_int(&ROWS, table, column, row, file)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::tables::anim_base::ID && column == "AnimName").then(|| format!("anim{row}"))
        }
        fn clip_loops(&self, _: &crate::animation::trees::TreeSet, row: i32) -> crate::animation::ClipNodeLoops {
            Some(Some(row != 21))
        }
    }
    assert_eq!(pose_end_row(&w, &OnceNode, c, 20), 21, "the tree's node plays once");
}

/// A pose clip of the tests, begun at 10.0 s.
fn clip(impacts: &[(f32, &str)], length: f32, repeat: bool) -> PoseClip {
    PoseClip::new(
        impacts.iter().map(|&(t, s)| (t, s.to_owned())).collect(),
        length,
        repeat,
        10.0,
    )
}

/// While a pose's clip plays, the execute-effect sub-action shall raise each of its ability impacts once as its time
/// passes, once a cycle for a loop and none past a one-shot's end. [ANIMATION_EVENT_ABILITY_IMPACT (7) of Werewolf
/// A's Overwhelm enter, 3.567 s, and loop, 1.1 s, as the game's files have them; #262]
#[test]
fn a_pose_clip_raises_each_impact_once_as_it_passes() {
    let enter = [
        (0.0, ""),
        (0.6, ""),
        (1.43, "|PlayHit"),
        (1.9, "|PlayHit"),
        (2.53, ""),
        (3.13, ""),
    ];
    let mut c = clip(&enter, 3.567, false);
    assert_eq!(
        c.passed(10.0),
        [""],
        "the first tick, at its start, gives the one at 0 s"
    );
    let mut count = 1;
    let mut t = 10.0;
    while t < 15.0 {
        t += 1.0 / 60.0;
        count += c.passed(t).len();
    }
    assert_eq!(count, 6, "a one-shot's events once, none after its end");
    let mut l = clip(&[(0.27, "|PlayHit"), (0.77, "|PlayHit")], 1.1, true);
    let mut count = 0;
    let mut t = 10.0;
    while t < 10.0 + 3.3 - 1e-3 {
        count += l.passed(t).len();
        t += 1.0 / 30.0;
    }
    assert_eq!(count, 6, "three cycles of the loop, two each");
    let mut l = clip(&[(0.27, ""), (0.77, "")], 1.1, true);
    assert_eq!(l.passed(10.0 + 2.2).len(), 4, "a long frame passes several at once");
}

/// When a save writes a creature's execute-effect command, the execute-effect sub-action shall write its sub-action 51
/// as ints [type, 0, 0, 0, 0, ability], object 3 the creator, flags 1 and 3 set for a raised death, and none with
/// nothing shown. [SubAction::Write 0x00743C70; CSSubActionHandler::ExecuteEffect 0x007AAC10, 0x007AB3D4, 0x007AB3F8; a
/// vanilla save of the elven ruins' skeletons]
#[test]
fn a_saved_execute_effect_holds_the_sub_action_of_the_shown_effect() {
    let mut w = World::default();
    let c = idle(&mut w);
    assert!(execute_effect_subaction(&w, c).is_none(), "nothing shown: none");
    let shown = EffectData {
        ability: CONE_USE,
        creator: c,
        ..ranked(1, 250, 997)
    };
    w.effects_mut(c).unwrap().push(shown);
    let sub = execute_effect_subaction(&w, c).expect("a feign death shows");
    assert_eq!(sub.kind, SUBACTION_EXECUTE_EFFECT);
    assert_eq!(sub.data.ints(), [FEIGN_DEATH, 0, 0, 0, 0, CONE_USE]);
    assert_eq!(sub.data.flags().iter().map(|f| *f != 0).collect::<Vec<_>>(), [false; 4]);
    assert_eq!(sub.data.objects()[3], c);
    // A death: its flags clear until DEATH is raised, then [0, 1, 0, 1].
    let mut w = World::default();
    let c = idle(&mut w);
    let death = EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        ..ranked(1, 999, 0)
    };
    w.effects_mut(c).unwrap().push(death);
    assert_eq!(
        execute_effect_subaction(&w, c)
            .unwrap()
            .data
            .flags()
            .iter()
            .map(|f| *f != 0)
            .collect::<Vec<_>>(),
        [false; 4],
        "a death not raised yet"
    );
    let e = &mut w.effects_mut(c).unwrap()[0];
    e.engine.set(crate::game::effects::death::DEATH_RAISED_MARK, 1);
    let raised = execute_effect_subaction(&w, c)
        .unwrap()
        .data
        .flags()
        .iter()
        .map(|f| *f != 0)
        .collect::<Vec<_>>();
    assert_eq!(raised, [false, true, false, true], "a raised death");
    // A command begun: its record takes the shown effect's type in int 0, whatever the command's own int 0
    // (`Commands::ExecuteEffectStart` 0x00742B70, `SetInteger(0, 0)` at 0x00742BE4).
    let mut w = World::default();
    let c = idle(&mut w);
    w.effects_mut(c).unwrap().push(ranked(1, 250, 997));
    w.add_command(
        c,
        CommandData {
            ints: vec![5],
            ..command(EXECUTE_EFFECT)
        },
    );
    w.start_next(c, &crate::game::NoTables);
    let subs = executing_effect_subactions(&w, c).expect("a 32 under way");
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].kind, SUBACTION_EXECUTE_EFFECT);
    assert_eq!(
        subs[0].data.ints().first(),
        Some(&FEIGN_DEATH),
        "the shown effect's type"
    );
}

// The replay of the top's animation at a release.

/// Animation rows for the replay: `Type` bit 0 marks a loop, `TransitionTo` links a row to the next; `tree` is what the
/// creature's own tree says of every clip, none where it has none.
struct ChainRows {
    tree: Option<bool>,
}

/// Fixture: a row that loops; one-shots two, five and six steps from their loop; one whose TransitionTo leads to row 0,
/// which the table marks looping; one with no TransitionTo and no loop.
const LOOPS_NOW: i32 = 700;
const TWO_STEPS: i32 = 710;
const FIVE_STEPS: i32 = 720;
const SIX_STEPS: i32 = 730;
const TO_ZERO: i32 = 740;
const DEAD_END: i32 = 750;

impl Data for ChainRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != crate::tables::anim_base::ID {
            return None;
        }
        match (column, row) {
            ("Type", LOOPS_NOW | 712 | 725 | 736 | 0) => Some(1),
            ("Type", _) => Some(0),
            ("TransitionTo", 710 | 711) => Some(row + 1),
            ("TransitionTo", 720..=724) => Some(row + 1),
            ("TransitionTo", 730..=735) => Some(row + 1),
            ("TransitionTo", TO_ZERO) => Some(0),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == crate::tables::anim_base::ID && column == "AnimName").then(|| format!("anim{row}"))
    }
    fn clip_loops(&self, _: &crate::animation::trees::TreeSet, _: i32) -> crate::animation::ClipNodeLoops {
        self.tree.map(Some)
    }
}

/// What the replay plays on a creature listing `effects`, with `data`.
fn replay(effects: Vec<EffectData>, data: &dyn Data, play_pause: bool) -> Option<i32> {
    let (mut w, c) = listing(effects);
    rule(&mut w, Some(data), |f| {
        crate::game::effects::animation::replay_effect_animation(f.game.world, f.game.tables, c, play_pause)
    })
    .0
}

/// One case of a replay: the effects listed, what the tree says of every clip, and the row played.
struct ReplayCase {
    case: &'static str,
    effects: Vec<EffectData>,
    tree: Option<bool>,
    played: Option<i32>,
}

/// When a conversation or a cut releases a creature, the execute-effect sub-action shall immediately have the host play
/// its top's animation followed along TransitionTo to a looping row within 5 steps, else nothing.
/// [CCObject::ReplayEffectAnimation 0x006964D0: 0x006964F2 to 0x00696512, `MOV EBX, 0x5`; GetTopEffectAnimation
/// 0x0079F240; IsAnimationLooping 0x00695390; the release 0x007F2B22]
#[test]
fn a_release_replays_the_top_animation_followed_to_its_loop() {
    #[rustfmt::skip]
    let cases = [
        ReplayCase { case: "a top that loops, as it is", effects: vec![ranked(1, LOOPS_NOW, 5)], tree: None, played: Some(LOOPS_NOW) },
        ReplayCase { case: "a one-shot two steps from its loop", effects: vec![ranked(1, TWO_STEPS, 5)], tree: None, played: Some(712) },
        ReplayCase { case: "five steps reach the loop", effects: vec![ranked(1, FIVE_STEPS, 5)], tree: None, played: Some(725) },
        ReplayCase { case: "six steps do not: nothing", effects: vec![ranked(1, SIX_STEPS, 5)], tree: None, played: None },
        ReplayCase { case: "a chain to row 0: nothing", effects: vec![ranked(1, TO_ZERO, 5)], tree: None, played: None },
        ReplayCase { case: "a chain ending on no loop: nothing", effects: vec![ranked(1, DEAD_END, 5)], tree: None, played: None },
        ReplayCase { case: "the top's, not the latest's", effects: vec![ranked(1, LOOPS_NOW, 9), ranked(2, TWO_STEPS, 1)], tree: None, played: Some(LOOPS_NOW) },
        ReplayCase { case: "the tree says the first row loops", effects: vec![ranked(1, TWO_STEPS, 5)], tree: Some(true), played: Some(TWO_STEPS) },
        ReplayCase { case: "the tree says no row loops", effects: vec![ranked(1, LOOPS_NOW, 5)], tree: Some(false), played: None },
    ];
    for ReplayCase {
        case,
        effects,
        tree,
        played,
    } in cases
    {
        assert_eq!(replay(effects, &ChainRows { tree }, false), played, "{case}");
    }
    // A paralysis on top has its stored animation replayed, not the 0 sub-action 51 shows for one.
    let paralysis = EffectData {
        kind: TYPE_PARALYZE,
        ..ranked(1, LOOP_ROW, PARALYZE_PRIORITY)
    };
    assert_eq!(
        replay(vec![paralysis], &ANIM_ROWS, false),
        Some(LOOP_ROW),
        "a paralysis' stored animation"
    );
    // A death's Die goes on to Dead, the loop.
    let death = EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        animation: 250,
        ..Default::default()
    };
    assert_eq!(replay(vec![death], &DEATH_STATES, false), Some(3), "Die on to Dead");
}

/// If a released creature has no top effect animation, then the execute-effect sub-action shall immediately have the
/// host play the pause only when the release asks for it, and nothing otherwise. [ReplayEffectAnimation 0x006964D0:
/// 0x00696551, 0x00696558 to 0x0069657E; GetTopEffectAnimation 0x0079F240 answering 0 at 0x0079F24C and 0x0079F257]
#[test]
fn with_no_top_animation_a_release_plays_the_pause_only_when_asked() {
    struct Case {
        case: &'static str,
        effects: Vec<EffectData>,
        asked: bool,
        played: Option<i32>,
    }
    #[rustfmt::skip]
    let cases: [Case; 6] = [
        Case { case: "no effect, not asked", effects: vec![], asked: false, played: None },
        Case { case: "no effect, asked", effects: vec![], asked: true, played: Some(PAUSE_ROW) },
        Case { case: "an effect that does not rank, not asked", effects: vec![ranked(1, LOOP_ROW, 0)], asked: false, played: None },
        Case { case: "an effect that does not rank, asked", effects: vec![ranked(1, LOOP_ROW, 0)], asked: true, played: Some(PAUSE_ROW) },
        Case { case: "a top whose chain ends on no loop, asked", effects: vec![ranked(1, DEAD_END, 5)], asked: true, played: None },
        Case { case: "a top whose chain reaches row 0, asked", effects: vec![ranked(1, TO_ZERO, 5)], asked: true, played: None },
    ];
    for Case {
        case,
        effects,
        asked,
        played,
    } in cases
    {
        assert_eq!(replay(effects, &ChainRows { tree: None }, asked), played, "{case}");
    }
    assert_eq!(
        replay(vec![], &DEATH_STATES, true),
        Some(PAUSE_ROW),
        "the death's rows, asked"
    );
}

// The resume's tail.

/// A creature listing the knockdown permanent, ranked and animated where asked, its resume run with the
/// looping row 148: the world after.
fn resumed(animated_top: bool, invalid: bool, queued: bool) -> (World, u32) {
    let mut w = World::default();
    let c = drawn(&mut w, "");
    let mut knock = held(KNOCKDOWN, DURATION_PERMANENT, 0, c, FIRST_ID);
    if animated_top {
        knock.animation = 148;
        knock.priority = 981;
    }
    knock.invalid = invalid;
    *w.effects_mut(c).unwrap() = vec![knock].into();
    if queued {
        w.orders_mut(c).unwrap().commands.push_back(execute_effect_command());
    }
    resume(&mut w, Some(&LOOPS), c);
    (w, c)
}

/// When an object's effects are resumed, the execute-effect sub-action shall immediately hand the host its top effect's
/// animation followed to its loop, and nothing, not the pause, without one. [CCObject::ResumeEffects 0x006978F0:
/// ReplayEffectAnimation(0) at 0x00697904, `PUSH 0x0` at 0x00697900]
#[test]
fn a_resume_replays_the_top_animation_without_the_pause() {
    let (w, c) = resumed(true, false, false);
    assert_eq!(
        w.told::<crate::game::effects::suspend::EffectAnimationReplay>(),
        [EffectAnimationReplay { object: c, row: 148 }],
        "a top with a looping animation"
    );
    let (w, _) = resumed(false, false, false);
    assert!(
        w.told::<crate::game::effects::suspend::EffectAnimationReplay>()
            .is_empty(),
        "no top animation: not the pause"
    );
    let mut w = World::default();
    let bare = drawn(&mut w, "");
    resume(&mut w, Some(&LOOPS), bare);
    assert!(
        w.told::<crate::game::effects::suspend::EffectAnimationReplay>()
            .is_empty(),
        "no effect at all"
    );
    assert_eq!(execute_effects(&w, bare), 0, "no effect at all: no command");
}

/// When an object's effects are resumed, the execute-effect sub-action shall queue its top's execute-effect command
/// after the apply's own, whether the top is valid or not and without looking for one queued. [ResumeEffects
/// 0x006978F0: the apply at 0x006978FE, then 0x0069790F to 0x0069791F]
#[test]
fn a_resume_queues_the_tops_execute_effect_after_the_apply_without_looking() {
    struct Case {
        case: &'static str,
        invalid: bool,
        queued: bool,
        count: usize,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a valid top: the apply's and the tail's", invalid: false, queued: false, count: 2 },
        Case { case: "an invalid top, one queued: the tail's beside it", invalid: true, queued: true, count: 2 },
    ];
    for Case {
        case,
        invalid,
        queued,
        count,
    } in cases
    {
        let (w, c) = resumed(true, invalid, queued);
        assert_eq!(execute_effects(&w, c), count, "{case}");
    }
}

// The paralysis.

/// When a paralysis is applied, the effects manager shall immediately give it the rank 998, whatever priority it
/// carried. [ApplyParalyze 0x007A05B0, 0x007A05D0]
#[test]
fn a_paralysis_ranks_998() {
    for (case, priority) in [("carried 0", 0), ("carried 5", 5), ("carried 999", 999)] {
        let e = EffectData {
            priority,
            duration_ms: 5000,
            ..held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 0, FIRST_ID)
        };
        let (w, c) = held_paralysis(e);
        let listed = &list_of(&w, c)[0];
        assert_eq!(listed.priority, PARALYZE_PRIORITY, "{case}");
        assert_eq!(animation_priority(listed), PARALYZE_PRIORITY, "{case}");
    }
}

/// When a paralysis is applied, the effects manager shall immediately set its flags to 0xFF, whatever it carried.
/// [ApplyParalyze 0x007A05B0, 0x007A05C9]
#[test]
fn a_paralysis_flags_are_all_set_in_the_low_byte() {
    for (case, carried) in [("carried 0", 0), ("carried 1", 1), ("carried 0x100", 0x100)] {
        let e = EffectData {
            flags: carried,
            duration_ms: 5000,
            ..held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 0, FIRST_ID)
        };
        let (w, c) = held_paralysis(e);
        assert_eq!(list_of(&w, c)[0].flags, PARALYZE_FLAGS, "{case}");
    }
}

/// When a paralysis that carried priority 0 is applied, the execute-effect sub-action shall immediately queue one
/// execute-effect command for it. [ApplyParalyze 0x007A05B0: the slot 0x1C call at 0x007A05E4 after the priority is
/// written]
#[test]
fn a_paralysis_queues_its_execute_effect() {
    let e = EffectData {
        duration_ms: 5000,
        ..held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, 0, FIRST_ID)
    };
    let (w, c) = held_paralysis(e);
    assert!(animation_queued(&w, c));
    assert_eq!(execute_effects(&w, c), 1);
}

/// When a paralysis is applied, the effects manager shall immediately list it valid for its duration and never run
/// APPLY_EFFECT. [ApplyParalyze 0x007A05B0 answering 0 at 0x007A05E7; AddEffect 0x007A1920]
#[test]
fn a_paralysis_stands_with_no_apply_effect() {
    let mut w = World::default();
    w.clock_mut().now = 2.0;
    let c = drawn(&mut w, "keeper");
    let e = EffectData {
        duration_ms: 5000,
        ..held(TYPE_PARALYZE, DURATION_TEMPORARY, 0, c, FIRST_ID)
    };
    let told = rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, e)
    })
    .1;
    assert!(!told.contains(&EVENT_APPLY.to_string()), "{told:?}");
    let listed = &list_of(&w, c)[0];
    assert!(!listed.invalid);
    assert_eq!((listed.duration_ms, listed.elapsed_ms), (5000, 0));
}

// The sync pair.

/// effects.gda (m2da 136).
const TABLE_EFFECTS: i32 = 136;
/// The ogre's grab and the giant spider's overwhelm, the two sync abilities of [`PAIR_ROWS`]; an ability with a sync row
/// and no `Distance`; an ability with no sync row.
const GRAB: i32 = 90036;
const OVERWHELM: i32 = 90133;
const NO_DISTANCE: i32 = 90200;
const NOT_SYNC: i32 = 90037;
/// What the grab's row allows between the two (its `Distance`).
const GRAB_REACH: f32 = 2.33;
/// An appearance row whose `OverrideTree` names a tree, one whose `OverrideTree` is empty, and the grab's dwarf offset.
const TREE_APPEARANCE: i32 = 40;
const EMPTY_TREE_APPEARANCE: i32 = 41;
const GRAB_DWARF_OFFSET: f32 = 1.4;
/// A dwarf offset a holder's record holds before a start.
const HELD_OFFSET: f32 = 2.0;
/// The engine integer 0's value by which a half asks that its holder be taken out of the others' way (0x006B92D4).
const UNCOLLIDE: i32 = 1;
/// The ids of the pair's tests: the attacker's half, the victim's half, the effect the victim shows.
const ATTACKERS: i32 = 10;
const VICTIMS: i32 = 20;
const SHOWN_ID: i32 = 30;
/// An id no object of the world has.
const GONE: u32 = 999;

/// effects.gda's `Priority` and `Animation` of the grabs, the overwhelms and the knockdown; the sync abilities' rows; the
/// two appearance rows.
const PAIR_ROWS: Tables = Tables {
    ints: &[
        (TABLE_EFFECTS, "Priority", TYPE_GRABBED, 989),
        (TABLE_EFFECTS, "Priority", TYPE_GRABBING, 990),
        (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMED, 10),
        (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMING, 10),
        (TABLE_EFFECTS, "Priority", KNOCKDOWN, 981),
        (TABLE_EFFECTS, "Animation", TYPE_GRABBED, 2012),
        (TABLE_EFFECTS, "Animation", TYPE_GRABBING, 2009),
        (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMED, 2055),
        (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMING, 2019),
        (TABLE_EFFECTS, "Animation", KNOCKDOWN, 148),
    ],
    floats: &[
        (TABLE_SYNC_ABILITIES, "Percentage", GRAB, 0.001),
        (TABLE_SYNC_ABILITIES, "Distance", GRAB, GRAB_REACH),
        (TABLE_SYNC_ABILITIES, COLUMN_DWARF_OFFSET, GRAB, GRAB_DWARF_OFFSET),
        (TABLE_SYNC_ABILITIES, "Percentage", OVERWHELM, 0.1),
        (TABLE_SYNC_ABILITIES, "Distance", OVERWHELM, 2.1),
        (TABLE_SYNC_ABILITIES, "Percentage", NO_DISTANCE, 0.1),
    ],
    strings: &[
        (crate::TABLE_APPEARANCE, "OverrideTree", TREE_APPEARANCE, "sync_tree"),
        (crate::TABLE_APPEARANCE, "OverrideTree", EMPTY_TREE_APPEARANCE, ""),
    ],
};

/// A half as it is made (`ReadEffectRow` 0x00A650C0): its animation and priority from effects.gda's row for its type,
/// permanent, by `creator` through `ability`, naming `victim` in its object 1.
fn half(id: i32, kind: i32, creator: u32, ability: i32, victim: u32) -> EffectData {
    EffectData {
        id,
        kind,
        creator,
        ability,
        duration_type: DURATION_PERMANENT,
        animation: PAIR_ROWS.m2da_int(TABLE_EFFECTS, "Animation", kind, "").unwrap_or(0),
        priority: PAIR_ROWS.m2da_int(TABLE_EFFECTS, "Priority", kind, "").unwrap_or(0),
        script: DataArrays::from(Lists {
            objects: vec![OBJECT_INVALID, victim],
            ..Lists::default()
        }),
        ..EffectData::default()
    }
}

/// A death of the duration type given whose script integer 0 is the value given.
fn sync_death(id: i32, script_int_0: i32, duration_type: i32) -> EffectData {
    EffectData {
        id,
        kind: TYPE_DEATH,
        duration_type,
        script: DataArrays::from(Lists {
            ints: vec![script_int_0],
            ..Lists::default()
        }),
        ..EffectData::default()
    }
}

/// A creature at a place, its script the one that prints each effect event it is told.
fn pair_creature(w: &mut World, at: Vec3) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", 0, at);
    w.script_state_mut(c).unwrap().script = "keeper".into();
    c
}

/// Runs a step with the pair's tables and the scripts: the effect events the creatures' scripts were told, applies
/// first.
fn events_told(w: &mut World, step: impl FnOnce(&mut Functions<'_>)) -> Vec<i32> {
    let ((), log) = rule(w, Some(&PAIR_ROWS), step);
    [EVENT_APPLY, EVENT_REMOVE]
        .into_iter()
        .flat_map(|event| {
            log.iter()
                .filter(move |line| **line == event.to_string())
                .map(move |_| event)
        })
        .collect()
}

/// Whether the creature holds a valid effect of the id.
fn holds(w: &World, creature: u32, id: i32) -> bool {
    list_of(w, creature).valid().any(|e| e.id == id)
}

/// How many sweeps the creature's controller counts for, the constructor's 1 where it was never set.
fn controller_counts(w: &World, creature: u32) -> Option<i32> {
    Some(w.creature_data(creature).controller.interaction_count)
}

/// Whether the creature is placed by its root motion alone.
fn placed_by_root_motion(w: &World, creature: u32) -> bool {
    w.place(creature).unwrap().placement.manual
}

/// What the effect's start took and has not given back, as (clip, tree, controller).
fn taken(e: &EffectData) -> (bool, bool, bool) {
    (e.took(Taken::Clip), e.took(Taken::Tree), e.took(Taken::Controller))
}

/// When the effects manager asks whether an effect is sync, the sync pairs shall answer yes for a death whose script
/// int 0 is above 0, or a ranked animated effect whose ability's sync row has a Percentage above 0.
/// [CGameEffect::IsSync 0x00A653D0]
#[test]
fn which_effects_are_sync() {
    let no_animation = EffectData {
        animation: 0,
        ..half(1, TYPE_GRABBING, 1, GRAB, 2)
    };
    let no_rank = EffectData {
        priority: 0,
        ..half(1, TYPE_GRABBING, 1, GRAB, 2)
    };
    struct Case {
        case: &'static str,
        e: EffectData,
        sync: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 8] = [
        Case { case: "a grab's half, whose ability has a sync row", e: half(1, TYPE_GRABBING, 1, GRAB, 2), sync: true },
        Case { case: "a knockdown made by no ability", e: half(1, KNOCKDOWN, 1, 0, 2), sync: false },
        Case { case: "a knockdown made by the grab's ability", e: half(1, KNOCKDOWN, 1, GRAB, 2), sync: true },
        Case { case: "a half of an ability with no sync row", e: half(1, TYPE_GRABBING, 1, NOT_SYNC, 2), sync: false },
        Case { case: "an effect with no animation", e: no_animation, sync: false },
        Case { case: "an effect whose animation does not rank", e: no_rank, sync: false },
        Case { case: "a death whose script integer 0 is above 0", e: sync_death(1, 1, DURATION_PERMANENT), sync: true },
        Case { case: "a death whose script integer 0 is 0", e: sync_death(1, 0, DURATION_PERMANENT), sync: false },
    ];
    for Case { case, e, sync } in cases {
        assert_eq!(is_sync(&PAIR_ROWS, &e), sync, "{case}");
    }
}

/// When the effects manager asks a sync effect's partner, the sync pairs shall answer the creature its object 1 names
/// for the holder's own half, and its creator for the other. [CGameEffect::SyncPartner 0x0079F510, IsHolderCreator
/// 0x0079F4F0]
#[test]
fn a_sync_effects_partner_is_the_named_creature_or_the_creator() {
    let (attacker, victim) = (1, 2);
    let names_none = EffectData {
        script: DataArrays::default(),
        ..half(1, TYPE_GRABBING, attacker, GRAB, victim)
    };
    struct Case {
        case: &'static str,
        holder: u32,
        e: EffectData,
        other: u32,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "the attacker's own half: its victim", holder: attacker, e: half(1, TYPE_GRABBING, attacker, GRAB, victim), other: victim },
        Case { case: "the victim's half: its maker", holder: victim, e: half(1, TYPE_GRABBED, attacker, GRAB, victim), other: attacker },
        Case { case: "the attacker's half naming none", holder: attacker, e: names_none, other: OBJECT_INVALID },
    ];
    for Case { case, holder, e, other } in cases {
        assert_eq!(partner(holder, &e), other, "{case}");
    }
}

/// What the attacker and the victim hold before a half is handed over.
#[derive(Clone, Copy)]
enum Held {
    /// The attacker holds its half of the grab; the victim nothing.
    AttackerHalf,
    /// The same, and the victim holds an effect whose animation ranks at the priority given.
    VictimShows(i32),
    /// The attacker's half is an equipped effect.
    AttackerHalfEquipped,
    /// The attacker holds a grab's half made by another creature through the ability, and one it made through another.
    AttackerHoldsOthers,
    /// The victim holds its half; the attacker nothing.
    VictimHalf,
}

/// One case of a half handed over: what is held, the metres apart, whether the victim's half is handed (else the
/// attacker's), whether it stands, whether the other's half holds after, and the events the scripts are told.
struct Handover {
    case: &'static str,
    held: Held,
    apart: f32,
    to_victim: bool,
    stands: bool,
    other_holds: bool,
    told: &'static [i32],
}

/// Fixture: two creatures within the grab's reach, and a little more than a metre past it.
const NEAR: f32 = 2.0;
const FAR: f32 = GRAB_REACH + 1.07;

#[rustfmt::skip]
const HANDOVERS: [Handover; 11] = [
    Handover { case: "within reach, outranked by nothing", held: Held::AttackerHalf, apart: NEAR, to_victim: true, stands: true, other_holds: true, told: &[EVENT_APPLY] },
    Handover { case: "a victim knocked down (981) is grabbed", held: Held::VictimShows(981), apart: NEAR, to_victim: true, stands: true, other_holds: true, told: &[EVENT_APPLY] },
    Handover { case: "a victim showing an effect as high", held: Held::VictimShows(989), apart: NEAR, to_victim: true, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "a victim showing an effect higher", held: Held::VictimShows(995), apart: NEAR, to_victim: true, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "past the distance and a metre", held: Held::AttackerHalf, apart: FAR, to_victim: true, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "within the distance and a metre", held: Held::AttackerHalf, apart: GRAB_REACH + 0.93, to_victim: true, stands: true, other_holds: true, told: &[EVENT_APPLY] },
    Handover { case: "outranked and too far: the rank first", held: Held::VictimShows(989), apart: FAR, to_victim: true, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "the attacker's own half too far", held: Held::VictimHalf, apart: FAR, to_victim: false, stands: false, other_holds: false, told: &[EVENT_REMOVE] },
    Handover { case: "the attacker's own half within reach", held: Held::VictimHalf, apart: NEAR, to_victim: false, stands: true, other_holds: true, told: &[EVENT_APPLY] },
    Handover { case: "an equipped other half is spared", held: Held::AttackerHalfEquipped, apart: FAR, to_victim: true, stands: false, other_holds: true, told: &[] },
    Handover { case: "only the ability's effects by its creator go", held: Held::AttackerHoldsOthers, apart: FAR, to_victim: true, stands: false, other_holds: true, told: &[] },
];

/// What a hand-over left: whether the half stands and is listed, whether the other's half holds, whether the attacker's
/// half of the other ability holds, and the events told.
struct HandedOver {
    stands: bool,
    listed: bool,
    other_holds: bool,
    other_ability_holds: bool,
    told: Vec<i32>,
}

/// An ogre and its victim `apart` metres apart holding what `held` says, and one half handed to its holder as the
/// effects manager adds it.
fn hand_over(held: Held, apart: f32, to_victim: bool) -> HandedOver {
    let mut w = World::default();
    let ogre = pair_creature(&mut w, Vec3::ZERO);
    let victim = pair_creature(&mut w, Vec3::new(0.0, apart, 0.0));
    let third = pair_creature(&mut w, Vec3::ZERO);
    let attackers_half = half(ATTACKERS, TYPE_GRABBING, ogre, GRAB, victim);
    let victims_half = half(VICTIMS, TYPE_GRABBED, ogre, GRAB, victim);
    let (ogre_holds, victim_holds) = match held {
        Held::AttackerHalf => (vec![attackers_half.clone()], vec![]),
        Held::VictimShows(priority) => (
            vec![attackers_half.clone()],
            vec![EffectData {
                priority,
                ..half(SHOWN_ID, KNOCKDOWN, third, 0, OBJECT_INVALID)
            }],
        ),
        Held::AttackerHalfEquipped => (
            vec![EffectData {
                duration_type: DURATION_EQUIPPED,
                ..attackers_half.clone()
            }],
            vec![],
        ),
        Held::AttackerHoldsOthers => (
            vec![
                EffectData {
                    creator: third,
                    ..attackers_half.clone()
                },
                EffectData {
                    id: ATTACKERS + 1,
                    ability: OVERWHELM,
                    ..attackers_half.clone()
                },
            ],
            vec![],
        ),
        Held::VictimHalf => (vec![], vec![victims_half.clone()]),
    };
    *w.effects_mut(ogre).unwrap() = ogre_holds.into();
    *w.effects_mut(victim).unwrap() = victim_holds.into();
    let (holder, handed, other, others) = if to_victim {
        (victim, victims_half, ogre, ATTACKERS)
    } else {
        (ogre, attackers_half, victim, VICTIMS)
    };
    let id = handed.id;
    let told = events_told(&mut w, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, holder, handed)
    });
    HandedOver {
        stands: holds(&w, holder, id),
        listed: list_of(&w, holder).with_invalid().iter().any(|e| e.id == id),
        other_holds: holds(&w, other, others),
        other_ability_holds: holds(&w, ogre, ATTACKERS + 1),
        told,
    }
}

/// A spider holding its overwhelming as its top and its prey the overwhelmed, the prey's effects applied again with the
/// holder told: the world, the spider, the prey and what the scripts printed.
fn applied_again_outranking_itself() -> (World, u32, u32, Vec<String>) {
    let mut w = World::default();
    let spider = drawn(&mut w, "keeper");
    let prey = drawn(&mut w, "keeper");
    w.effects_mut(spider).unwrap().push(EffectData {
        priority: 10,
        animation: 2019,
        ..held(TYPE_OVERWHELMING, DURATION_PERMANENT, OVERWHELM, spider, 2)
    });
    w.effects_mut(prey).unwrap().push(EffectData {
        priority: 10,
        animation: 2055,
        ..held(TYPE_OVERWHELMED, DURATION_PERMANENT, OVERWHELM, spider, 1)
    });
    let log = rule(&mut w, Some(&SYNC_ROWS), |f| {
        crate::game::effects::suspend::apply_all_effects(&mut f.game, prey, Notify::Told)
    })
    .1;
    (w, spider, prey, log)
}

/// If a sync half is applied under a top that ranks as high, or past its ability's Distance and 1 m from its partner,
/// then the effects manager shall immediately list it invalid, telling no script. [ApplyEffect 0x007A0E30: the `JL` at 0x007A0F67, the slack 0x00ADE218 added at 0x007A1083, 0x007A1089]
#[test]
fn a_sync_half_outranked_or_too_far_is_refused() {
    for Handover {
        case,
        held,
        apart,
        to_victim,
        stands,
        ..
    } in HANDOVERS
    {
        let after = hand_over(held, apart, to_victim);
        assert_eq!(after.stands, stands, "{case}");
        assert!(after.listed, "{case}: listed either way");
    }
    // Never too far: an ability with no Distance, a partner that is no object, an ability with no sync row, an engine
    // type (0x007A0EFB, 0x007A101A, 0x007A1053, 0x007A105B); and without the tables nothing is sync.
    let mut w = World::default();
    let ogre = pair_creature(&mut w, Vec3::ZERO);
    let victim = pair_creature(&mut w, Vec3::new(0.0, 9.0, 0.0));
    let engine_type = EffectData {
        kind: TYPE_PARALYZE,
        ..half(4, TYPE_GRABBED, ogre, GRAB, victim)
    };
    let never = [
        (
            "an ability with no Distance",
            half(1, TYPE_GRABBED, ogre, NO_DISTANCE, victim),
        ),
        ("a partner that is no object", half(2, TYPE_GRABBED, GONE, GRAB, victim)),
        (
            "an ability with no sync row",
            half(3, TYPE_GRABBED, ogre, NOT_SYNC, victim),
        ),
        ("an engine type", engine_type),
    ];
    for (case, handed) in never {
        let id = handed.id;
        *w.effects_mut(victim).unwrap() = Vec::new().into();
        events_told(&mut w, |f| {
            crate::game::effects::life::hold_effect(&mut f.game, victim, handed)
        });
        assert!(holds(&w, victim, id), "never too far: {case}");
    }
    *w.effects_mut(victim).unwrap() = Vec::new().into();
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, victim, half(5, TYPE_GRABBED, ogre, GRAB, victim))
    });
    assert!(holds(&w, victim, 5), "never too far: no tables");
    // Through a script: the overwhelmed on a prey knocked down, within reach, then too far (3.2 m against 2.1 + 1.0).
    let mut w = World::default();
    let spider = drawn(&mut w, "keeper");
    let prey = drawn(&mut w, "keeper");
    w.place_mut(prey).unwrap().position = Vec3::new(0.0, 2.0, 0.0);
    apply_sync(&mut w, spider, spider, TYPE_OVERWHELMING, prey, DURATION_TEMPORARY);
    apply_by(
        &mut w,
        Some(&SYNC_ROWS),
        spider,
        prey,
        KNOCKDOWN,
        DURATION_TEMPORARY,
        5.0,
    );
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert!(
        effect_on(&w, prey).iter().all(|e| e.kind != TYPE_OVERWHELMED),
        "outranked by the knockdown"
    );
    w.effects_mut(prey).unwrap().clear();
    apply_sync(&mut w, spider, spider, TYPE_OVERWHELMING, prey, DURATION_TEMPORARY);
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert!(
        effect_on(&w, prey).iter().any(|e| e.kind == TYPE_OVERWHELMED),
        "within reach: it stands"
    );
    w.effects_mut(prey).unwrap().clear();
    w.place_mut(prey).unwrap().position = Vec3::new(0.0, 3.2, 0.0);
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert!(effect_on(&w, prey).is_empty(), "too far");
    // A listed top applied again is compared with itself: refused, no APPLY_EFFECT.
    let (w, _, prey, log) = applied_again_outranking_itself();
    assert!(log.iter().all(|l| l != &EVENT_APPLY.to_string()), "{log:?}");
    assert!(list_of(&w, prey)[0].invalid, "a listed top applied again");
}

/// When the effects manager refuses a sync half, the sync pairs shall immediately end the valid other half of its
/// ability and creator: on the creator when outranked, on the partner when too far. [ApplyEffect 0x007A0E30: 0x007A0F7C
/// and 0x007A0FCC, 0x007A104A and 0x007A10E4; RemoveMatchingEffects 0x007A0C90 with AbilityIs and CreatorIs]
#[test]
fn a_refused_sync_half_ends_the_other_half() {
    for Handover {
        case,
        held,
        apart,
        to_victim,
        other_holds,
        told,
        ..
    } in HANDOVERS
    {
        let after = hand_over(held, apart, to_victim);
        assert_eq!(after.other_holds, other_holds, "{case}: the other's half");
        assert_eq!(after.told, told, "{case}: the scripts");
        if matches!(held, Held::AttackerHoldsOthers) {
            assert!(after.other_ability_holds, "{case}: the other ability's");
        }
    }
    // Through a script: the spider's overwhelming applied too far from its prey ends the prey's overwhelmed.
    let data = Fixture::default().tables(
        TableRows::default()
            .int(136, "Priority", TYPE_OVERWHELMED, 10)
            .int(136, "Priority", TYPE_OVERWHELMING, 10)
            .int(136, "Animation", TYPE_OVERWHELMED, 2055)
            .int(136, "Animation", TYPE_OVERWHELMING, 2019)
            .float(101, "Percentage", OVERWHELM, 0.1)
            .float(101, "Distance", OVERWHELM, 2.1),
    );
    let sync = |w: &mut World, spider: u32, target: u32, kind: i32, prey: u32, duration_type: i32| {
        let e = made(w, Some(&data), spider, kind);
        let e = set(
            w,
            spider,
            crate::scripting::commands::names::SET_EFFECT_OBJECT,
            e,
            1,
            Value::Object(prey),
        );
        let args = [
            Value::Int(duration_type),
            e,
            Value::Object(target),
            Value::Float(10.0),
            Value::Object(spider),
            Value::Int(OVERWHELM),
        ];
        cmd(w, Some(&data), spider, ENGINE_APPLY_EFFECT_ON_OBJECT, &args);
    };
    let (mut w, area) = world();
    let spider = creature(&mut w, area, 0, Vec3::ZERO);
    let prey = creature(&mut w, area, 0, Vec3::new(0.0, 2.0, 0.0));
    sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert_eq!(
        listed(&w, prey),
        [(TYPE_OVERWHELMED, false)],
        "within Distance and a metre"
    );
    w.place_mut(prey).unwrap().position = Vec3::new(0.0, 3.2, 0.0);
    sync(&mut w, spider, spider, TYPE_OVERWHELMING, prey, DURATION_TEMPORARY);
    assert_eq!(listed(&w, spider), [(TYPE_OVERWHELMING, true)], "refused");
    assert_eq!(listed(&w, prey), [(TYPE_OVERWHELMED, true)], "the partner's half ended");
    // The spider's own half goes when the prey's is refused for being outranked.
    let mut w = World::default();
    let spider = drawn(&mut w, "keeper");
    let prey = drawn(&mut w, "keeper");
    w.place_mut(prey).unwrap().position = Vec3::new(0.0, 2.0, 0.0);
    apply_sync(&mut w, spider, spider, TYPE_OVERWHELMING, prey, DURATION_TEMPORARY);
    apply_by(
        &mut w,
        Some(&SYNC_ROWS),
        spider,
        prey,
        KNOCKDOWN,
        DURATION_TEMPORARY,
        5.0,
    );
    apply_sync(&mut w, spider, prey, TYPE_OVERWHELMED, prey, DURATION_PERMANENT);
    assert!(effect_on(&w, spider).is_empty(), "outranked: the maker's half ended");
    let (w, spider, _, _) = applied_again_outranking_itself();
    assert!(
        effect_on(&w, spider).iter().all(|e| e.kind != TYPE_OVERWHELMING),
        "a listed top applied again"
    );
}

/// What stands in the way of a start.
#[derive(Clone, Copy)]
enum Way {
    Clear,
    /// It lists an effect whose animation ranks at the priority given.
    Shows(i32),
    /// It lists a death-duration effect, which ranks 999 whatever it stores.
    ShowsADeath,
    /// It lists an effect that stores a priority and has no animation.
    ListsOneThatDoesNotRank,
    /// It has the command of the type under way, and a deathblow queued behind it.
    CarriesOut(i32),
    /// It has a deathblow queued and no command begun.
    DeathblowQueued,
    /// It is no object of the world.
    Missing,
}

/// One case of a start: what stands in the way, the half's ability and rank (its row's where none), whether the
/// holder's script is told, and whether its body is taken.
struct StartCase {
    case: &'static str,
    way: Way,
    ability: i32,
    rank: Option<i32>,
    told: bool,
    started: bool,
}

/// When a sync half that stands is applied with its holder told, the sync pairs shall immediately take its body for the
/// clip unless a top ranks higher, the half is not sync or a deathblow is under way.
/// [EffectsHolder::TryStartEffectAnimation 0x0079F180: 0x0079F193, 0x0079F1B6, 0x0079F1D0; IsNotDeathblowing
/// 0x006953C0; the notify byte at 0x007A12AE]
#[test]
fn a_standing_sync_half_takes_its_holders_body_at_once() {
    #[rustfmt::skip]
    let cases = [
        StartCase { case: "on an idle holder", way: Way::Clear, ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "not while applied again quietly", way: Way::Clear, ability: GRAB, rank: None, told: false, started: false },
        StartCase { case: "not for an effect that is not sync", way: Way::Clear, ability: NOT_SYNC, rank: None, told: true, started: false },
        StartCase { case: "not for a holder that is no object", way: Way::Missing, ability: GRAB, rank: None, told: true, started: false },
        StartCase { case: "not under an effect that ranks higher", way: Way::Shows(990), ability: GRAB, rank: None, told: true, started: false },
        StartCase { case: "under one that ranks the same", way: Way::Shows(989), ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "under one that ranks lower", way: Way::Shows(981), ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "not under a death", way: Way::ShowsADeath, ability: GRAB, rank: None, told: true, started: false },
        StartCase { case: "a half ranking 999 under a death", way: Way::ShowsADeath, ability: GRAB, rank: Some(DEATH_PRIORITY), told: true, started: true },
        StartCase { case: "one that does not rank is no top", way: Way::ListsOneThatDoesNotRank, ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "not while it carries out a deathblow", way: Way::CarriesOut(DEATHBLOW), ability: GRAB, rank: None, told: true, started: false },
        StartCase { case: "a deathblow queued and not begun", way: Way::DeathblowQueued, ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "an attack under way, a deathblow behind", way: Way::CarriesOut(ATTACK), ability: GRAB, rank: None, told: true, started: true },
        StartCase { case: "a wait under way", way: Way::CarriesOut(WAIT), ability: GRAB, rank: None, told: true, started: true },
    ];
    for StartCase {
        case,
        way,
        ability,
        rank,
        told,
        started,
    } in cases
    {
        let mut w = World::default();
        let ogre = pair_creature(&mut w, Vec3::ZERO);
        let victim = pair_creature(&mut w, Vec3::ZERO);
        let mut holder = victim;
        let shown = |priority: i32, animation: i32| EffectData {
            priority,
            animation,
            ..half(SHOWN_ID, KNOCKDOWN, ogre, 0, OBJECT_INVALID)
        };
        match way {
            Way::Clear => {}
            Way::Shows(priority) => w.effects_mut(victim).unwrap().push(shown(priority, 148)),
            Way::ShowsADeath => w.effects_mut(victim).unwrap().push(EffectData {
                duration_type: DURATION_DEATH,
                ..shown(0, 148)
            }),
            Way::ListsOneThatDoesNotRank => w.effects_mut(victim).unwrap().push(shown(995, 0)),
            Way::CarriesOut(kind) => {
                let o = w.orders_mut(victim).unwrap();
                o.current = Some(command(kind));
                o.commands.push_back(command(DEATHBLOW));
            }
            Way::DeathblowQueued => w.orders_mut(victim).unwrap().commands.push_back(command(DEATHBLOW)),
            Way::Missing => holder = GONE,
        }
        let mut e = half(VICTIMS, TYPE_GRABBED, ogre, ability, victim);
        if let Some(priority) = rank {
            e.priority = priority;
        }
        let notify = if told { Notify::Told } else { Notify::Quiet };
        rule(&mut w, Some(&PAIR_ROWS), |f| {
            crate::game::effects::sync_pair::start(f.game.world, f.game.tables, holder, &mut e, notify)
        });
        assert_eq!(e.took(Taken::Clip), started, "{case}");
    }
    // A holder that is no creature: its slot 0x70 does nothing.
    let mut w = World::default();
    let ogre = pair_creature(&mut w, Vec3::ZERO);
    w.model_state_mut(ogre).unwrap().appearance = TREE_APPEARANCE;
    let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
    let mut e = half(VICTIMS, TYPE_GRABBED, ogre, GRAB, door);
    rule(&mut w, Some(&PAIR_ROWS), |f| {
        crate::game::effects::sync_pair::start(f.game.world, f.game.tables, door, &mut e, Notify::Told)
    });
    assert_eq!(taken(&e), (false, false, false), "a placeable holder");
    assert!(w.sync_requests.is_empty(), "a placeable holder");
}

/// Who made the half that is started.
#[derive(Clone, Copy)]
enum Maker {
    /// Another creature, whose appearance row is the one given.
    Creature(i32),
    /// The holder itself, whose appearance names a tree.
    Holder,
    /// A placeable whose appearance row names a tree.
    Placeable,
}

/// One case of what a start takes: who made it, its engine integers 0 and 3, and the marks (clip, tree, controller).
struct TakeCase {
    case: &'static str,
    maker: Maker,
    int0: i32,
    int3: i32,
    marks: (bool, bool, bool),
}

/// When a sync half is started on a creature, the sync pairs shall immediately mark taken the clip, the creator's sync
/// tree where it names one, and its controller where engine integer 0 is 1.
/// [CCCreature::SEffectsHolder_OnSyncEffectApplied 0x006B9170: 0x006B9217, 0x006B92C6, 0x006B92DE; GetSyncTreeName
/// 0x006A51C0]
#[test]
fn a_started_sync_half_marks_what_it_takes_of_its_holder() {
    #[rustfmt::skip]
    let cases = [
        TakeCase { case: "the clip, and a tree its maker names", maker: Maker::Creature(TREE_APPEARANCE), int0: 0, int3: 0, marks: (true, true, false) },
        TakeCase { case: "no tree of a maker naming an empty one", maker: Maker::Creature(EMPTY_TREE_APPEARANCE), int0: 0, int3: 0, marks: (true, false, false) },
        TakeCase { case: "no tree of a maker with no row", maker: Maker::Creature(0), int0: 0, int3: 0, marks: (true, false, false) },
        TakeCase { case: "no tree for the half its holder made", maker: Maker::Holder, int0: 0, int3: 0, marks: (true, false, false) },
        TakeCase { case: "no tree of a maker that is no creature", maker: Maker::Placeable, int0: 0, int3: 0, marks: (true, false, false) },
        TakeCase { case: "the controller where integer 0 is 1", maker: Maker::Creature(TREE_APPEARANCE), int0: UNCOLLIDE, int3: 0, marks: (true, true, true) },
        TakeCase { case: "not the controller for any other value", maker: Maker::Creature(0), int0: 2, int3: 0, marks: (true, false, false) },
        TakeCase { case: "the clip of a half not to be placed", maker: Maker::Creature(0), int0: 0, int3: 1, marks: (true, false, false) },
        TakeCase { case: "its own half not to be placed", maker: Maker::Holder, int0: UNCOLLIDE, int3: 1, marks: (true, false, true) },
    ];
    for TakeCase {
        case,
        maker,
        int0,
        int3,
        marks,
    } in cases
    {
        let mut w = World::default();
        let holder = pair_creature(&mut w, Vec3::ZERO);
        w.model_state_mut(holder).unwrap().appearance = TREE_APPEARANCE;
        let other = pair_creature(&mut w, Vec3::ZERO);
        let creator = match maker {
            Maker::Creature(appearance) => {
                w.model_state_mut(other).unwrap().appearance = appearance;
                other
            }
            Maker::Holder => holder,
            Maker::Placeable => {
                let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
                w.model_state_mut(door).unwrap().appearance = TREE_APPEARANCE;
                door
            }
        };
        let before = state_of(&w, holder);
        let mut e = EffectData {
            engine: DataArrays::from(Lists {
                ints: vec![int0, 0, 0, int3],
                ..Default::default()
            }),
            ..half(VICTIMS, TYPE_GRABBED, creator, GRAB, other)
        };
        rule(&mut w, Some(&PAIR_ROWS), |f| {
            crate::game::effects::sync_pair::start(f.game.world, f.game.tables, holder, &mut e, Notify::Told)
        });
        assert_eq!(taken(&e), marks, "{case}");
        if marks.2 {
            assert_eq!(controller_counts(&w, holder), Some(0), "{case}: no sweep meets it");
            assert!(
                placed_by_root_motion(&w, holder),
                "{case}: placed by its root motion alone"
            );
        } else {
            assert_eq!(state_of(&w, holder), before, "{case}: left among the others");
        }
    }
}

/// When a sync half is started on a creature, the sync pairs shall immediately stop its own root motion's easing and
/// ask the host the same, a request dropped by a host that begins the clip first. [OnSyncEffectApplied 0x006B9170:
/// 0x006B9229 to 0x006B9237, before the clip at 0x006B9251]
#[test]
fn a_started_sync_half_stops_its_holders_easing_before_the_clip() {
    let mut w = World::default();
    let holder = pair_creature(&mut w, Vec3::ZERO);
    let other = pair_creature(&mut w, Vec3::ZERO);
    w.creature_data_mut(holder).root_motion.run_without_clip();
    w.creature_data_mut(other).root_motion.run_without_clip();
    let mut grabbed = half(1, TYPE_GRABBED, other, GRAB, holder);
    rule(&mut w, Some(&PAIR_ROWS), |f| {
        crate::game::effects::sync_pair::start(f.game.world, f.game.tables, holder, &mut grabbed, Notify::Told)
    });
    assert!(
        !w.creature_data(holder).root_motion.is_lunging(),
        "the holder's lunge is over"
    );
    assert!(w.creature_data(other).root_motion.is_lunging(), "only the holder's");
    assert_eq!(
        w.sync_requests,
        [SyncRequest::ClearRootMotionFlags(holder)],
        "the host asked the same"
    );
    let mut grabbing = half(2, TYPE_GRABBING, other, GRAB, holder);
    rule(&mut w, Some(&PAIR_ROWS), |f| {
        crate::game::effects::sync_pair::start(f.game.world, f.game.tables, other, &mut grabbing, Notify::Told)
    });
    w.sync_requests.push(SyncRequest::RebaseRootMotion(holder));
    w.root_motion_replaced(holder);
    assert_eq!(
        w.sync_requests,
        [
            SyncRequest::ClearRootMotionFlags(other),
            SyncRequest::RebaseRootMotion(holder)
        ],
        "a host that begins the holder's clip first drops its request, the others stand"
    );
}

/// One case of the dwarf offset: the holder made the half, its engine integer 3, the partner is a dwarf, the offset after.
struct OffsetCase {
    case: &'static str,
    made_by_holder: bool,
    int3: i32,
    dwarf: bool,
    after: f32,
}

/// When a creature's own sync half that asks not to be placed is started, the sync pairs shall immediately set its
/// dwarf offset to the table's against a dwarf partner and to 1.0 against any other. [OnSyncEffectApplied 0x006B9170,
/// 0x006B9267 to 0x006B9291]
#[test]
fn a_makers_unplaced_half_sets_its_dwarf_offset() {
    #[rustfmt::skip]
    let cases = [
        OffsetCase { case: "its maker's, against no dwarf", made_by_holder: true, int3: 1, dwarf: false, after: 1.0 },
        OffsetCase { case: "its maker's, against a dwarf", made_by_holder: true, int3: 1, dwarf: true, after: GRAB_DWARF_OFFSET },
        OffsetCase { case: "not the other half's holder's", made_by_holder: false, int3: 1, dwarf: true, after: HELD_OFFSET },
        OffsetCase { case: "not for a half that is placed", made_by_holder: true, int3: 0, dwarf: true, after: HELD_OFFSET },
    ];
    for OffsetCase {
        case,
        made_by_holder,
        int3,
        dwarf,
        after,
    } in cases
    {
        let mut w = World::default();
        let holder = pair_creature(&mut w, Vec3::ZERO);
        let other = pair_creature(&mut w, Vec3::ZERO);
        if dwarf {
            w.model_state_mut(other).unwrap().appearance = DWARF_APPEARANCE;
        }
        w.sync_align_mut(holder).unwrap().set_dwarf_offset(HELD_OFFSET);
        let maker = if made_by_holder { holder } else { other };
        let mut e = EffectData {
            engine: DataArrays::from(Lists {
                ints: vec![0, 0, 0, int3],
                ..Default::default()
            }),
            ..half(1, TYPE_GRABBING, maker, GRAB, other)
        };
        rule(&mut w, Some(&PAIR_ROWS), |f| {
            crate::game::effects::sync_pair::start(f.game.world, f.game.tables, holder, &mut e, Notify::Told)
        });
        let offset = w.sync_align(holder).and_then(|s| s.record()).map(|r| r.dwarf_offset);
        assert_eq!(offset, Some(after), "{case}");
    }
}

/// Who made the effect that is released.
#[derive(Clone, Copy)]
enum Lender {
    /// A creature whose appearance row is the one given.
    Creature(i32),
    Placeable,
    /// No object of the world any more.
    Gone,
}

/// The host's part of a release: the tree to take off, and whether the pause is played.
type HostPart = Option<(Option<&'static str>, bool)>;

/// One case of a release: who made it, the marks before (clip, tree, controller), the host's part, the marks after,
/// the controller back, the pair let go.
struct ReleaseCase {
    case: &'static str,
    lender: Lender,
    marks: [i32; 3],
    host: HostPart,
    marks_after: [i32; 3],
    controller_back: bool,
    let_go: bool,
}

/// When a sync half is removed from a creature, the sync pairs shall immediately give back what is still marked taken,
/// in this order: the lent tree, the controller, the clip by the pause. [CCCreature::SEffectsHolder_OnSyncEffectRemoved
/// 0x006B9330: 0x006B9382 to 0x006B93CA, 0x006B9400, 0x006B940F, 0x006B944C]
#[test]
fn a_removed_sync_half_gives_back_what_it_took_in_order() {
    let tree = Some("sync_tree");
    #[rustfmt::skip]
    let cases = [
        ReleaseCase { case: "nothing marked", lender: Lender::Creature(TREE_APPEARANCE), marks: [0, 0, 0], host: None, marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "the tree, by its name", lender: Lender::Creature(TREE_APPEARANCE), marks: [0, 1, 0], host: Some((tree, false)), marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "a lender naming none now", lender: Lender::Creature(EMPTY_TREE_APPEARANCE), marks: [0, 1, 0], host: None, marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "a lender that is no creature", lender: Lender::Placeable, marks: [0, 1, 0], host: None, marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "a lender that is gone", lender: Lender::Gone, marks: [0, 1, 0], host: None, marks_after: [0, 0, 0], controller_back: false, let_go: false },
        ReleaseCase { case: "the controller, nothing for the host", lender: Lender::Gone, marks: [0, 0, 1], host: None, marks_after: [0, 0, 0], controller_back: true, let_go: false },
        ReleaseCase { case: "the clip: the pause, which lets go", lender: Lender::Gone, marks: [1, 0, 0], host: Some((None, true)), marks_after: [0, 0, 0], controller_back: false, let_go: true },
        ReleaseCase { case: "all three, one entry", lender: Lender::Creature(TREE_APPEARANCE), marks: [1, 1, 1], host: Some((tree, true)), marks_after: [0, 0, 0], controller_back: true, let_go: true },
        ReleaseCase { case: "a mark not 1 is no taking", lender: Lender::Creature(TREE_APPEARANCE), marks: [2, 2, 2], host: None, marks_after: [2, 2, 2], controller_back: false, let_go: false },
    ];
    for ReleaseCase {
        case,
        lender,
        marks,
        host,
        marks_after,
        controller_back,
        let_go,
    } in cases
    {
        let mut w = World::default();
        let holder = pair_creature(&mut w, Vec3::ZERO);
        let partner = pair_creature(&mut w, Vec3::ZERO);
        set_controller_interaction_count(&mut w, holder, 0);
        w.place_mut(holder).unwrap().placement.manual = true;
        let record = w.sync_align_mut(holder).unwrap().record_mut();
        record.creature = Some(partner);
        record.a = Some(1);
        record.b = Some(2);
        sync_align::set_rate(&mut w, holder, 0.5);
        let creator = match lender {
            Lender::Creature(appearance) => {
                w.model_state_mut(partner).unwrap().appearance = appearance;
                partner
            }
            Lender::Placeable => {
                let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
                w.model_state_mut(door).unwrap().appearance = TREE_APPEARANCE;
                door
            }
            Lender::Gone => GONE,
        };
        let mut e = EffectData {
            engine: DataArrays::from(Lists {
                flags: marks.to_vec(),
                ..Lists::default()
            }),
            ..half(VICTIMS, TYPE_GRABBED, creator, GRAB, holder)
        };
        crate::game::effects::sync_pair::release(&mut w, Some(&PAIR_ROWS), holder, &mut e);
        let expected: Vec<Released> = host
            .into_iter()
            .map(|(tree, pause)| Released {
                holder,
                tree: tree.map(str::to_owned),
                pause,
            })
            .collect();
        assert_eq!(
            w.told::<crate::game::effects::sync_pair::Released>(),
            expected,
            "{case}: the host's part"
        );
        assert_eq!(e.engine.flags(), marks_after, "{case}: the marks");
        assert_eq!(
            controller_counts(&w, holder),
            Some(i32::from(controller_back)),
            "{case}: the controller"
        );
        assert_eq!(
            placed_by_root_motion(&w, holder),
            !controller_back,
            "{case}: the placement"
        );
        assert_eq!(w.sync_rate_runs(holder), !let_go, "{case}: the pair");
    }
    // A holder that is no creature: its slot 0x74 does nothing.
    let mut w = World::default();
    let door = w.add(ObjectType::Placeable, "d", "", 0, Vec3::ZERO);
    let mut e = EffectData {
        engine: DataArrays::from(Lists {
            flags: vec![1, 0, 1],
            ..Lists::default()
        }),
        ..half(1, TYPE_GRABBED, door, GRAB, door)
    };
    crate::game::effects::sync_pair::release(&mut w, Some(&PAIR_ROWS), door, &mut e);
    assert_eq!(e.engine.flags(), [1, 0, 1], "a placeable keeps its marks");
    assert!(
        w.told::<crate::game::effects::sync_pair::Released>().is_empty(),
        "a placeable"
    );
}

/// A creature out of the others' way holding one effect of the type, its clip and controller marked taken.
fn holder_of_a_started_effect(w: &mut World, kind: i32) -> u32 {
    let holder = pair_creature(w, Vec3::ZERO);
    set_controller_interaction_count(w, holder, 0);
    w.place_mut(holder).unwrap().placement.manual = true;
    let e = EffectData {
        engine: DataArrays::from(Lists {
            flags: vec![1, 0, 1],
            ..Lists::default()
        }),
        ..half(VICTIMS, kind, holder, 0, holder)
    };
    w.effects_mut(holder).unwrap().push(e);
    holder
}

/// The host's part of a release that plays the pause and takes off no tree, where `given`.
fn pause_released(holder: u32, given: bool) -> Vec<Released> {
    given
        .then_some(Released {
            holder,
            tree: None,
            pause: true,
        })
        .into_iter()
        .collect()
}

/// When an effect of an engine type is removed, the effects manager shall never give back what a start marked taken.
/// [EffectsManager::RemoveEffect 0x007A08E0: the return at 0x007A096A before slot 0x74 at 0x007A0983]
#[test]
fn only_the_removal_of_a_scripted_type_gives_back() {
    struct Case {
        case: &'static str,
        kind: i32,
        given: bool,
        controller: i32,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a scripted type gives back", kind: TYPE_GRABBED, given: true, controller: 1 },
        Case { case: "an engine type does not", kind: TYPE_VISUAL_EFFECT, given: false, controller: 0 },
    ];
    for Case {
        case,
        kind,
        given,
        controller,
    } in cases
    {
        let mut w = World::default();
        let holder = holder_of_a_started_effect(&mut w, kind);
        rule(&mut w, None, |f| {
            crate::game::effects::life::end_effect(&mut f.game, holder, VICTIMS, Notify::Quiet)
        });
        assert_eq!(
            w.told::<crate::game::effects::sync_pair::Released>(),
            pause_released(holder, given),
            "{case}"
        );
        assert_eq!(controller_counts(&w, holder), Some(controller), "{case}");
    }
}

/// After a holder's suspension has given back a listed sync half's marks, the sync pairs shall give nothing back at a
/// second suspension. [RemoveAllEffects 0x007A1710; OnSyncEffectRemoved 0x006B9330 clears each mark it gives back]
#[test]
fn a_suspended_holders_half_is_given_back_once() {
    let mut w = World::default();
    let holder = holder_of_a_started_effect(&mut w, TYPE_GRABBED);
    rule(&mut w, None, |f| {
        crate::game::effects::suspend::remove_all_effects_keep(&mut f.game, holder)
    });
    assert_eq!(
        taken(&list_of(&w, holder)[0]),
        (false, false, false),
        "owing nothing, still listed"
    );
    assert_eq!(
        w.told::<crate::game::effects::sync_pair::Released>().len(),
        1,
        "the first suspension"
    );
    w.forget_told::<crate::game::effects::sync_pair::Released>();
    rule(&mut w, None, |f| {
        crate::game::effects::suspend::remove_all_effects_keep(&mut f.game, holder)
    });
    assert!(
        w.told::<crate::game::effects::sync_pair::Released>().is_empty(),
        "the second suspension"
    );
}

/// When the execute-effect command comes to a creature's sync half, the sync pairs shall immediately clear the lent
/// tree's mark, and for a clip that plays once also the clip's and the controller's. [CSSubActionHandler::ExecuteEffect
/// 0x007AAC10: 0x007AB169, the jump at 0x007AB19A, 0x007AB252, 0x007AB2C7]
#[test]
fn the_execute_effect_takes_over_what_the_start_took() {
    struct Case {
        case: &'static str,
        looping: bool,
        owed: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a clip played once: the removal owes nothing", looping: false, owed: false },
        Case { case: "a looping clip: the tree alone; the removal owes the rest", looping: true, owed: true },
    ];
    for Case { case, looping, owed } in cases {
        let mut w = World::default();
        let holder = holder_of_a_started_effect(&mut w, TYPE_GRABBED);
        let ogre = pair_creature(&mut w, Vec3::ZERO);
        w.model_state_mut(ogre).unwrap().appearance = TREE_APPEARANCE;
        let e = &mut w.effects_mut(holder).unwrap().list[0];
        e.creator = ogre;
        e.engine.set_flags(vec![1, 1, 1]);
        taken_over_by_its_command(&mut w, holder, TYPE_GRABBED, looping);
        assert!(!list_of(&w, holder)[0].took(Taken::Tree), "{case}: the tree");
        rule(&mut w, Some(&PAIR_ROWS), |f| {
            crate::game::effects::life::end_effect(&mut f.game, holder, VICTIMS, Notify::Quiet)
        });
        assert_eq!(
            w.told::<crate::game::effects::sync_pair::Released>(),
            pause_released(holder, owed),
            "{case}: the host's part"
        );
        assert_eq!(
            controller_counts(&w, holder),
            Some(i32::from(owed)),
            "{case}: the controller"
        );
    }
}

/// When a holder is deactivated, set down elsewhere or made to jump, the effects holder shall immediately end each sync
/// effect it holds but those of the death, innate and equipped durations. [EffectsHolder::RemoveSyncEffects
/// 0x007A0DC0, called at 0x00698E3A, 0x00655643, 0x007A3F48, 0x007A42AD]
#[test]
fn a_holder_moved_elsewhere_loses_its_sync_effects() {
    let grab = |id: i32, ability: i32, duration_type: i32| EffectData {
        duration_type,
        ..half(id, TYPE_GRABBED, 1, ability, 2)
    };
    struct Case {
        case: &'static str,
        effects: Vec<EffectData>,
        kept: Vec<i32>,
    }
    let cases: [Case; 4] = [
        Case {
            case: "every sync effect goes, temporary or permanent",
            effects: vec![grab(1, GRAB, DURATION_TEMPORARY), grab(2, GRAB, DURATION_PERMANENT)],
            kept: vec![],
        },
        Case {
            case: "an effect that is not sync stays",
            effects: vec![grab(1, NOT_SYNC, DURATION_TEMPORARY), grab(2, GRAB, DURATION_TEMPORARY)],
            kept: vec![1],
        },
        Case {
            case: "the death's, innate and equipped durations are spared",
            effects: vec![
                grab(1, GRAB, DURATION_DEATH),
                grab(2, GRAB, DURATION_INNATE),
                grab(3, GRAB, DURATION_EQUIPPED),
                grab(4, GRAB, DURATION_TEMPORARY),
            ],
            kept: vec![1, 2, 3],
        },
        Case {
            case: "a sync death not of the death's duration goes, one not sync stays",
            effects: vec![
                sync_death(1, 1, DURATION_TEMPORARY),
                sync_death(2, 0, DURATION_TEMPORARY),
            ],
            kept: vec![2],
        },
    ];
    for Case { case, effects, kept } in cases {
        let mut w = World::default();
        let c = pair_creature(&mut w, Vec3::ZERO);
        *w.effects_mut(c).unwrap() = effects.into();
        rule(&mut w, Some(&PAIR_ROWS), |f| {
            crate::game::effects::sync_pair::remove_sync_effects(&mut f.game, c)
        });
        let valid: Vec<i32> = list_of(&w, c).valid().map(|e| e.id).collect();
        assert_eq!(valid, kept, "{case}");
    }
}

// The set-up and rows these requirements alone use.

/// ApplyEffectOnObject(duration type, SetEffectObject(Effect(kind), 1, victim), target, duration, OBJECT_SELF, ability).
fn apply_sync(world: &mut World, caller: u32, target: u32, kind: i32, victim: u32, duration_type: i32) -> Vec<String> {
    let ops = vec![
        Op::Const(Value::Int(90133)),
        Op::Const(Value::Object(caller)),
        Op::Const(Value::Float(10.0)),
        Op::Const(Value::Object(target)),
        Op::Const(Value::Object(victim)),
        Op::Const(Value::Int(1)),
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: EFFECT,
            args: 1,
        },
        Op::Action {
            command: crate::scripting::commands::names::SET_EFFECT_OBJECT,
            args: 3,
        },
        Op::Const(Value::Int(duration_type)),
        Op::Action {
            command: ENGINE_APPLY_EFFECT_ON_OBJECT,
            args: 6,
        },
        Op::Retn,
    ];
    run(world, Some(&SYNC_ROWS), caller, ops).1
}

/// effects.gda's knockdown (priority 981, animation 148) and damage rows; the clip of row 148 is 7/6 s in appearance 27's tree
/// (Eluvian read it on the Harrowing's demon) and 1.367 s in the others'.
const KNOCKDOWN_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (136, "Priority", 1014, 981),
        (136, "Animation", 1014, 148),
        // The stun: priority 1, the looping 'dazed' (anim_base 271, Type 1).
        (136, "Priority", 1027, 1),
        (136, "Animation", 1027, 271),
        (0, "Type", 271, 1),
        (104, "Type", 148, 4096),
    ],
    ..crate::test_support::Tables::NONE
};

/// The clips of [`KNOCKDOWN_ROWS`]'s row 148.
fn knockdown_clips() -> crate::test_support::Clips {
    crate::test_support::Clips::default()
        .length(27, 148, 7.0 / 6.0)
        .length(crate::test_support::ANY, 148, 1.367)
}

fn knockdown_rows() -> crate::test_support::Fixture {
    crate::test_support::Fixture::default()
        .tables(crate::test_support::TableRows::default().with(&KNOCKDOWN_ROWS))
        .clips(knockdown_clips())
}

/// effects.gda's EFFECT_TYPE_OVERWHELMING (1043: Priority 10, Animation 2019 `talent_overwhelm`, a one-shot of 3.567 s in
/// the shadow werewolf's tree, `c_shka.tal_ovlm_en_w`) beside the knockdown's and the stun's rows.
const OVERWHELMING: i32 = 1043;

/// The overwhelming effect's rows after `first`'s, then the knockdown's and the stun's.
fn overwhelm_tables(first: crate::test_support::TableRows) -> crate::test_support::TableRows {
    first
        .int(136, "Priority", OVERWHELMING, 10)
        .int(136, "Animation", OVERWHELMING, 2019)
        .int(104, "Type", 2019, 4096)
        .with(&KNOCKDOWN_ROWS)
}

fn overwhelm_rows() -> crate::test_support::Fixture {
    let mut clips = crate::test_support::Clips::default().length(crate::test_support::ANY, 2019, 3.567);
    clips.0.extend(knockdown_clips().0);
    crate::test_support::Fixture::default()
        .tables(overwhelm_tables(crate::test_support::TableRows::default()))
        .clips(clips)
}

/// effects.gda's EFFECT_TYPE_CONECASTING (1030: Priority 2, Animation 258 `ua_dcast_loop`, anim_base Type 4097: a loop;
/// read in the GOG install through Eluvian's GetM2DAInt, 2026-10-30).
fn cone_rows() -> crate::test_support::Fixture {
    crate::test_support::Fixture::default()
        .tables(
            crate::test_support::TableRows::default()
                .int(136, "Priority", 1030, 2)
                .int(136, "Animation", 1030, 258)
                .int(0, "Type", 258, 4097),
        )
        .clips(crate::test_support::Clips::default().length(crate::test_support::ANY, crate::test_support::ANY, 0.8))
}

/// The animation table's rows the first tick of a death reads: Die (250) and Dead (3) of one lying state, Dead looping, Die
/// going on to it; the pause (1) of none, and a row (10) of state 1.
const DEATH_STATES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (0, "State", 250, 2),
        (0, "State", 3, 2),
        (0, "State", 10, 1),
        (0, "Type", 3, 1),
        (0, "TransitionTo", 250, 3),
    ],
    ..crate::test_support::Tables::NONE
};

/// Looping animation rows for `ReplayEffectAnimation`: the Animations table's `Type` bit 0 (worksheet 0, `AnimTypeHasFlag`
/// 0x005CA610).
const LOOPS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(0, "Type", 148, 1)],
    ..crate::test_support::Tables::NONE
};

/// How many ExecuteEffect commands an object has, current or queued.
fn execute_effects(world: &World, object: u32) -> usize {
    world
        .orders(object)
        .unwrap()
        .current
        .iter()
        .chain(world.orders(object).unwrap().commands.iter())
        .filter(|x| x.kind == EXECUTE_EFFECT)
        .count()
}

/// A paralysis held as `hold_effect` (`EffectsManager::AddEffect` 0x007A1920) lists it, after the handler's apply.
fn held_paralysis(e: EffectData) -> (World, u32) {
    let mut world = World::default();
    let c = drawn(&mut world, "");
    rule(&mut world, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, e)
    });
    (world, c)
}

/// An effect of a scripted type (1014) with an animation row and `priority`, as `GetAnimationPriority` (0x00A65380) reads it.
fn animated(duration_type: i32, priority: i32) -> EffectData {
    EffectData {
        animation: 148,
        priority,
        ..held(1014, duration_type, 0, OBJECT_INVALID, FIRST_ID)
    }
}

/// An ExecuteEffect (32), static, so a hard clear leaves it.
fn execute_effect_command() -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..Default::default()
    }
}

/// The holder's slot 0x1C (`QueueEffectAnimation` 0x006977C0) for `e` on `object`.
fn queue_effect_animation(world: &mut World, object: u32, e: &EffectData) {
    rule(world, None, |f| {
        crate::game::effects::animation::execute_effect(&mut f.game, object, e)
    });
}
