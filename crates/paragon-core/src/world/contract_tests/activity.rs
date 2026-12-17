//! An object made active or inactive: by a script's SetObjectActive, with or without an animation and a visual effect,
//! and by the object's own SetActive, with what each change hides, shows, ends and asks.

use super::*;
use crate::ai::ai_level::ai_level;
use crate::game::commands::{PLAY_ANIMATION, WAIT};
use crate::gui::GameMode;

/// The visual effect row a script hands SetObjectActive.
const VFX: i32 = 1533;
/// The animations whose clips [`activation_clip_lengths`] gives: the wisps' row 1 (3.3 s) and the rage demon's 648
/// (4.1667 s).
const WISPS: i32 = 1;
const DEMON: i32 = 648;
/// An animation no clip length is given for.
const ANY_CLIP: i32 = 5;

#[derive(Debug)]
struct Plain {
    name: &'static str,
    active_before: bool,
    asked: bool,
    animation: i32,
    outranked: bool,
}

/// When a script asks SetObjectActive with no animation to play, the object shall immediately have the activity asked,
/// adding no effect and queuing no command but, on an activation, the ExecuteEffect its resumed effects queue for the
/// top animation effect it holds. [`SETOBJECTACTIVE` 0x006618B0: the `JNZ` at 0x00661996, the `JG` at 0x006619CB, the
/// `JZ` at 0x00661A95, slot 0x140 at 0x006619BB and 0x00661B40; `CCObject::SetActive` 0x00698CD0 calls
/// `ResumeEffects` 0x006978F0 at 0x00698E22, which ends in `QueueExecuteEffect` of `GetTopAnimationEffect`]
#[test]
fn set_object_active_without_an_animation_changes_the_activity_at_once() {
    #[rustfmt::skip]
    let rows = [
        Plain { name: "activated, no animation", active_before: false, asked: true, animation: 0, outranked: false },
        Plain { name: "activated, its animation outranked", active_before: false, asked: true, animation: WISPS, outranked: true },
        Plain { name: "already active, with an animation", active_before: true, asked: true, animation: WISPS, outranked: false },
        Plain { name: "deactivated, no animation", active_before: true, asked: false, animation: 0, outranked: false },
        Plain { name: "deactivated, its animation outranked", active_before: true, asked: false, animation: ANY_CLIP, outranked: true },
        Plain { name: "already inactive, with an animation", active_before: false, asked: false, animation: ANY_CLIP, outranked: false },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, "c", Vec3::ZERO);
        active_byte(&mut w, c, row.active_before);
        if row.outranked {
            // An effect whose animation (priority 998, a paralysis's) is the top one (`GetTopEffectAnimationPriority`
            // 0x0079F270).
            let paralysis = crate::game::effects::EffectData {
                kind: 2,
                priority: 998,
                ..Default::default()
            };
            holding_effect(&mut w, c, paralysis);
        }
        let held = effects_of(&w, c).len();
        set_object_active(&mut w, c, row.asked, row.animation, VFX);
        assert_eq!(activity(&w, c).0, row.asked, "{}", row.name);
        assert!(!activity(&w, c).1, "{}: nothing pending", row.name);
        let resumed = row.asked && !row.active_before && row.outranked;
        let queued: Vec<i32> = commands(&w, c).iter().map(|(kind, _)| *kind).collect();
        let expected: &[i32] = if resumed {
            &[crate::game::commands::EXECUTE_EFFECT]
        } else {
            &[]
        };
        assert_eq!(queued, expected, "{}", row.name);
        assert_eq!(effects_of(&w, c).len(), held, "{}: no effect added", row.name);
        assert!(activation_clips(&mut w).is_empty(), "{}: no clip", row.name);
    }
}

#[derive(Debug)]
struct Animated {
    name: &'static str,
    animation: i32,
    wait_seconds: f32,
}

/// When a script activates an object with an animation to play, the object shall immediately hand the host the clip and
/// queue in front a static Wait of its whole ms less a truncated fifth. [`SETOBJECTACTIVE` 0x006618B0: slot 0xB0 at
/// 0x006619F0, `Animation::BlendLength` 0x00694FE0, the `SUB` at 0x00661A28]
#[test]
fn an_animated_activation_plays_the_clip_and_waits_it_out_less_its_blend() {
    #[rustfmt::skip]
    let rows = [
        Animated { name: "the wisps: 3300 ms less 660", animation: WISPS, wait_seconds: 2.64 },
        Animated { name: "the demon: 4166 ms less 833", animation: DEMON, wait_seconds: 3.333 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, "c", Vec3::ZERO);
        active_byte(&mut w, c, false);
        queued_command(&mut w, c, WAIT, false);
        set_object_active(&mut w, c, true, row.animation, 0);
        assert_eq!(activation_clips(&mut w), [(c, row.animation)], "{}", row.name);
        let wait = front_command(&w, c);
        assert_eq!((wait.kind, wait.is_static), (WAIT, true), "{}", row.name);
        assert!(
            (wait.ints[0] as f32 / 1000.0 - row.wait_seconds).abs() < 1e-3,
            "{}: {}",
            row.name,
            wait.floats[0]
        );
        assert_eq!(commands(&w, c).len(), 2, "{}: in front of what was queued", row.name);
        assert!(activity(&w, c).0, "{}", row.name);
    }
}

/// When a script deactivates an object with an animation to play, the object shall immediately queue in front a static
/// PlayAnimation of it, the object active, pending and not interactive until it ends. [`SETOBJECTACTIVE` 0x006618B0,
/// 0x00661B01..0x00661B25]
#[test]
fn an_animated_deactivation_plays_the_animation_before_the_object_goes() {
    for kind in [ObjectType::Creature, ObjectType::Placeable] {
        let (mut w, area) = world();
        let o = object(&mut w, area, kind, "o", Vec3::ZERO);
        active_byte(&mut w, o, true);
        set_object_active(&mut w, o, false, ANY_CLIP, 0);
        let play = front_command(&w, o);
        assert_eq!((play.kind, play.is_static), (PLAY_ANIMATION, true), "{kind:?}");
        assert_eq!(play.ints.first(), Some(&ANY_CLIP), "{kind:?}");
        assert_eq!(
            activity(&w, o),
            (true, true, false),
            "{kind:?}: active, pending, not interactive"
        );
    }
}

/// If a script activates an object whose deactivation is pending, then the object shall immediately free its commands
/// that are not static and be active with nothing pending. [`SETOBJECTACTIVE` 0x006618B0: `ClearAllCommands(1, 1)` at
/// 0x006619AA, 0x0073C985; slot 0x140(1)]
#[test]
fn an_activation_ends_a_pending_deactivation() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    set_object_active(&mut w, c, false, ANY_CLIP, 0);
    queued_command(&mut w, c, WAIT, false);
    set_object_active(&mut w, c, true, 0, 0);
    assert_eq!(commands(&w, c), [(PLAY_ANIMATION, true)], "the plain Wait freed");
    assert!(activity(&w, c).0);
    assert!(!activity(&w, c).1);
}

#[derive(Debug)]
struct Vfx {
    name: &'static str,
    activate: bool,
    animation: i32,
    effect_ms: Option<i32>,
}

/// When SetObjectActive is given an animation and a visual effect row, the object shall immediately add a type-4 visual
/// effect of the row, created by itself, for the clip's whole ms, and create its visual for both activation and
/// deactivation (#524: fixing vanilla `SETOBJECTACTIVE` 0x006618B0 setting `deactivationPending` before `AddEffect`,
/// which suppressed the deactivation visual in `EffectsManager::ApplyEffect` 0x007A0E30). [`SETOBJECTACTIVE`
/// 0x006618B0: the animation's test at 0x00661B52, 0x00661B42..0x00661BD6; `GetLengthMs` 0x00A38F0B, whose product
/// the game thread's 24-bit x87 rounds (device flags 0x00865610): the float 3.3 s is 3300 ms]
#[test]
fn set_object_active_plays_the_visual_effect_for_the_clips_length() {
    #[rustfmt::skip]
    let rows = [
        Vfx { name: "an activation", activate: true, animation: WISPS, effect_ms: Some(3300) },
        Vfx { name: "a deactivation", activate: false, animation: WISPS, effect_ms: Some(3300) },
        Vfx { name: "an activation with no animation", activate: true, animation: 0, effect_ms: None },
        Vfx { name: "a deactivation with no animation", activate: false, animation: 0, effect_ms: None },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, "c", Vec3::ZERO);
        active_byte(&mut w, c, !row.activate);
        set_object_active(&mut w, c, row.activate, row.animation, VFX);
        let effects = effects_of(&w, c);
        let expected: Vec<_> = row
            .effect_ms
            .map(|ms| (crate::game::effects::TYPE_VISUAL_EFFECT, c, 2, vec![VFX], ms, 0))
            .into_iter()
            .collect();
        assert_eq!(effects, expected, "{}", row.name);
        let shown = w.visuals().shown();
        if row.effect_ms.is_some() {
            let effect = w.effects(c).unwrap().valid().next().expect("visual effect listed");
            assert!(effect.visual.is_made(), "{}: visual made", row.name);
            assert_eq!(effect.shown_row(), Some(VFX), "{}: visual row", row.name);
            assert_eq!(shown, [(c, effect.id, VFX)], "{}: host told to show", row.name);
        } else {
            assert!(shown.is_empty(), "{}: no visual shown", row.name);
        }
    }
}

/// When SetObjectActive(obj, FALSE, anim, vfx) runs on an active object, its deactivation visual shall be made and
/// shown to the host while the object is marked deactivating, and finishing the clip shall cleanly deactivate the
/// object and stop the visual (#524). Improvement over the exe: `SETOBJECTACTIVE` 0x006618B0 sets
/// `deactivationPending` before `AddEffect`, so `EffectsManager::ApplyEffect` 0x007A0E30 never shows the visual.
#[test]
fn set_object_active_deactivation_visual_plays_and_finishes_deactivating() {
    use crate::animation::clip_end::{AnimationDone, EndedClip, clip_done};
    use crate::animation::clip_set::Sampling;

    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    set_object_active(&mut w, c, false, WISPS, VFX);

    // Visual is created and shown to host, and the object is pending deactivation and non-interactive.
    let id = w.effects(c).unwrap().valid().next().expect("vfx listed").id;
    assert_eq!(w.visuals().shown(), [(c, id, VFX)], "deactivation visual shown");
    assert_eq!(
        activity(&w, c),
        (true, true, false),
        "active, deactivating, non-interactive"
    );
    assert_eq!(commands(&w, c), [(PLAY_ANIMATION, true)]);

    // A second deactivation call while already deactivating is a no-op (IsActive() is false).
    w.visuals_mut().forget_shown();
    set_object_active(&mut w, c, false, WISPS, VFX);
    assert!(w.visuals().shown().is_empty(), "duplicate deactivation ignored");
    assert_eq!(effects_of(&w, c).len(), 1);

    // Completing the deactivation clip deactivates the object and stops its visual cleanly.
    let done = clip_done(
        &mut functions(&mut w).game,
        c,
        EndedClip {
            row: WISPS,
            looping: false,
            sampling: Sampling::Normal,
        },
        WISPS,
    );
    assert_eq!(done, AnimationDone::Deactivated);
    assert_eq!(activity(&w, c), (false, false, false), "deactivated cleanly");
    assert!(
        w.visuals().stops().contains(&(c, id, false)),
        "deactivation visual stopped: {:?}",
        w.visuals().stops()
    );
    assert!(!w.effects(c).unwrap().valid().next().unwrap().visual.is_made());
}

/// While a deactivation clip runs, the deactivation visual effect ages for the clip's duration and expires cleanly,
/// so reactivating the object later does not replay the vanish visual (#524). Improvement over the exe (0x006618B0
/// suppresses the deactivation visual).
#[test]
fn set_object_active_deactivation_visual_expires_over_clip_length() {
    use crate::animation::clip_end::{AnimationDone, EndedClip, clip_done};
    use crate::animation::clip_set::Sampling;

    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    w.clock_mut().now = 10.0;
    w.update_object_timer(c);
    crate::game::effects::age::age_effects(&mut functions(&mut w).game, c);

    set_object_active(&mut w, c, false, WISPS, VFX);
    let id = w.effects(c).unwrap().valid().next().expect("vfx listed").id;
    assert_eq!(w.visuals().shown(), [(c, id, VFX)]);

    // First update starts the visual effect; advancing by the clip's length (3.3 s, 3300 ms) expires it.
    w.update_object_timer(c);
    crate::game::effects::age::age_effects(&mut functions(&mut w).game, c);
    assert_eq!(effects_of(&w, c).len(), 1, "still active while clip plays");
    w.clock_mut().now = 13.3;
    w.update_object_timer(c);
    crate::game::effects::age::age_effects(&mut functions(&mut w).game, c);
    assert!(effects_of(&w, c).is_empty(), "expired at clip end");
    assert!(w.visuals().stops().contains(&(c, id, false)));

    let done = clip_done(
        &mut functions(&mut w).game,
        c,
        EndedClip {
            row: WISPS,
            looping: false,
            sampling: Sampling::Normal,
        },
        WISPS,
    );
    assert_eq!(done, AnimationDone::Deactivated);
    assert_eq!(activity(&w, c), (false, false, false));

    // Reactivating later without a VFX shows nothing stale.
    w.visuals_mut().forget_shown();
    set_object_active(&mut w, c, true, 0, 0);
    assert!(activity(&w, c).0);
    assert!(w.visuals().shown().is_empty(), "no stale vanish VFX replayed");
}

/// When a script asks SetObjectActive, the object shall pop the object, bActive, nAnimation and nVFX and push nothing;
/// for an area, the module or an id of nothing it shall change nothing. [`SETOBJECTACTIVE` 0x006618B0: 0x006618E8,
/// 0x00661906, 0x00661927, 0x00661944; `GetObjectById` 0x005D5BE0 null at 0x00661961]
#[test]
fn set_object_active_pops_four_and_leaves_what_is_no_object() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    active_byte(&mut w, c, false);
    assert_eq!(set_object_active(&mut w, c, true, DEMON, 77), [Value::Int(9)]);
    assert!(front_command(&w, c).ints[0] == 3333, "the animation popped third");
    assert_eq!(effects_of(&w, c)[0].3, [77], "the vfx popped fourth");
    activation_clips(&mut w);
    let module = w.module();
    for o in [area, module] {
        let was = activity(&w, o).0;
        set_object_active(&mut w, o, !was, WISPS, VFX);
        assert_eq!(activity(&w, o).0, was, "{o:#x}");
        assert!(commands(&w, o).is_empty() && effects_of(&w, o).is_empty(), "{o:#x}");
    }
    let invalid = crate::scripting::value::OBJECT_INVALID;
    assert_eq!(set_object_active(&mut w, invalid, true, WISPS, VFX), [Value::Int(9)]);
    assert!(activation_clips(&mut w).is_empty());
}

/// When a script deactivates a creature outside the active party, the object shall immediately end its static command
/// under way, so its death under way waits for an update while active again. [`CCObject::SetActive` 0x00698CD0's
/// `ClearAllCommands(1, 1)` 0x0073C930 -> 0x0073C730; `CCCreature::SetActive` 0x006B5D90; `CCCreature::Update`
/// 0x006BE6FF]
#[test]
fn a_deactivation_ends_a_death_under_way() {
    let (mut w, area) = world();
    let ghost = creature(&mut w, area, "ghost", Vec3::ZERO);
    let other = creature(&mut w, area, "other", Vec3::ZERO);
    dying(&mut w, ghost, other);
    dying(&mut w, other, ghost);
    set_object_active(&mut w, ghost, false, 0, 0);
    assert!(!activity(&w, ghost).0);
    let waiting = [(ghost, other, None), (other, ghost, Some(0.0))];
    assert_eq!(deaths_under_way(&w), waiting);
    joins_party(&mut w, other);
    set_object_active(&mut w, other, false, 0, 0);
    assert_eq!(deaths_under_way(&w), waiting, "a party member's death goes on");
    assert_eq!((activity(&w, other).0, activity(&w, other).1), (true, false));
}

/// If the engine activates an object whose deactivation is pending, then the object shall immediately only clear the
/// mark: commands kept, no effect, picture or scene change made. [`CCObject::SetActive` 0x00698CD0:
/// 0x00698CDD-0x00698CEF]
#[test]
fn an_engine_activation_while_pending_only_clears_the_mark() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    deactivation_pending(&mut w, c);
    queued_command(&mut w, c, WAIT, false);
    activity_told(&mut w);
    effects_marked(&mut w, c);
    engine_set_active(&mut w, c, true, None);
    assert_eq!((activity(&w, c).0, activity(&w, c).1), (true, false));
    assert_eq!(commands(&w, c).len(), 1);
    assert!(shown(&w, c));
    assert!(!effects_marked(&mut w, c));
    assert!(activity_told(&mut w).is_empty());
}

/// When the engine sets an object's activity, the object shall immediately write it as asked, clear a pending
/// deactivation, and have its AI level worked out again, a call that changes nothing included. [`CCObject::SetActive`
/// 0x00698CD0: 0x00698D02, 0x00698D11, slot 0x154 at 0x00698D5A (`CCPlaceable::UpdateAILevel` 0x0074D840,
/// `CCCreature::UpdateAILevel` 0x006A53E0)]
#[test]
fn an_engine_set_active_writes_the_byte_and_works_out_the_ai_level() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    deactivation_pending(&mut w, c);
    engine_set_active(&mut w, c, false, None);
    assert_eq!((activity(&w, c).0, activity(&w, c).1), (false, false));
    let p = object(&mut w, area, ObjectType::Placeable, "p", Vec3::ZERO);
    engine_set_active(&mut w, p, false, None);
    assert_eq!(ai_level(&w, p), -1, "a placeable inactive is at -1");
    engine_set_active(&mut w, p, true, None);
    assert!(ai_level(&w, p) >= 0);
    engine_set_active(&mut w, c, true, None);
    // A living bystander in the controlled area gets level 1, with no bonus for band 3
    // (CCCreature::UpdateAILevel 0x006A53E0, AdjustAILevelForBand 0x007C49B0).
    w.set_dead_for_test(c, false);
    w.activity_mut(c).expect("the object").ai_level.level = -1;
    engine_set_active(&mut w, c, true, None);
    assert_eq!(ai_level(&w, c), 1, "worked out on a call that changes nothing");
}

/// When the engine deactivates an object, the object shall immediately hide it, whatever its kind, and hand a
/// scene-controlled one the last band. [`CCObject::SetActive` 0x00698CD0:
/// `SetVisible(0)` at 0x00698D85, slot 0x144 with 3 at 0x00698DE5, 0x00698E01]
#[test]
fn an_engine_deactivation_hides_the_object() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    let wp = object(&mut w, area, ObjectType::Waypoint, "w", Vec3::ZERO);
    for o in [c, wp] {
        assert!(shown(&w, o), "{o:#x}");
        engine_set_active(&mut w, o, false, None);
        assert!(!shown(&w, o), "{o:#x}");
    }
    assert_eq!(band(&w, c), Some(3));
}

#[derive(Debug)]
struct Shows {
    name: &'static str,
    kind: ObjectType,
    held_by_dialogue: bool,
    shown: bool,
    band_pass_asked: bool,
}

/// When the engine activates an object, the object shall immediately show it unless it is scene-controlled and not held
/// by the dialogue, and ask the band pass for a scene-controlled one. [`CCObject::SetActive` 0x00698CD0:
/// 0x00698D60-0x00698D81, `IsObjectInDialogOrCutscene` 0x005D5600, the band pass's timer at 0x00698DCF]
#[test]
fn an_engine_activation_shows_only_what_the_band_pass_does_not() {
    #[rustfmt::skip]
    let rows = [
        Shows { name: "a waypoint", kind: ObjectType::Waypoint, held_by_dialogue: false, shown: true, band_pass_asked: false },
        Shows { name: "a creature", kind: ObjectType::Creature, held_by_dialogue: false, shown: false, band_pass_asked: true },
        Shows { name: "a creature the dialogue holds", kind: ObjectType::Creature, held_by_dialogue: true, shown: true, band_pass_asked: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        let o = object(&mut w, area, row.kind, "o", Vec3::ZERO);
        active_byte(&mut w, o, true);
        engine_set_active(&mut w, o, false, None);
        band_pass_taken(&mut w);
        if row.held_by_dialogue {
            held_by_scene(&mut w, o, GameMode::Dialog);
        }
        engine_set_active(&mut w, o, true, None);
        assert_eq!(shown(&w, o), row.shown, "{}", row.name);
        assert_eq!(band_pass_asked(&w), row.band_pass_asked, "{}", row.name);
    }
}

/// When the engine deactivates an object, the object shall fade it out of the scene, drawn until its fade has ended; an
/// object loaded inactive is never drawn. [`CCObject::SetActive` 0x00698CD0 `SetVisible(0)`; `CCObject::UpdateFade`
/// 0x00695A90]
#[test]
fn a_deactivated_object_is_drawn_until_its_fade_ends() {
    let mut w = bare_world();
    band_pass_taken(&mut w);
    let here = area_of(&w, w.hero());
    let p = object(&mut w, here, ObjectType::Placeable, "p", Vec3::ZERO);
    assert!(drawn(&w, p));
    engine_set_active(&mut w, p, false, None);
    fade_frame_of(&mut w, 0.3, 0.3);
    assert!(drawn(&w, p), "still fading out");
    fade_frame_of(&mut w, 0.3, 0.3);
    fade_frame_of(&mut w, 0.0, 0.0); // 0x00695A90 unregisters on the next update at zero alpha.
    assert!(!drawn(&w, p));
    engine_set_active(&mut w, p, true, None);
    assert!(
        band_pass_asked(&w) && !drawn(&w, p),
        "the band pass shows it, not the activation"
    );
    let q = object(&mut w, here, ObjectType::Placeable, "q", Vec3::ZERO);
    // Loaded inactive from its area's file (`CCObject::ReadFields` 0x0069AAD0's Active field).
    w.set_loaded_active(q, false);
    assert!(!drawn(&w, q));
}

/// The ability whose sync row has a Percentage above 0, and one with no sync row.
const SYNC_ABILITY: i32 = 1;
const PLAIN_ABILITY: i32 = 2;
/// The sync table with one row, [`SYNC_ABILITY`]'s.
const SYNC_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    floats: &[(crate::game::sync::TABLE_SYNC_ABILITIES, "Percentage", SYNC_ABILITY, 0.5)],
    ..crate::test_support::Tables::NONE
};

/// When the engine changes an object's activity to inactive, the object shall immediately end its sync effects and free
/// its commands that are not static. [`CCObject::SetActive` 0x00698CD0: the `JZ` at 0x00698E0B, `RemoveSyncEffects`
/// 0x007A0DC0 at 0x00698E3A, `ClearAllCommands(1, 1)` at 0x00698E45; `CGameEffect::IsSync` 0x00A653D0]
#[test]
fn a_change_to_inactive_ends_the_sync_effects_and_frees_the_commands() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    holding_effect(&mut w, c, grab(1, SYNC_ABILITY));
    holding_effect(&mut w, c, grab(2, PLAIN_ABILITY));
    queued_command(&mut w, c, WAIT, false);
    queued_command(&mut w, c, WAIT, true);
    engine_set_active(&mut w, c, true, Some(&SYNC_ROWS));
    assert_eq!(effect_ids(&w, c), [1, 2], "an activation ends none");
    engine_set_active(&mut w, c, false, Some(&SYNC_ROWS));
    assert_eq!(effect_ids(&w, c), [2]);
    assert_eq!(commands(&w, c), [(WAIT, true)], "the static one kept");
    holding_effect(&mut w, c, grab(3, SYNC_ABILITY));
    queued_command(&mut w, c, WAIT, false);
    engine_set_active(&mut w, c, false, Some(&SYNC_ROWS));
    assert_eq!(effect_ids(&w, c), [2, 3], "already inactive: no tail");
    assert_eq!(commands(&w, c).len(), 2);
}

/// When the engine changes an object's activity, the object shall immediately tell the host's pictures and, to active,
/// resume its effects inside the call; a call that leaves the activity as it was shall do neither.
/// [`CCObject::SetActive` 0x00698CD0: slot 0x8C's stop, `ResumeEffects` 0x006978F0 at 0x00698E22]
#[test]
fn a_change_of_activity_is_told_and_an_activation_resumes_the_effects() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    activity_told(&mut w);
    effects_marked(&mut w, c);
    engine_set_active(&mut w, c, true, None);
    assert!(!effects_marked(&mut w, c), "no change: no resume");
    engine_set_active(&mut w, c, false, None);
    engine_set_active(&mut w, c, false, None);
    effects_marked(&mut w, c);
    engine_set_active(&mut w, c, true, None);
    assert!(effects_marked(&mut w, c), "resumed in the call");
    assert_eq!(activity_told(&mut w), [(c, false), (c, true)]);
}

/// When a script asks SetObjectActive of an active sound object in the world, deactivating shall take it out of the
/// world and stop it, its active byte, its Active and its scene left as they are, so that a later activation finds it
/// active and does nothing: it stays out until its area is put in the world again. [`SETOBJECTACTIVE` 0x006618B0: slot
/// 0x6C at 0x00661992 and 0x00661A91, slot 0x140 at 0x00661B40; `CCSoundObject::SetActive(unsigned char)` 0x007C2090,
/// never calling `CCObject::SetActive` 0x00698CD0; `CCArea::SetSoundsAndMusicActive` 0x0067C160]
#[test]
fn set_object_active_takes_a_sound_object_out_of_the_world_once() {
    let (mut w, area) = world();
    let s = w.add(ObjectType::Sound, "fire", "", area, Vec3::ZERO);
    w.set_area_sounds_in_world(area, true);
    w.sound_mut(s).unwrap().has_instance = true;
    w.sound_mut(s).unwrap().playing = true;
    activity_told(&mut w);
    let flags = |w: &World| w.sound(s).map(|x| (x.active, x.playing, x.in_world));
    set_object_active(&mut w, s, false, 0, 0);
    assert_eq!(flags(&w), Some((true, false, false)), "out and stopped, Active kept");
    assert!(activity(&w, s).0, "the active byte as it was");
    assert!(activity_told(&mut w).is_empty(), "no change of activity told");
    set_object_active(&mut w, s, true, 0, 0);
    assert_eq!(flags(&w), Some((true, false, false)), "still active: not put back");
    w.set_area_sounds_in_world(area, true);
    assert_eq!(flags(&w), Some((true, false, true)), "the area's showing puts it back");
}
