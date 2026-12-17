use super::layers::{FINISHED_WEIGHT, OVERRIDE_RISE, OVERRIDE_WEIGHT};
use super::lod::{BAND_CAP, BandCountdown, DEAD_BAND_FACTOR, MAN_SIZE, OBJECT_BAND_COST, UNMEASURED_BAND_DISTANCE};
use super::movement::{LONG_PATH_LIMIT, is_long_path};
use super::stance::{
    DRAW_ANIMATION, QUICK_SHEATHE_ANIMATION, SHEATHE_ANIMATION, UNARMED_DRAW_ANIMATION, UNARMED_SHEATHE_ANIMATION,
};
use super::*;
use crate::animation::clip_end::BLEND_START_WEIGHT;
use crate::animation::clip_set::Sampling;
use crate::animation::clip_set::WeightTween;
use crate::animation::trees::AppearanceTrees;
use crate::animation::trees::TreeSet;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::combat_data::{CombatState, WeaponStyle};
use crate::game::combat::combat_state::{ENTER, OVERLAY_DRAW, OVERLAY_SHEATHE};
use crate::game::commands::animation::{AnimationStep, Blend, PlayRows, PlayingAnimation};
use crate::game::commands::{
    ATTACK, CommandData, FLAG_RUN, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, START_CONVERSATION, USE_ABILITY,
    USE_OBJECT,
};
use crate::game::commands::{INTERACT, PLAY_ANIMATION, SUCCESSFUL};
use crate::math::Vec3;
use crate::rendering::lod_band::{BAND_PERIOD, band};
use crate::scripting::delivery::functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::test_support::{ANY, Tables, creature, set_health, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use std::collections::HashSet;

/// `CSSubActionHandler::SetWeaponState` (0x007A4F90) by its mode:
/// - a mode of 0 returns at once (0x007A4FBD `JZ 0x007a50d9`), so nothing is asked of the weapons or the trees;
/// - 0x007A4FC3-0x007A4FCA: `BL` is 1 unless the mode is 2, so 2 sheathes and every other mode draws, 3 and -1 too.
#[test]
fn set_weapon_state_mode_zero_does_nothing_two_sheathes_and_any_other_draws() {
    for (mode, wanted) in [
        (0, None),
        (2, Some(false)),
        (1, Some(true)),
        (3, Some(true)),
        (-1, Some(true)),
        (48, Some(true)),
    ] {
        assert_eq!(weapon_state_wanted(mode), wanted, "mode {mode}");
    }
}

/// `SetWeaponState` with the weapons as asked:
/// - 0x007A5099-0x007A509F: the combat flag (+0xB29) already `wanted` returns, whatever the weapon set;
/// - 0x007A50A1-0x007A50D4: the flag not as asked, a weapon set record that is not `s_weaponSetNone` returns; none
///   calls `SetCombatTrees(wanted)`, a draw's 1 and a sheathe's 0.
#[test]
fn set_weapon_state_as_asked_follows_wanted_only_with_the_flag_off_and_no_weapon_set() {
    for wanted in [true, false] {
        for has_weapon_set in [true, false] {
            assert_eq!(as_asked_trees(wanted, wanted, has_weapon_set), None);
        }
    }
    assert_eq!(as_asked_trees(false, true, true), None);
    assert_eq!(as_asked_trees(true, false, true), None);
    assert_eq!(as_asked_trees(false, true, false), Some(true));
    assert_eq!(as_asked_trees(true, false, false), Some(false));
}

/// `DrawOrSheathe` (0x007A26E0)'s skip, by the stance asked, the weapons and the upper-body overlay under way:
/// - `SetWeaponState` 0x007A5043-0x007A5092: with the overlay clear and the weapons not as asked, sub-action 48
///   goes in front with its int 0 the wanted state; `DrawOrSheathe` then runs its clip, its skip taking only where
///   the weapons already are as asked or the same half's overlay is under way, not where the other half's is;
/// - a draw with the weapons drawn, or a sheathe with them sheathed, ends at once (0x007A27DF, 0x007A27FB),
///   whatever overlay is under way;
/// - the draw is stopped by 108's weight alone (0x007A27E7), the sheathe by 109's alone (0x007A2803).
#[test]
fn draw_or_sheathe_done_at_once_where_as_asked_or_its_own_halfs_overlay_is_under_way() {
    for (draw, drawn, overlay, skipped) in [
        // Not as asked, no overlay: the draw or sheathe runs.
        (true, false, None, false),
        (false, true, None, false),
        // The other half's overlay under way does not skip it.
        (true, false, Some(OVERLAY_SHEATHE), false),
        (false, true, Some(OVERLAY_DRAW), false),
        // The same half's overlay under way does.
        (true, false, Some(OVERLAY_DRAW), true),
        (false, true, Some(OVERLAY_SHEATHE), true),
        // Already as asked, whatever the overlay.
        (true, true, None, true),
        (false, false, None, true),
        (true, true, Some(OVERLAY_SHEATHE), true),
        (false, false, Some(OVERLAY_DRAW), true),
    ] {
        assert_eq!(
            stance_already(draw, drawn, overlay),
            skipped,
            "draw {draw}, drawn {drawn}, {overlay:?}"
        );
    }
}

/// `SetWeaponState`'s overlay path:
/// - 0x007A4FEC-0x007A4FF3: the row is 108 to draw and 109 to sheathe; with no clip for it (`HasAnimation` false,
///   0x007A5002) `SetCombatTrees(wanted)` at once (0x007A5020), a creature in combat keeping that;
/// - 0x007A5025-0x007A503C: after the clip or the clipless change, a creature not in combat that draws gets
///   `SetCombatTrees(1)`; in combat (0x007A502E) or sheathing (0x007A5036) nothing more, so a played clip leaves
///   the trees;
/// - 0x007A5018: after the `PlayOverlayAnimation` call the exe jumps to 0x007A5025 and calls `IsInCombat`, with no
///   test of `AL` between; whether the clip played or was declined (its layer weighted, or not an override clip),
///   the trees are what the clip's presence (`HasAnimation`, 0x007A5000) and the combat state alone give:
///   `has_clip` is the only input from the overlay, and no played or declined input exists.
#[test]
fn set_weapon_state_overlay_path_plays_108_or_109_and_the_trees_follow() {
    assert_eq!(overlay_row(true), OVERLAY_DRAW);
    assert_eq!(overlay_row(false), OVERLAY_SHEATHE);
    for (has_clip, in_combat, wanted, trees) in [
        (false, true, true, Some(true)),
        (false, true, false, Some(false)),
        (false, false, false, Some(false)),
        (false, false, true, Some(true)),
        (true, false, true, Some(true)),
        (true, true, true, None),
        (true, false, false, None),
        (true, true, false, None),
    ] {
        let case = format!("clip {has_clip}, in combat {in_combat}, wanted {wanted}");
        assert_eq!(overlay_path_trees(has_clip, in_combat, wanted), trees, "{case}");
    }
}

/// `CCObject::FadeOutFinishedAnimation` (0x00694E90): the finished row's weight is the 0.0 handed to
/// `SetWeightById` (the `FLDZ` at 0x00694EB4), whatever weight the row had; and the answer is always true (`MOV AL,
/// 1` at 0x00694ECE), whatever `SetWeightById` answered: a row already at weight 0 is handled as one with weight
/// is.
#[test]
fn fade_out_finished_animation_sets_the_finished_row_s_weight_to_zero_and_answers_handled() {
    for weight in [1.0, 0.4, 1e-6, 0.0] {
        let mut tween = WeightTween::at(weight);
        assert!(fade_out_finished_animation(&mut tween));
        assert_eq!(tween.weight(), FINISHED_WEIGHT, "from weight {weight}");
        assert_eq!(tween.weight(), 0.0, "from weight {weight}");
    }
    let mut fading = WeightTween::at(0.5);
    fading.set_weight(1.0, 5.0);
    assert!(fade_out_finished_animation(&mut fading));
}

/// The blend is the code -1.0 (0x00AE2E00, loaded at 0x00694E9D): the weight is set at once, not faded, and a fade
/// the row was on (its rise, a BlendStart's fall at 3.0) is ended, so the weight stays at 0 as time passes.
#[test]
fn fade_out_finished_animation_is_immediate_and_ends_a_fade_under_way() {
    // Rising to 1 at the equip overlay's 3.0, a tenth of a second in.
    let mut rising = WeightTween::at(0.0);
    rising.set_weight(1.0, 3.0);
    rising.update(0.1);
    // Falling to the BlendStart's weight at 3.0.
    let mut falling = WeightTween::at(1.0);
    falling.set_weight(BLEND_START_WEIGHT, 3.0);
    falling.update(0.1);
    for mut tween in [rising, falling] {
        assert!(tween.weight() > 0.0);
        fade_out_finished_animation(&mut tween);
        assert_eq!(tween.weight(), 0.0, "at once, with no time stepped");
        assert!(tween.is_out());
        assert_eq!(tween.update(0.5), 0.0, "the fade it was on does not go on");
        assert_eq!(tween, WeightTween::at(0.0), "at rest at 0");
    }
}

/// The tables `PlayMissEvadeReaction` (0x006AAE20) reads through what it calls, a test's own: every appearance a
/// combat humanoid, base item 10 a bow (bitm_base `Type` 6) and 13 a sword (2), and the two evade rows named
/// one-shots.
const EVADE_TABLES: Tables = Tables {
    ints: &[
        (6, "Type", BOW, 6),
        (6, "Type", SWORD, 2),
        (0, "Type", EVADE_V1, 0),
        (0, "Type", EVADE_V2, 0),
        (0, "TransitionTo", EVADE_V1, 0),
        (0, "TransitionTo", EVADE_V2, 0),
    ],
    strings: &[
        (2, "CombatModelTree", ANY, "combat_humanoid"),
        (0, "AnimName", EVADE_V1, "evade"),
        (0, "AnimName", EVADE_V2, "evade"),
    ],
    ..Tables::NONE
};

/// Fixture: the base item rows of [`EVADE_TABLES`].
const BOW: i32 = 10;
const SWORD: i32 = 13;

#[test]
fn evade_facing_refuses_only_angles_greater_than_the_limit() {
    assert!(evade_faces(Vec3::ZERO, Vec3::X, Vec3::X));
    assert!(!evade_faces(Vec3::ZERO, Vec3::X, Vec3::Y));
    assert!(evade_faces(Vec3::ZERO, Vec3::X, Vec3::new(f32::NAN, 0.0, 0.0)));
}

/// `PlayMissEvadeReaction` (0x006AAE20) over [`EVADE_TABLES`], the target having Evade v1's clip.
fn evades(w: &mut World, attacker: u32, target: u32, random: impl FnOnce() -> u32) -> Option<i32> {
    let mut f = functions(w);
    f.game.tables = &EVADE_TABLES;
    play_miss_evade_reaction(&mut f.game, attacker, target, true, random)
}

/// A command of `kind` with nothing else set.
fn order(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// Puts an item of `base_item` in the creature's main hand.
fn arm(w: &mut World, creature: u32, base_item: i32) {
    let item = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    let template = crate::game::items::ItemTemplate {
        base_item,
        stack: 1,
        ..Default::default()
    };
    w.insert_part(item, crate::game::items::ItemData::of(&template));
    w.holdings_mut(creature).unwrap().equipped.insert(0, item);
}

/// A PlayAnimation's step over [`EVADE_TABLES`] on a creature with no model (`IsAnimationLooping` the table's Type
/// bit), no deactivation pending, every clip and step `seconds` long.
fn evade_step(playing: &mut PlayingAnimation, seconds: f32) -> AnimationStep {
    let length = move |_: i32| seconds;
    let loops = |a: i32| crate::animation::is_animation_looping(&EVADE_TABLES, a, None);
    let rows = PlayRows {
        length: &length,
        step_length: &length,
        loops: &loops,
        deactivating: false,
    };
    playing.step(&EVADE_TABLES, &rows)
}

/// A target at the origin facing north (+y), its attacker a metre ahead of it, in reach: what
/// `PlayMissEvadeReaction` (0x006AAE20) lets evade when the target is idle and the attacker's queue empty.
fn evade_pair() -> (World, u32, u32) {
    let (mut w, area) = world();
    let target = creature(&mut w, area, 0, Vec3::ZERO);
    w.place_mut(target).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
    let attacker = creature(&mut w, area, 0, Vec3::new(0.0, 1.0, 0.0));
    (w, attacker, target)
}

/// An odd rand() draw, so Evade v1.
const ODD: u32 = 7;

/// The target's attack at `at` with its blow set up as the front step of its list, its two hands' results as given:
/// the swing itself (sub-action 1) or, with `is_swing` false, the side turn attack (sub-action 13).
fn swinging_at(w: &mut World, target: u32, at: u32, is_swing: bool, results: [i32; 2]) {
    use crate::game::combat::attack::attack_record::{Hand, Swing};
    let hand = |result| Hand { result, ..Hand::RESET };
    let swing = crate::game::swing::SwingState {
        swing: Swing {
            hands: [hand(results[0]), hand(results[1])],
            ..Swing::default()
        },
        is_swing,
        melee: true,
        until: 1.0,
        steps: Vec::new(),
        aim_wait: None,
        shot: None,
        away: 0.0,
    };
    blow_at(w, target, at, is_swing, Some(swing));
}

/// The target's attack at `at` with its blow (a swing, else a side turn attack) the front step of its list, set up
/// as given.
fn blow_at(w: &mut World, target: u32, at: u32, is_swing: bool, swing: Option<crate::game::swing::SwingState>) {
    use crate::game::carry_out::{Entry, SubAction, SubActionList};
    use crate::game::swing::carry_out::{Strike, StrikeKind};
    let kind = if is_swing {
        StrikeKind::Swing
    } else {
        StrikeKind::TurnAttack
    };
    let attack_order = crate::game::swing::AttackOrder {
        target: at,
        ranged: None,
        spaces: 0.0,
    };
    let strike = SubAction::Strike(Box::new(Strike {
        kind,
        order: attack_order,
        swing,
    }));
    let o = w.orders_mut(target).unwrap();
    o.current = Some(order(ATTACK));
    o.sub_actions = SubActionList::of(vec![Entry::new(strike, true)]);
}

/// 0x006AAEAC: without Evade v1's clip (`HasAnimation(0xB5)`) the target does not evade.
#[test]
fn play_miss_evade_reaction_needs_the_evade_clip() {
    let (mut w, attacker, target) = evade_pair();
    let mut f = functions(&mut w);
    f.game.tables = &EVADE_TABLES;
    assert_eq!(
        play_miss_evade_reaction(&mut f.game, attacker, target, false, || ODD),
        None
    );
    assert!(w.orders(target).unwrap().commands.is_empty());
    assert_eq!(evades(&mut w, attacker, target, || ODD), Some(EVADE_V1));
}

/// 0x006AAEC6: an idle target evades only while the attacker has nothing waiting behind its command under way.
#[test]
fn play_miss_evade_reaction_idle_target_needs_the_attackers_queue_empty() {
    let (mut w, attacker, target) = evade_pair();
    w.add_command(attacker, order(ATTACK));
    assert_eq!(evades(&mut w, attacker, target, || ODD), None);
    // The command under way is not in the count.
    w.start_next(attacker, &crate::game::NoTables);
    assert_eq!(evades(&mut w, attacker, target, || ODD), Some(EVADE_V1));
}

/// 0x006AAEDB to 0x006AAEFD: a busy target evades only in its own attack's Swing sub-action (1) at this attacker,
/// whatever the attacker has queued; another command, an attack at another, an attack not yet swinging or the side
/// turn attack's clip (sub-action 37) does not.
#[test]
fn play_miss_evade_reaction_busy_target_only_in_its_swing_at_the_attacker() {
    let (mut w, attacker, target) = evade_pair();
    w.add_command(attacker, order(ATTACK));
    swinging_at(&mut w, target, attacker, true, [0, 0]);
    assert_eq!(evades(&mut w, attacker, target, || ODD), Some(EVADE_V1));

    let (mut w, attacker, target) = evade_pair();
    let area = w.place(target).unwrap().area;
    let other = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
    swinging_at(&mut w, target, other, true, [0, 0]);
    assert_eq!(evades(&mut w, attacker, target, || ODD), None);

    let (mut w, attacker, target) = evade_pair();
    blow_at(&mut w, target, attacker, true, None);
    assert_eq!(evades(&mut w, attacker, target, || ODD), None);

    let (mut w, attacker, target) = evade_pair();
    swinging_at(&mut w, target, attacker, false, [0, 0]);
    assert_eq!(evades(&mut w, attacker, target, || ODD), None);

    let (mut w, attacker, target) = evade_pair();
    swinging_at(&mut w, target, attacker, true, [0, 0]);
    w.orders_mut(target).unwrap().current = Some(order(MOVE_TO_LOCATION));
    assert_eq!(evades(&mut w, attacker, target, || ODD), None);
}

/// 0x006AAF07 to 0x006AAF0E: a swinging target that has a ranged weapon now (`HasRangedWeapon` 0x006A2AD0) does not
/// evade; one holding a sword does.
#[test]
fn play_miss_evade_reaction_not_with_a_ranged_weapon() {
    for (weapon, evade) in [(BOW, None), (SWORD, Some(EVADE_V1))] {
        let (mut w, attacker, target) = evade_pair();
        arm(&mut w, target, weapon);
        swinging_at(&mut w, target, attacker, true, [0, 0]);
        assert_eq!(evades(&mut w, attacker, target, || ODD), evade, "base item {weapon}");
    }
    // The weapon is asked of a swinging target alone: an idle one holding a bow evades.
    let (mut w, attacker, target) = evade_pair();
    arm(&mut w, target, BOW);
    assert_eq!(evades(&mut w, attacker, target, || ODD), Some(EVADE_V1));
}

/// 0x006AAF24 to 0x006AAF4E: both the swinging target's hands must be 0 (no result) or 3 (a miss); a hit on either
/// stops it.
#[test]
fn play_miss_evade_reaction_swinging_hands_no_result_or_miss() {
    for (results, evade) in [
        ([0, 0], true),
        ([RESULT_MISS, 0], true),
        ([0, RESULT_MISS], true),
        ([RESULT_MISS, RESULT_MISS], true),
        ([1, 0], false),
        ([0, 1], false),
        ([RESULT_MISS, 2], false),
    ] {
        let (mut w, attacker, target) = evade_pair();
        swinging_at(&mut w, target, attacker, true, results);
        assert_eq!(evades(&mut w, attacker, target, || ODD).is_some(), evade, "{results:?}");
    }
}

/// 0x006AAF5D: the attacker must have the target in striking reach (`InStrikingReach` 0x006A3DC0).
#[test]
fn play_miss_evade_reaction_needs_striking_reach() {
    let (mut w, attacker, target) = evade_pair();
    w.place_mut(attacker).unwrap().position = Vec3::new(0.0, 20.0, 0.0);
    assert_eq!(evades(&mut w, attacker, target, || ODD), None);
    assert!(w.orders(target).unwrap().commands.is_empty());
}

/// 0x006AAFA9: the target must face the attacker within 30 degrees on the ground; one on its own spot is at (1, 0,
/// 0).
#[test]
fn play_miss_evade_reaction_needs_the_target_facing() {
    let (mut w, attacker, target) = evade_pair();
    w.place_mut(attacker).unwrap().position = Vec3::new(0.7, 0.7, 0.0);
    assert_eq!(evades(&mut w, attacker, target, || ODD), None);
    // 20 degrees off, and well above: faced.
    let (x, y) = (20f32.to_radians().sin(), 20f32.to_radians().cos());
    w.place_mut(attacker).unwrap().position = Vec3::new(x, y, 1.0);
    assert_eq!(evades(&mut w, attacker, target, || ODD), Some(EVADE_V1));

    let (mut w, attacker, target) = evade_pair();
    w.place_mut(attacker).unwrap().position = Vec3::ZERO;
    assert_eq!(evades(&mut w, attacker, target, || ODD), None);
    w.place_mut(target).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
    assert_eq!(evades(&mut w, attacker, target, || ODD), Some(EVADE_V1));
}

/// 0x006AAFBF: rand() is drawn only once every gate has passed, and its parity picks the row: even 176, odd 181.
#[test]
fn play_miss_evade_reaction_draws_only_when_it_evades() {
    let draws = std::cell::Cell::new(0);
    let draw = |n| {
        draws.set(draws.get() + 1);
        n
    };
    let (mut w, attacker, target) = evade_pair();
    w.place_mut(attacker).unwrap().position = Vec3::new(0.0, 20.0, 0.0);
    assert_eq!(evades(&mut w, attacker, target, || draw(ODD)), None);
    w.place_mut(attacker).unwrap().position = Vec3::new(1.0, 0.0, 0.0);
    assert_eq!(evades(&mut w, attacker, target, || draw(ODD)), None);
    assert_eq!(draws.get(), 0);

    let (mut w, attacker, target) = evade_pair();
    assert_eq!(evades(&mut w, attacker, target, || draw(4)), Some(EVADE_V2));
    let (mut w, attacker, target) = evade_pair();
    assert_eq!(evades(&mut w, attacker, target, || draw(ODD)), Some(EVADE_V1));
    assert_eq!(draws.get(), 2);
}

/// 0x006AAFE0 to 0x006AB004: the evade is a PlayAnimation in front of the target's queue, not static, the queue
/// cleared first (add behaviour 2), so it is the target's one command.
#[test]
fn play_miss_evade_reaction_queues_the_row_in_front_of_a_cleared_queue() {
    let (mut w, attacker, target) = evade_pair();
    for _ in 0..2 {
        w.add_command(target, order(MOVE_TO_LOCATION));
    }
    // An idle target: its commands wait, none under way.
    assert_eq!(evades(&mut w, attacker, target, || ODD), Some(EVADE_V1));
    let o = w.orders(target).unwrap();
    let queued: Vec<(i32, bool, i32)> = o.commands.iter().map(|c| (c.kind, c.is_static, c.ints[0])).collect();
    assert_eq!(queued, [(PLAY_ANIMATION, false, EVADE_V1)]);
}

/// 0x006AAFF8 and `QueuePlayAnimation` 0x0073D1A1 to 0x0073D1CA: the command's data is the row, no loops (int 2
/// unset), no play next (flag 4 unset) and the block's default kind 1 with no tree name, so no tree changes.
#[test]
fn play_miss_evade_reaction_queues_the_row_alone() {
    let (mut w, attacker, target) = evade_pair();
    assert_eq!(evades(&mut w, attacker, target, || 4), Some(EVADE_V2));
    let command = w.orders(target).unwrap().commands.iter().next().unwrap().clone();
    // [animation, nLoops, play next, blend in, next, lead], then the tree kind.
    assert_eq!(command.ints[..7], [EVADE_V2, 0, 0, 1, 0, 0, 1]);
    assert!(command.strings.is_empty());
    assert_eq!(animation_tree_order(&command), None);
    // A one-shot: the clip once, then the command ends in success.
    let mut playing = PlayingAnimation::new(&command);
    assert!(matches!(
        evade_step(&mut playing, 0.5),
        AnimationStep::Run { play: Some(EVADE_V2), seconds, .. } if seconds == 0.5
    ));
    assert!(matches!(
        evade_step(&mut playing, 0.5),
        AnimationStep::End {
            status: SUCCESSFUL,
            play: None,
            ..
        }
    ));
}

/// 0x006AAFFC: the block's +4 of 1 is the command's data int 7, which `CSSubActionHandler::PlayAnimation`
/// (0x007A456B) plays at 3.0 where a script's blended-in command plays at 2.5.
#[test]
fn play_miss_evade_reaction_fades_the_evade_in_at_3() {
    let (mut w, attacker, target) = evade_pair();
    assert_eq!(evades(&mut w, attacker, target, || ODD), Some(EVADE_V1));
    let command = w.orders(target).unwrap().commands.iter().next().unwrap().clone();
    let first_blend = |c: &CommandData| match evade_step(&mut PlayingAnimation::new(c), 0.5) {
        AnimationStep::Run { blend, .. } => blend,
        AnimationStep::End { .. } => panic!("the clip plays"),
    };
    assert_eq!(first_blend(&command), Blend::Rate(3.0));
    let script = CommandData {
        ints: vec![EVADE_V1, 0, 0, 1],
        ..order(PLAY_ANIMATION)
    };
    assert_eq!(first_blend(&script), Blend::Rate(2.5));
}

/// 0x006AAE98: a target that is not a creature (`GetCreatureById`) does not evade.
#[test]
fn play_miss_evade_reaction_only_for_a_creature_target() {
    let (mut w, attacker, target) = evade_pair();
    let area = w.place(target).unwrap().area;
    w.place_mut(target).unwrap().position = Vec3::new(9.0, 9.0, 0.0);
    let place = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.place_mut(place).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
    let draws = std::cell::Cell::new(0);
    let draw = || {
        draws.set(draws.get() + 1);
        ODD
    };
    assert_eq!(evades(&mut w, attacker, place, draw), None);
    assert!(w.orders(place).unwrap().commands.is_empty());
    assert_eq!(evades(&mut w, attacker, 0x7F00_0001, draw), None);
    assert_eq!(draws.get(), 0);
}

/// An override clip's BlendStart (`OnAnimEventBlendStart` 0x00696BD0) fades its layer to a millionth at the
/// blend 3.0.
#[test]
fn a_layers_blend_start_fades_it_to_a_millionth_not_to_zero() {
    // An upper layer at full weight when its BlendStart comes at 0.5 s.
    let at = 0.5;
    assert_eq!(layer_weight_fading(at, true, Some(at)), OVERRIDE_WEIGHT);
    // Halfway down after a sixth of a second.
    let half = layer_weight_fading(at + 1.0 / 6.0, true, Some(at));
    assert!((half - 0.5).abs() < 1e-4, "{half}");
    // Long after: held at the floor, never 0.
    let held = layer_weight_fading(at + 10.0, true, Some(at));
    assert_eq!(held, BLEND_START_WEIGHT);
    assert_eq!(held, 1e-6);
    assert!(held > 0.0);
}

/// The faded row still has weight (1e-6, not 0), so `PlayOverlayAnimation` 0x00696B50 unforced declines it until
/// its Done (`FadeOutFinishedAnimation` 0x00694E90) takes the weight to 0 (`GetWeightById != 0.0` at 0x00696B8E).
#[test]
fn on_anim_event_blend_start_leaves_the_row_weighted_until_its_done() {
    let faded = layer_weight_fading(5.0, true, Some(0.5));
    assert_eq!(faded, BLEND_START_WEIGHT);
    assert!(!play_overlay_animation(Sampling::Override, false, faded != 0.0));
    assert!(play_overlay_animation(Sampling::Override, true, faded != 0.0));
    let mut tween = WeightTween::at(faded);
    fade_out_finished_animation(&mut tween);
    assert!(play_overlay_animation(Sampling::Override, false, tween.weight() != 0.0));
}

/// `PlayOverlayAnimation` 0x00696B50, by the clip's flags, the force byte and the row's weight:
/// - a clip its tree flags override (`GetAnimationState` 1, 0x00696B6A) is played;
/// - 0x00696B74: a clip flagged additive (`GetAnimationState` 2) is played;
/// - 0x00696B77: a normal clip (state 0) returns before the force byte is read: not played, forced or not, with
///   weight or not;
/// - 0x00696B8E: unforced, an override or additive clip whose row has weight (`GetWeightById` not 0.0) is declined;
/// - 0x00696B99: the `JP` passes only a weight equal to 0.0, so unforced the weight alone decides an override or
///   additive clip: the same clip is played without weight and declined with it;
/// - forced, the `JNZ` at 0x00696B7E jumps past the `GetWeightById` call (0x00696B89) to the play: an override or
///   additive clip with weight is played;
/// - the flags are the clip's (`Sampling::of`, AnimationIsAdditive and AnimationIsOverride), whichever wins: a clip
///   with both is played as with either (0x00A5E8F9 answers 1 before 0x00A5E913 is asked).
#[test]
fn play_overlay_animation_by_the_clips_flags_the_force_and_the_weight() {
    for (sampling, force, weighted, played) in [
        (Sampling::Override, false, false, true),
        (Sampling::Additive, false, false, true),
        (Sampling::Normal, false, false, false),
        (Sampling::Normal, false, true, false),
        (Sampling::Normal, true, false, false),
        (Sampling::Normal, true, true, false),
        (Sampling::Override, false, true, false),
        (Sampling::Additive, false, true, false),
        (Sampling::Override, true, true, true),
        (Sampling::Additive, true, true, true),
        (Sampling::of(true, true), false, false, true),
        (Sampling::of(false, false), true, false, false),
    ] {
        let case = format!("{sampling:?}, force {force}, weighted {weighted}");
        assert_eq!(play_overlay_animation(sampling, force, weighted), played, "{case}");
    }
}

/// `IsAnimationActive` 0x00694E20:
/// - row 0 has no weight (`GetWeightById` 0x00A5F817), even as the movement controller's recorded 0;
/// - the row playing in the main node has weight and is active;
/// - the overlay's row is active once begun, not at its start instant: weight strictly above 0 (0x00694E32 to
///   0x00694E3D);
/// - a row neither playing nor the overlay's has no weight.
#[test]
fn is_animation_active_0x00694e20_is_the_rows_weight() {
    for (playing, drawing, row, now, active) in [
        (Some(0), None, 0, 1.0, false),
        (Some(0), Some((0.0, 0, 0)), 0, 1.0, false),
        (Some(ENTER), None, ENTER, 1.0, true),
        (None, Some((2.0, OVERLAY_SHEATHE, 0)), OVERLAY_SHEATHE, 2.5, true),
        (None, Some((2.0, OVERLAY_SHEATHE, 0)), OVERLAY_SHEATHE, 2.0, false),
        (Some(ENTER), Some((0.0, OVERLAY_DRAW, 0)), OVERLAY_SHEATHE, 1.0, false),
        (None, None, ENTER, 1.0, false),
    ] {
        let case = format!("{playing:?} {drawing:?}, row {row} at {now}");
        assert_eq!(is_animation_active(playing, drawing, row, now), active, "{case}");
    }
}

/// A pass outside explore, or in it, outside cutscenes, with no fade time.
fn cx(explore: bool) -> PassContext {
    PassContext {
        explore,
        cutscene: false,
        dt: 0.0,
        game_dt: 0.0,
    }
}

/// `n` creatures in the hero's area of a default world.
fn creatures(n: usize) -> (World, Vec<u32>) {
    let mut w = World::default();
    let here = w.place(w.hero()).unwrap().area;
    let cs = (0..n)
        .map(|_| w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO))
        .collect();
    (w, cs)
}

/// A world with an area, the hero in it and inactive ([`world`]), and `n` creatures in the area.
fn lod_world(n: usize) -> (World, Vec<u32>) {
    let (mut w, area) = world();
    let ids = (0..n)
        .map(|_| w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO))
        .collect();
    (w, ids)
}

/// `LodManager::PutInBand` of one object at `distance`, asked for band `asked`, in a frame of no time outside
/// explore.
fn put(m: &mut LodManager, w: &mut World, id: u32, distance: f32, asked: i32) {
    m.put_in_band(&mut functions(w).game, id, distance, asked, cx(false));
}

/// `LodManager::Update` over the test's world.
fn update(
    m: &mut LodManager,
    w: &mut World,
    dt: f32,
    cx: PassContext,
    candidates: impl FnOnce(&World) -> Option<Vec<Candidate>>,
    budget_ms: u32,
    clock: &mut dyn FnMut() -> u64,
) -> bool {
    m.update(&mut functions(w).game, dt, cx, candidates, budget_ms, clock)
}

/// A clock that moves `step` ms at each reading.
fn ticking(step: u64) -> impl FnMut() -> u64 {
    let mut now = 0;
    move || {
        now += step;
        now
    }
}

fn candidate(id: u32, distance: f32, class: usize) -> Candidate {
    Candidate { id, distance, class }
}

/// Class 2 candidates, all within band 0's edge.
fn near(ids: &[u32]) -> Vec<Candidate> {
    ids.iter()
        .enumerate()
        .map(|(i, &id)| candidate(id, 1.0 + i as f32, 2))
        .collect()
}

/// The objects band 0 or 2 takes in a pass before it is full.
fn full(i: usize) -> usize {
    (BAND_CAP[i] / OBJECT_BAND_COST) as usize
}

/// `LodManager::PutInBand` (0x006184E0): band 0 takes an object while its tally, the object's cost of 1.0 added, is
/// at most its cap of 10 (0x0061856D): the 10th object of a pass stays in band 0, the 11th does not.
#[test]
fn put_in_band_0x006184e0_band_zero_takes_up_to_its_cap() {
    let (mut w, cs) = creatures(full(0) + 1);
    let mut m = LodManager::default();
    for &c in &cs {
        put(&mut m, &mut w, c, 5.0, 0);
    }
    for &c in &cs[..full(0)] {
        assert_eq!(band(&w, c), Some(0));
    }
    assert_ne!(band(&w, cs[full(0)]), Some(0));
}

/// `LodManager::PutInBand` (0x006184E0): an object a full band turns away is tried in the next
/// (0x00618572-0x00618587); band 1's cap is 0 (`FLDZ`, 0x006942FC), so one turned away from band 0, or asked for
/// band 1, ends in band 2.
#[test]
fn put_in_band_0x006184e0_passes_an_object_on_past_band_one() {
    let (mut w, cs) = creatures(full(0) + 2);
    let mut m = LodManager::default();
    let one = cs[full(0) + 1];
    put(&mut m, &mut w, one, 5.0, 1);
    assert_eq!(band(&w, one), Some(2), "band 1 takes nothing");
    for &c in &cs[..=full(0)] {
        put(&mut m, &mut w, c, 5.0, 0);
    }
    assert_eq!(band(&w, cs[full(0)]), Some(2), "past a full band 0 and band 1");
}

/// `LodManager::PutInBand` (0x006184E0): band 2's cap is 10, so once 10 objects are in it the next for band 2 is
/// band 3.
#[test]
fn put_in_band_0x006184e0_a_full_band_two_passes_on_to_band_three() {
    let (mut w, cs) = creatures(full(2) + 1);
    let mut m = LodManager::default();
    for &c in &cs {
        put(&mut m, &mut w, c, 20.0, 2);
    }
    for &c in &cs[..full(2)] {
        assert_eq!(band(&w, c), Some(2));
    }
    assert_eq!(band(&w, cs[full(2)]), Some(3));
}

/// `LodManager::PutInBand` (0x006184E0): band 3 takes every object whatever its tally (0x00618528, 0x00618547).
#[test]
fn put_in_band_0x006184e0_band_three_takes_any_number() {
    let (mut w, cs) = creatures(25);
    let mut m = LodManager::default();
    for &c in &cs {
        put(&mut m, &mut w, c, 40.0, 3);
    }
    for &c in &cs {
        assert_eq!(band(&w, c), Some(3));
    }
}

/// `RebuildBands` (0x00618DC0) zeroes each band's tally (0x00616F80, CALL at 0x00618DD9) before it files an object:
/// a band filled in one pass takes as many again in the next.
#[test]
fn put_in_band_0x006184e0_tallies_count_only_the_pass() {
    let (mut w, cs) = creatures(full(0));
    // Class 0 in explore: `UpdateObjectBand` (0x00618A90) puts each in band 0 at once.
    let list: Vec<Candidate> = cs.iter().map(|&id| candidate(id, 5.0, 0)).collect();
    let mut m = LodManager::default();
    let mut clock = || 0;
    for _ in 0..2 {
        assert!(update(
            &mut m,
            &mut w,
            1.0,
            cx(true),
            |_| Some(list.clone()),
            0,
            &mut clock
        ));
        for &c in &cs {
            assert_eq!(band(&w, c), Some(0));
        }
    }
}

/// `LodManager::PutInBand` (0x006184E0) gives a creature the band it was finally put in (slot 0x144 with EBX after
/// the loop, 0x00618599): asked for band 0 and turned away, it stores band 2, not 0.
#[test]
fn put_in_band_0x006184e0_stores_the_band_taken_not_the_band_asked() {
    let (mut w, cs) = creatures(full(0) + 1);
    let mut m = LodManager::default();
    for &c in &cs[..full(0)] {
        put(&mut m, &mut w, c, 5.0, 0);
    }
    let last = cs[full(0)];
    assert_eq!(band(&w, last), None);
    put(&mut m, &mut w, last, 5.0, 0);
    assert_eq!(band(&w, last), Some(2));
}

/// `LodManager::PutInBand` (0x006184E0) shows or hides the object by its distance (slot 0x13C, 0x006186BA): a
/// creature past every show distance and 60 m is hidden, a near one shown; one bound to the dialogue running is
/// left as it is (`IsObjectInDialogOrCutscene`, 0x006185EE).
#[test]
fn put_in_band_0x006184e0_shows_or_hides_by_the_distance() {
    let (mut w, cs) = creatures(3);
    let mut m = LodManager::default();
    let shown = |w: &World, c: u32| w.model_state(c).unwrap().scene.shown();
    put(&mut m, &mut w, cs[0], 100.0, 3);
    assert!(!shown(&w, cs[0]), "far: hidden");
    put(&mut m, &mut w, cs[0], 5.0, 0);
    assert!(shown(&w, cs[0]), "near: shown");
    put(&mut m, &mut w, cs[1], 5.0, 0);
    assert!(shown(&w, cs[1]));
    // Bound to the conversation running: left shown, though far.
    w.insert_scene_bound(cs[2]);
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Dialog);
    assert!(w.object_in_dialog_or_cutscene(cs[2]));
    put(&mut m, &mut w, cs[2], 100.0, 3);
    assert!(shown(&w, cs[2]), "bound: left as it is");
}

/// A float `steps` units in the last place away from `code`, whose magnitude is in [2, 4) on the side away from
/// zero (ulp 2^-22) and, for -2.0 toward zero, in [1, 2) (ulp 2^-23).
fn off(code: f32, toward_zero: bool, steps: i32) -> f32 {
    let ulp = if toward_zero && code == BLEND_CODE_FIFTH {
        2f32.powi(-23)
    } else {
        2f32.powi(-22)
    };
    if toward_zero {
        code + steps as f32 * ulp
    } else {
        code - steps as f32 * ulp
    }
}

/// `Animation::BlendLength` (0x00694FE0):
/// - a blend within `TOLERANCE` of -2.0, the bounds inclusive (the compares at 0x00694FF9 and 0x00695006),
///   fades over 20 per cent (`mov ecx, 0x14` at 0x00694FE4);
/// - 0x00695036 and 0x00695043: a blend within `TOLERANCE` of -3.0, the bounds inclusive, fades over 5 per
///   cent (`mov ecx, 0x5` at 0x0069504C);
/// - any blend that is neither code fades over 20 per cent: -3.0 off by more than `TOLERANCE` (5 × 2^-22 ≈
///   1.2e-6) is not -3.0, and other values take the 0x14 left in ECX;
/// - a NaN blend: every compare is unordered, the -3.0 test's last (`TEST AH,1; JNZ` at 0x0069504A) jumps to the
///   20.
#[test]
fn blend_length_0x00694fe0_gives_5_per_cent_near_minus_3_else_20() {
    for (blend, ms) in [
        (BLEND_CODE_FIFTH, 200),
        // 4 × 2^-22 ≈ 9.5e-7 below, 8 × 2^-23 ≈ 9.5e-7 above: within.
        (off(BLEND_CODE_FIFTH, false, 4), 200),
        (off(BLEND_CODE_FIFTH, true, 8), 200),
        (BLEND_CODE_TWENTIETH, 50),
        // 4 × 2^-22 ≈ 9.5e-7 either side: within.
        (off(BLEND_CODE_TWENTIETH, false, 4), 50),
        (off(BLEND_CODE_TWENTIETH, true, 4), 50),
        (off(BLEND_CODE_TWENTIETH, false, 5), 200),
        (off(BLEND_CODE_TWENTIETH, true, 5), 200),
        (off(BLEND_CODE_FIFTH, false, 5), 200),
        (off(BLEND_CODE_FIFTH, true, 9), 200),
        (-2.5, 200),
        (-1.0, 200),
        (0.0, 200),
        (2.5, 200),
        (-7.0, 200),
        (f32::NEG_INFINITY, 200),
        (f32::INFINITY, 200),
        (f32::NAN, 200),
    ] {
        assert_eq!(blend_length(1000, blend), ms, "{blend}");
    }
}

/// The per cent of the length in integers:
/// - 0x00695015..0x00695029: divided by a hundred, truncated toward zero;
/// - the `SHR EAX,0x1F; ADD EAX,EDX` fix-up at 0x00695026: a negative product truncates toward zero, not down;
/// - `IMUL ECX,[ESP+4]` at 0x00695015 keeps the product's low 32 bits: 200 000 000 × 20 is 4 000 000 000, which
///   wraps to -294 967 296, a hundredth of which is -2 949 672.
#[test]
fn blend_length_0x00694fe0_divides_in_32_bit_integers_truncating_toward_zero() {
    for (step, code, ms) in [
        (1999, BLEND_CODE_FIFTH, 399),
        (1999, BLEND_CODE_TWENTIETH, 99),
        (19, BLEND_CODE_TWENTIETH, 0),
        (0, BLEND_CODE_FIFTH, 0),
        (-1999, BLEND_CODE_FIFTH, -399),
        (-1999, BLEND_CODE_TWENTIETH, -99),
        (-19, BLEND_CODE_TWENTIETH, 0),
        (200_000_000, BLEND_CODE_FIFTH, -2_949_672),
    ] {
        assert_eq!(blend_length(step, code), ms, "{step} ms at {code}");
    }
}

/// anim_base `State` cells for PLAYOVERLAYANIMATION's test: row 0 and row 3 State 1, row 2 State 2, row 4 State 0,
/// row 5 none.
const STATE_ROWS: Tables = Tables {
    ints: &[
        (crate::tables::anim_base::ID, "State", 0, 1),
        (crate::tables::anim_base::ID, "State", 3, 1),
        (crate::tables::anim_base::ID, "State", 2, 2),
        (crate::tables::anim_base::ID, "State", 4, 0),
    ],
    ..Tables::NONE
};

/// anim_base `DisableLookAt` cells for `GetAnimDisableLookAt`'s tests: rows 0 and 10 set to 1, row 11 to 0, row 12
/// to 2; row 13 has only a Type cell; row 14 has DisableLookAt 1 in table 1 alone.
const LOOK_AT_ROWS: Tables = Tables {
    ints: &[
        (crate::tables::anim_base::ID, "DisableLookAt", 0, 1),
        (crate::tables::anim_base::ID, "DisableLookAt", 10, 1),
        (crate::tables::anim_base::ID, "DisableLookAt", 11, 0),
        (crate::tables::anim_base::ID, "DisableLookAt", 12, 2),
        (crate::tables::anim_base::ID, "Type", 13, 1),
        (1, "DisableLookAt", 14, 1),
    ],
    ..Tables::NONE
};

/// `GdaTables::GetAnimDisableLookAt` (0x005CA660), row by row of [`LOOK_AT_ROWS`].
#[test]
fn get_anim_disable_look_at_0x005ca660_is_the_rows_cell_not_zero() {
    // `FindTable(0)` (PUSH 0x0 at 0x005CA67D): the animation table is the one read, not another table's cell.
    assert_eq!(crate::tables::anim_base::ID, 0);
    for (row, disables) in [
        // 0x005CA668-0x005CA66E (`TEST ESI, ESI; JBE`): id 0 is no animation and answers false (AL zeroed at
        // 0x005CA666), even when row 0's cell is set.
        (0, false),
        // The byte the getter at slot +0x2C writes (0x005CA69A, read back at 0x005CA69C): a row with DisableLookAt
        // 1 disables.
        (10, true),
        // A row with DisableLookAt 0 does not disable.
        (11, false),
        // `ResumeLookAt` tests the byte for non-zero (`TEST AL, AL` at 0x006A0061): 2 disables as 1 does.
        (12, true),
        // No such row, or a row with another column's cell (Type) and no DisableLookAt: the getter writes nothing
        // and the 0 stored at 0x005CA66A comes back.
        (99, false),
        (13, false),
        // Another table's DisableLookAt is never asked.
        (14, false),
    ] {
        assert_eq!(disables_look_at(&LOOK_AT_ROWS, row), disables, "row {row}");
    }
}

/// `ScriptCommand::PLAYOVERLAYANIMATION` (0x00659300):
/// - 0x00659387 (`CMP EAX,1 / JZ` past the play): a playing animation of State 1 declines the overlay;
/// - any other State goes on to 0x00696B50: 2, 0, and a row with none (GetAnimState's -1);
/// - no animation base: `GetPlayingAnimation` answers row 0 (0x006956C1), and row 0's State decides.
#[test]
fn play_overlay_animation_0x00659300_declines_while_the_playing_row_is_state_1() {
    assert_eq!(crate::animation::rows::STATE_LYING, 1);
    let playing = crate::animation::play::get_playing_animation(None);
    assert_eq!(playing, 0);
    for (row, goes_on) in [(3, false), (2, true), (4, true), (5, true), (playing, false)] {
        assert_eq!(
            script_command_play_overlay_animation(&STATE_ROWS, row),
            goes_on,
            "row {row}"
        );
    }
}

/// The 5.0 blend (0x00AE7308, pushed at 0x0065939F): the weight rises to 1 over 1/5 s and holds.
#[test]
fn play_overlay_animation_0x00659300_rises_at_a_blend_of_5() {
    assert!((OVERRIDE_RISE - 1.0 / 5.0).abs() < 1e-6);
    assert!((layer_weight(0.1, false) - 0.5).abs() < 1e-6);
    assert_eq!(layer_weight(0.2, false), OVERRIDE_WEIGHT);
    assert_eq!(layer_weight(1.0, false), OVERRIDE_WEIGHT);
}

/// Rows for `GetAnimTransitionTo` (0x005CA6B0): TransitionTo cells, a row with other columns only, and other
/// tables' TransitionTo cells that must not be read.
struct TransitionRows;

impl Data for TransitionRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
        match (table, column, row) {
            (crate::tables::anim_base::ID, "TransitionTo", 10) => Some(11),
            (crate::tables::anim_base::ID, "TransitionTo", 12) => Some(-3),
            (crate::tables::anim_base::ID, "TransitionTo", 13) => Some(0x10005),
            (crate::tables::anim_base::ID, "Replacement" | "State" | "Type", 20) => Some(21),
            (crate::tables::anim_base::ID, "TransitionTo", 30) => Some(0),
            (t, "TransitionTo", 20 | 30) if t != crate::tables::anim_base::ID => Some(99),
            _ => None,
        }
    }
}

/// `GdaTables::GetAnimTransitionTo` (0x005CA6B0):
/// - a read cell is returned as it is, whatever its value (0x005CA6D4);
/// - no TransitionTo cell, or no such row, gives 0 (0x005CA6D9);
/// - only the Animations table's (worksheet 0, PUSH 0 at 0x005CA6C9) TransitionTo column (0xFFC372E7) is read: the
///   row's other columns and another table's TransitionTo do not answer.
#[test]
fn get_anim_transition_to_0x005ca6b0_gives_the_animations_cell_as_it_is_else_zero() {
    for (row, next) in [(10, 11), (12, -3), (13, 0x10005), (20, 0), (999, 0), (0, 0), (30, 0)] {
        assert_eq!(row_transition(&TransitionRows, row), next, "row {row}");
    }
}

/// The full cell goes to `SetNextAnimationIfNotLooping` (0x00A5F480), which keeps its low word (0x00A5F49F): the
/// mask is the caller's, not `GetAnimTransitionTo`'s.
#[test]
fn the_transition_cell_is_masked_by_its_caller_not_by_get_anim_transition_to() {
    assert_eq!(row_transition(&TransitionRows, 13), 0x10005);
    let mut rows = crate::animation::playing::PlayingRows::default();
    rows.play(13, Some(&TransitionRows));
    assert_eq!(rows.next(), 5);
    // A 0 cell keeps the next the caller found.
    rows.play(30, Some(&TransitionRows));
    assert_eq!(rows.next(), 5);
}

/// A creature that has switched to two weapons lands off-hand blows with off-hand rows: the mask follows its weapon
/// style now (`GetSwingResults` 0x006A40D0), so an off-hand-only hit asks for the off hand's rows, and any other
/// style takes any row.
#[test]
fn dual_weapons_swing_the_hand_that_landed() {
    for (style, landed, mask) in [
        (2, [false, true], 2),
        (2, [true, false], 1),
        (2, [true, true], 3),
        (0, [false, true], 3),
        (1, [false, true], 3),
        (3, [false, true], 3),
    ] {
        assert_eq!(
            swing_hand_mask(WeaponStyle::of_number(style), landed),
            mask,
            "style {style}, {landed:?}"
        );
    }
}

/// An ability's tree order with no name asks nothing (0x006B5B3E), the others come out in order and once; a
/// creature with no figure drops what it asked.
#[test]
fn tree_orders_with_no_name_are_dropped() {
    use crate::world::properties::TreeOrder;
    let mut world = World::default();
    let module = world.module();
    let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let order = |kind, name: &str| TreeOrder::Apply {
        kind,
        name: name.into(),
    };
    world.creature_data_mut(c).tree_orders = vec![order(0, ""), order(0, "a"), order(2, "a")];
    let due = due_tree_orders(world.creature_data_mut(c));
    assert_eq!(due, [order(0, "a"), order(2, "a")]);
    assert!(due_tree_orders(world.creature_data_mut(c)).is_empty());
    world.creature_data_mut(c).tree_orders = vec![order(0, "a")];
    drop_undrawn_blend_trees(&mut world, &HashSet::new());
    assert!(world.creature_data(c).tree_orders.is_empty());
}

#[test]
fn undrawn_trees_keep_only_the_last_weapon_order_in_any_ecs_order() {
    use crate::world::properties::TreeOrder;

    for ids in [[900, 300, 700], [300, 700, 900]] {
        let mut world = World::default();
        let area = world.module();
        let orders = vec![
            TreeOrder::WeaponTrees { equip: true },
            TreeOrder::Apply {
                kind: 0,
                name: "ability".into(),
            },
            TreeOrder::WeaponTrees { equip: false },
            TreeOrder::Apply {
                kind: 2,
                name: "ability".into(),
            },
        ];
        for id in ids {
            assert_eq!(
                world.add_as(Some(id), ObjectType::Creature, "", "", area, Vec3::ZERO),
                id
            );
            world.creature_data_mut(id).tree_orders = orders.clone();
        }
        let drawn = HashSet::from([700]);
        for _ in 0..2 {
            drop_undrawn_blend_trees(&mut world, &drawn);
            for id in [300, 900] {
                assert_eq!(
                    world.creature_data(id).tree_orders,
                    [TreeOrder::WeaponTrees { equip: false }]
                );
            }
            assert_eq!(world.creature_data(700).tree_orders, orders);
        }
    }
}

/// The cache answers for the arrangement the list is in: a row loaded for one is not another's, and after a change
/// a known row takes the clip already made for the file the new list finds it in.
#[test]
fn a_row_loaded_for_one_arrangement_is_not_anothers() {
    let mut cache = ClipCache::new([]);
    let mut trees = TreeSet::default();
    trees.add("a");
    cache.follow(&trees, |_, _| None);
    cache.insert(250, (5u32, 2.1));
    cache.insert_file("a.250.ani", (5, 2.1));
    assert_eq!(cache.get(&250), Some(&(5, 2.1)));
    trees.add("b");
    cache.follow(&trees, |_, _| None);
    assert_eq!(
        cache.get(&250),
        None,
        "the list changed and the row's file is not known"
    );
    trees.move_tree("b", 0);
    cache.follow(&trees, |_, row| (row == 250).then(|| "a.250.ani".to_owned()));
    assert_eq!(
        cache.get(&250),
        Some(&(5, 2.1)),
        "found again in the new order, its clip already made"
    );
    assert!(cache.iter().any(|(row, _)| *row == 250));
}

/// A list replaced by another (a figure drawn again keeps the animation set) finds the known rows again among the
/// clips made, by the files the new list gives them.
#[test]
fn a_replaced_list_finds_the_known_rows_by_their_files() {
    let file_of = |set: &TreeSet, row: i32| set.ask("", |t| (row == 7).then(|| format!("{t}.7.ani")));
    let mut cache = ClipCache::new([]);
    let mut first_a = TreeSet::default();
    first_a.add("a");
    cache.follow(&first_a, file_of);
    cache.insert(7, (3u32, 1.5));
    let mut other = TreeSet::default();
    other.add("a");
    other.add("b");
    // The new list's first tree is the same: the row's clip is its own; a list with a new first tree has none made.
    cache.follow(&other, file_of);
    assert_eq!(cache.get(&7), Some(&(3, 1.5)));
    let mut first_b = TreeSet::default();
    first_b.add("b");
    cache.follow(&first_b, file_of);
    assert_eq!(cache.get(&7), None);
}

/// A command of `kind` with its run flag (flag 1) as given.
fn command(kind: i32, run: bool) -> CommandData {
    let mut c = order(kind);
    c.set_flag(FLAG_RUN, run);
    c
}

/// Points on the ground.
fn line(points: &[(f32, f32)]) -> Vec<Vec3> {
    points.iter().map(|&(x, y)| Vec3::new(x, y, 0.0)).collect()
}

/// #277: which walks run (`run_flag`, `runs`, `is_long_path`: the move update and 0x00A62E00).
#[test]
fn each_command_carries_its_flag() {
    // The approaches each start sets flag 1 on: the melee attack, the abilities, the use, the conversation.
    for kind in [ATTACK, USE_ABILITY, USE_OBJECT, START_CONVERSATION] {
        assert!(run_flag(&command(kind, false)), "{kind}");
    }
    // The moves carry the script's bRun.
    for kind in [MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS] {
        assert!(run_flag(&command(kind, true)), "{kind}");
        assert!(!run_flag(&command(kind, false)), "{kind}");
    }
    // The interaction's reposition sets none.
    assert!(!run_flag(&command(INTERACT, false)));
}

/// `MovementPath::IsLongPath` (0x00A62E00): 5 waypoints or more is long at once (0x00A62E34 `CMP ESI, 5; JL`), the
/// ends, the legs and the limit never read: five points 0.1 m apart ending on their goal, at a limit of 100 m.
#[test]
fn is_long_path_five_waypoints_or_more_is_long() {
    let five = line(&[(0.0, 0.0), (0.1, 0.0), (0.2, 0.0), (0.3, 0.0), (0.4, 0.0)]);
    assert!(is_long_path(Vec3::ZERO, Vec3::ZERO, &five, 100.0));
    let mut six = five.clone();
    six.push(Vec3::new(0.5, 0.0, 0.0));
    assert!(is_long_path(Vec3::ZERO, Vec3::ZERO, &six, 100.0));
    // Four is not enough on its own.
    assert!(!is_long_path(Vec3::ZERO, Vec3::ZERO, &five[..4], 100.0));
}

/// 0x00A62E19 (no vector) and 0x00A62E44 (`CMP ESI, 2; JL`): under two waypoints is short, however far the stored
/// goal.
#[test]
fn is_long_path_under_two_waypoints_is_short() {
    let far = Vec3::new(50.0, 0.0, 0.0);
    assert!(!is_long_path::<Vec3>(Vec3::ZERO, far, &[], 2.0));
    assert!(!is_long_path(Vec3::ZERO, far, &line(&[(0.0, 0.0)]), 2.0));
}

/// 0x00A62E50-0x00A62E97: the stored start (+0x60) against the stored goal (+0x30) on the ground, not the
/// waypoints' ends; height does not count.
#[test]
fn is_long_path_stored_ends_past_the_limit_on_the_ground_is_long() {
    let short_legs = line(&[(0.0, 0.0), (1.0, 0.0)]);
    assert!(is_long_path(Vec3::ZERO, Vec3::new(2.5, 0.0, 0.0), &short_legs, 2.0));
    assert!(is_long_path(Vec3::ZERO, Vec3::new(0.0, -2.5, 0.0), &short_legs, 2.0));
    // Waypoints whose ends are 2.1 m apart, but the stored ends 0.5 m: the legs' squares 1.44 + 0.81 = 2.25
    // under 4.
    let bent = line(&[(0.0, 0.0), (1.2, 0.0), (2.1, 0.0)]);
    assert!(!is_long_path(Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0), &bent, 2.0));
    // Height ignored: 1.9 m on the ground, 5 m up.
    assert!(!is_long_path(Vec3::ZERO, Vec3::new(1.9, 0.0, 5.0), &short_legs, 2.0));
    assert!(!is_long_path(
        Vec3::new(0.0, 0.0, -9.0),
        Vec3::new(1.9, 0.0, 9.0),
        &short_legs,
        2.0
    ));
}

/// 0x00A62E90-0x00A62E97 (`FCOMPP; TEST AH, 5; JNP`): only strictly over the limit; the ends exactly 2 m apart are
/// not long.
#[test]
fn is_long_path_ends_exactly_at_the_limit_are_short() {
    let path = line(&[(0.0, 0.0), (1.0, 0.0)]);
    assert!(!is_long_path(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), &path, 2.0));
    assert!(!is_long_path(Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0), &path, 5.0));
    assert!(is_long_path(Vec3::ZERO, Vec3::new(3.0, 4.1, 0.0), &path, 5.0));
}

/// 0x00A62EA8-0x00A62F16: the legs' squared ground lengths summed (sic, not their lengths), each added and tested
/// in turn.
#[test]
fn is_long_path_sums_the_squares_of_the_legs() {
    let (o, near) = (Vec3::ZERO, Vec3::new(0.1, 0.0, 0.0));
    // 1.5^2 + 1.5^2 = 4.5 over 4.
    assert!(is_long_path(o, near, &line(&[(0.0, 0.0), (1.5, 0.0), (0.0, 0.0)]), 2.0));
    // Lengths 2.4 m, over 2, but squares 1.44 + 1.44 = 2.88 under 4: short.
    assert!(!is_long_path(
        o,
        near,
        &line(&[(0.0, 0.0), (1.2, 0.0), (0.0, 0.0)]),
        2.0
    ));
    // Three legs of 1.2 m: 4.32 over 4, reached at the last leg.
    assert!(is_long_path(
        o,
        near,
        &line(&[(0.0, 0.0), (1.2, 0.0), (0.0, 0.0), (1.2, 0.0)]),
        2.0
    ));
    // A leg's height ignored: a 1.9 m leg climbing 5 m, 3.61 under 4.
    assert!(!is_long_path(o, near, &[Vec3::ZERO, Vec3::new(1.9, 0.0, 5.0)], 2.0));
    // One leg past the limit alone: its square over 4.
    assert!(is_long_path(o, near, &line(&[(0.0, 0.0), (0.0, 2.1)]), 2.0));
}

/// 0x00A62F25: neither the ends nor the summed legs over the squared limit is short.
#[test]
fn is_long_path_neither_over_is_short() {
    let path = line(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
    assert!(!is_long_path(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), &path, 2.0));
}

/// 0x00A62E58 (`FMUL ST0`): the limit is squared before every compare, so its sign does not matter.
#[test]
fn is_long_path_limit_sign_does_not_matter() {
    let path = line(&[(0.0, 0.0), (1.0, 0.0)]);
    for goal in [Vec3::new(1.5, 0.0, 0.0), Vec3::new(2.5, 0.0, 0.0)] {
        assert_eq!(
            is_long_path(Vec3::ZERO, goal, &path, -2.0),
            is_long_path(Vec3::ZERO, goal, &path, 2.0)
        );
    }
    assert!(is_long_path(Vec3::ZERO, Vec3::new(2.5, 0.0, 0.0), &path, -2.0));
    assert!(!is_long_path(Vec3::ZERO, Vec3::new(1.5, 0.0, 0.0), &path, -2.0));
}

/// 0x00A62E97 and 0x00A62F16: an unordered compare sets C0 and C2 both, so `JNP` is not taken: a NaN is never long.
#[test]
fn is_long_path_nan_is_never_long() {
    let nan = Vec3::new(f32::NAN, 0.0, 0.0);
    let path = line(&[(0.0, 0.0), (1.0, 0.0)]);
    assert!(!is_long_path(Vec3::ZERO, nan, &path, 2.0));
    assert!(!is_long_path(
        Vec3::ZERO,
        Vec3::new(0.5, 0.0, 0.0),
        &[Vec3::ZERO, nan],
        2.0
    ));
    assert!(!is_long_path(Vec3::ZERO, Vec3::new(9.0, 0.0, 0.0), &path, f32::NAN));
}

/// `CSSubActionHandler::MoveUpdate` (0x007A9130) asks with 2.0 m (`LONG_PATH_LIMIT`): a two-point walk with its
/// goal 2 m off does not run, 2.5 m off does, even with its flag set.
#[test]
fn is_long_path_move_update_asks_with_two_metres() {
    let path = line(&[(0.0, 0.0), (1.0, 0.0)]);
    assert!(!runs(
        true,
        false,
        Vec3::ZERO,
        Vec3::new(LONG_PATH_LIMIT, 0.0, 0.0),
        &path
    ));
    assert!(runs(true, false, Vec3::ZERO, Vec3::new(2.5, 0.0, 0.0), &path));
}

#[test]
fn a_walk_runs_on_its_flag_or_in_combat_when_long() {
    let far = line(&[(0.0, 0.0), (10.0, 0.0)]);
    let near = line(&[(0.0, 0.0), (1.0, 0.0)]);
    let (o, to) = (Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
    assert!(runs(true, false, o, to, &far));
    assert!(runs(false, true, o, to, &far));
    assert!(!runs(false, false, o, to, &far));
    assert!(!runs(true, true, o, Vec3::new(1.0, 0.0, 0.0), &near));
}

/// Vanilla's quick draw (anim_combat 177, a 1.1333 s clip) ended its command 0.93 s after its start (Eluvian, Lyna,
/// the basement), its exit (101, the same clip length) 0.92 s: the clip's length less a fifth (0x007A26E0 sets flag
/// 3).
#[test]
fn a_draws_step_is_its_clip_less_a_fifth() {
    assert!((stance_step(1.13333) - 0.907).abs() < 1e-4);
    assert!((stance_step(1.0) - 0.8).abs() < 1e-6);
}

/// A BlendStart takes a layer's weight down at the 3.0 blend (a third of a second from full), to the floor and no
/// lower; a clip with none holds to its end.
#[test]
fn a_blend_start_fades_the_layer_out() {
    assert_eq!(layer_weight_fading(0.8, true, None), 1.0);
    assert_eq!(layer_weight_fading(0.8, true, Some(0.9)), 1.0);
    assert!((layer_weight_fading(1.0, true, Some(0.7)) - 0.1).abs() < 1e-5);
    assert_eq!(layer_weight_fading(1.2, true, Some(0.7)), BLEND_START_WEIGHT);
    // Fired while still rising: it falls from where it was.
    let w = layer_weight_fading(0.2, true, Some(0.1));
    assert_eq!(w, BLEND_START_WEIGHT);
}

/// `DrawOrSheathe` 0x007A26E0: flag 0 and the combat state 1 end it (0x007A273A); a state that is set but not 1
/// does not.
#[test]
fn draw_or_sheathe_skips_on_flag_in_combat() {
    assert!(stance_skipped(true, CombatState::InCombat));
    assert!(!stance_skipped(true, CombatState::from_script(2)));
    assert!(!stance_skipped(false, CombatState::InCombat));
}

/// `DrawOrSheathe` 0x007A26E0: any combat state but 0 makes the quick rows (0x007A2815), not only 1.
#[test]
fn draw_or_sheathe_quick_rows_on_a_nonzero_state() {
    for (drawn, state, row) in [
        (true, CombatState::from_script(2), QUICK_DRAW_ANIMATION),
        (false, CombatState::from_script(3), QUICK_SHEATHE_ANIMATION),
        (true, CombatState::InCombat, QUICK_DRAW_ANIMATION),
        (true, CombatState::from_script(-1), QUICK_DRAW_ANIMATION),
        (true, CombatState::Out, DRAW_ANIMATION),
        (false, CombatState::Out, SHEATHE_ANIMATION),
    ] {
        assert_eq!(
            draw_or_sheathe_step(drawn, state, |_| true),
            StanceStep::Clip(row),
            "{drawn} {state:?}"
        );
    }
}

/// `DrawOrSheathe` 0x007A26E0: int 0 of 0 sheathes, 1 draws, any other toggles the drawn state
/// (0x007A2745..0x007A2773).
#[test]
fn draw_or_sheathe_int_0_sheathes_draws_or_toggles() {
    let with = |mode: i32| CommandData {
        ints: vec![mode],
        ..CommandData::default()
    };
    for (mode, was, drawn) in [
        (0, true, false),
        (0, false, false),
        (1, false, true),
        (1, true, true),
        (2, false, true),
        (2, true, false),
        (-1, false, true),
        (-1, true, false),
    ] {
        assert_eq!(sheathing_drawn(&with(mode), was), drawn, "int 0 {mode}, drawn {was}");
    }
}

/// `DrawOrSheathe` 0x007A26E0: a creature with the row's clip plays it (sub-action 37, 0x007A2883) with flag 3 set,
/// so the step is the clip's length less a fifth in whole milliseconds; the hands are left to the clip.
#[test]
fn draw_or_sheathe_plays_the_rows_clip_for_its_length_less_a_fifth() {
    let has = |r| r == DRAW_ANIMATION || r == SHEATHE_ANIMATION;
    assert_eq!(
        draw_or_sheathe_step(true, CombatState::Out, has),
        StanceStep::Clip(DRAW_ANIMATION)
    );
    assert_eq!(
        draw_or_sheathe_step(false, CombatState::Out, has),
        StanceStep::Clip(SHEATHE_ANIMATION)
    );
    assert!((stance_step(1.5) - 1.2).abs() < 1e-6);
    assert!((stance_step(0.0101) - 0.008).abs() < 1e-6);
}

/// `DrawOrSheathe` 0x007A26E0: a quick row the creature lacks gets no fall back to 100 or 101, nor to the unarmed
/// rows, even where it has them (EBP is 177 or 178 by 0x007A28EF): the hands change and the trees follow
/// (0x007A296D).
#[test]
fn draw_or_sheathe_quick_row_without_clip_does_not_fall_back() {
    let plain = |r| {
        [
            DRAW_ANIMATION,
            SHEATHE_ANIMATION,
            UNARMED_DRAW_ANIMATION,
            UNARMED_SHEATHE_ANIMATION,
        ]
        .contains(&r)
    };
    let none = StanceStep::Hands { unarmed: None };
    assert_eq!(draw_or_sheathe_step(true, CombatState::InCombat, plain), none);
    assert_eq!(draw_or_sheathe_step(false, CombatState::from_script(2), plain), none);
}

/// `DrawOrSheathe` 0x007A26E0: with no clip for the row the hands are set and the unarmed 110 or 111 plays where
/// the creature has it (0x007A28F4); for the quick rows the unarmed row is none (0x007A28F2), so the trees follow
/// (0x007A296D).
#[test]
fn draw_or_sheathe_unarmed_rows() {
    let only_unarmed = |r| r == UNARMED_DRAW_ANIMATION || r == UNARMED_SHEATHE_ANIMATION;
    let hands = |unarmed| StanceStep::Hands { unarmed };
    assert_eq!(
        draw_or_sheathe_step(true, CombatState::Out, only_unarmed),
        hands(Some(UNARMED_DRAW_ANIMATION))
    );
    assert_eq!(
        draw_or_sheathe_step(false, CombatState::Out, only_unarmed),
        hands(Some(UNARMED_SHEATHE_ANIMATION))
    );
    assert_eq!(
        draw_or_sheathe_step(true, CombatState::InCombat, only_unarmed),
        hands(None)
    );
    assert_eq!(draw_or_sheathe_step(true, CombatState::Out, |_| false), hands(None));
}

/// Which rows ask `SetCombatTrees` of `Play`:
/// - `CCCreature::Play` (0x006AA7E0, 0x006AA854-0x006AA870): the enter rows 100 and 110 ask `SetCombatTrees(1)`,
///   the exit rows 101 and 111 `SetCombatTrees(0)`, any other row nothing; the quick draw and sheathe ask nothing;
/// - `DrawOrSheathe` 0x007A26E0: the clipless path's combat trees follow the new state (`SetCombatTrees(!was)`,
///   0x007A296D), the unarmed rows asking the same of `Play`: on for a draw, off for a sheathe.
#[test]
fn a_play_asks_the_combat_trees_on_for_the_enter_rows_and_off_for_the_exit_rows() {
    assert_eq!(combat_trees_asked_by(DRAW_ANIMATION), Some(true));
    assert_eq!(combat_trees_asked_by(UNARMED_DRAW_ANIMATION), Some(true));
    assert_eq!(combat_trees_asked_by(SHEATHE_ANIMATION), Some(false));
    assert_eq!(combat_trees_asked_by(UNARMED_SHEATHE_ANIMATION), Some(false));
    for row in [
        PAUSE_ROW,
        0,
        QUICK_DRAW_ANIMATION,
        QUICK_SHEATHE_ANIMATION,
        102,
        112,
        99,
    ] {
        assert_eq!(combat_trees_asked_by(row), None, "row {row}");
    }
}

/// `LodManager::Update` 0x00619060: dt is taken off the timer (0x00619070..0x0061907C) and the pass is due only
/// when the result is strictly below 0 (FCOMPP, TEST AH,0x41, JNZ at 0x00619088): exactly 0 and NaN are not due.
#[test]
fn lod_manager_update_0x00619060_is_due_only_strictly_below_zero() {
    let mut timer = BandCountdown::default();
    assert!(!timer.update(0.0), "0 - 0 is 0, not below");
    assert!(timer.update(0.001), "below 0");
    assert!(
        !timer.update(BAND_PERIOD),
        "the reload less itself is exactly 0: not due"
    );
    assert!(timer.update(0.001), "then any time more is due");
    assert!(!timer.update(f32::NAN), "NaN compares unordered: not due");
}

/// When due the timer is written the third of a second at 0x00B03C10 (0x0061908E..0x00619094): what went below 0 is
/// not carried over, so after a huge dt the next pass waits a whole interval.
#[test]
fn lod_manager_update_0x00619060_reload_drops_the_overshoot() {
    let mut timer = BandCountdown::default();
    assert!(timer.update(10.0));
    assert!(
        !timer.update(BAND_PERIOD / 2.0),
        "reloaded to the interval, not left at -10"
    );
    assert!(
        !timer.update(BAND_PERIOD / 2.0),
        "the interval taken exactly: 0 is not due"
    );
    assert!(timer.update(0.001));
}

// The LodManager's pass timing, queues and origin (DAOLib dev/PARTY.md, "The origin is ChunkManager +0x550").

/// LodManager::Update 0x00619060: the timer takes dt off at each call and a pass is due when it is below 0, then it
/// reloads from 0x00B03C10 (a third of a second). The constructor 0x00618CC0 stores 0.0, so the first call that
/// takes time is due.
#[test]
fn lod_manager_update_is_due_when_the_timer_falls_below_zero_then_reloads() {
    let mut timer = BandCountdown::default();
    assert!(!timer.update(0.0), "0.0 is not below 0: a call with no time is not due");
    assert!(timer.update(0.01), "the first call that takes time is due");
    let step = BAND_PERIOD / 4.0;
    for _ in 0..3 {
        assert!(!timer.update(step), "not due inside the interval");
    }
    assert!(timer.update(step * 1.5), "due once the time taken passes the interval");
    assert!(!timer.update(step), "and reloaded");
}

/// CCObject::SetActive 0x00698DD5, CCParty::Add 0x00637786 and GameMode::Enter 0x00694B99 write -1.0 to the timer:
/// the next update's pass is due, whatever time it takes.
#[test]
fn lod_manager_timer_set_to_minus_one_is_due_at_the_next_update() {
    let mut timer = BandCountdown::default();
    assert!(timer.update(0.01));
    timer.ask();
    assert!(timer.update(0.0), "-1 is below 0 with no time taken");
    assert!(!timer.update(0.0));
}

/// A cut's start and a conversation line's show call LodManager::Update with a thousand seconds (0x007E3EE4,
/// 0x0068E714): due however fresh the timer.
#[test]
fn lod_manager_update_with_a_thousand_seconds_is_always_due() {
    let mut timer = BandCountdown::default();
    assert!(timer.update(0.01));
    assert!(!timer.update(0.0));
    assert!(timer.update(1000.0));
}

/// The constructor 0x00618CC0 leaves the timer 0.0: a fresh manager's first call with time is due and rebuilds; a
/// call with none is not.
#[test]
fn lod_manager_update_0x00619060_fresh_manager_is_due_at_the_first_call_with_time() {
    let (mut w, ids) = lod_world(1);
    let mut m = LodManager::default();
    let mut clock = ticking(0);
    assert!(!update(
        &mut m,
        &mut w,
        0.0,
        cx(false),
        |_| unreachable!("not due"),
        0,
        &mut clock
    ));
    assert!(update(
        &mut m,
        &mut w,
        0.01,
        cx(false),
        |_| Some(near(&ids)),
        0,
        &mut clock
    ));
    assert_eq!(band(&w, ids[0]), Some(0));
}

/// The timer written -1.0 (`CCObject::SetActive` 0x00698DD5, `CCParty::Add` 0x00637786): the next update is due
/// with no time taken, the one after not.
#[test]
fn lod_manager_update_0x00619060_after_an_ask_is_due_with_no_time() {
    let (mut w, ids) = lod_world(1);
    let mut m = LodManager::default();
    let mut clock = ticking(0);
    assert!(update(&mut m, &mut w, 0.01, cx(false), |_| None, 0, &mut clock));
    m.ask();
    assert!(update(
        &mut m,
        &mut w,
        0.0,
        cx(false),
        |_| Some(near(&ids)),
        0,
        &mut clock
    ));
    assert_eq!(band(&w, ids[0]), Some(0));
    assert!(!update(
        &mut m,
        &mut w,
        0.0,
        cx(false),
        |_| unreachable!("not due"),
        0,
        &mut clock
    ));
}

/// Due with an origin, `RebuildBands` 0x00618DC0 runs before `ClassifyDistancesTimed` 0x00618F80 (0x006190A4,
/// 0x006190AB): the queues just built are classified in the same call.
#[test]
fn lod_manager_update_0x00619060_classifies_the_rebuilt_queues_in_the_same_call() {
    let (mut w, ids) = lod_world(3);
    let mut m = LodManager::default();
    assert!(update(
        &mut m,
        &mut w,
        0.5,
        cx(false),
        |_| Some(near(&ids)),
        0,
        &mut ticking(0)
    ));
    assert_eq!(m.waiting(), [0, 0, 0]);
    for &id in &ids {
        assert_eq!(band(&w, id), Some(0));
    }
}

/// `LodManager::UpdateOrigin` 0x006170B0: with the controlled creature in an area with a layout it answers the
/// layout's point (+0x550, MOVAPS at 0x006170CF), and a due `LodManager::Update` rebuilds from it.
#[test]
fn update_origin_0x006170b0_answers_the_layout_point_and_the_pass_rebuilds() {
    let (mut w, ids) = lod_world(2);
    *w.layout_origin_mut() = Some(Vec3::new(3.0, 4.0, 5.0));
    assert_eq!(update_origin(&w), Some(Vec3::new(3.0, 4.0, 5.0)));
    let mut m = LodManager::default();
    let candidates = |w: &World| update_origin(w).map(|_| near(&ids));
    assert!(update(&mut m, &mut w, 0.5, cx(false), candidates, 0, &mut ticking(0)));
    assert_eq!(band(&w, ids[0]), Some(0));
    assert_eq!(band(&w, ids[1]), Some(0));
}

/// 0x006170C3: no controlled creature's area (no controlled creature, or its area id naming no area,
/// `GetControlledCreatureArea` 0x005D6B30 null) answers false, layout point or not, and the due pass rebuilds
/// nothing.
#[test]
fn update_origin_0x006170b0_without_a_controlled_creatures_area_is_none() {
    let (mut w, ids) = lod_world(1);
    *w.layout_origin_mut() = Some(Vec3::new(1.0, 2.0, 3.0));
    let hero = w.hero();
    w.put_in_area(hero, ids[0]);
    assert_eq!(update_origin(&w), None, "an area id that names a creature is no area");
    let mut m = LodManager::default();
    let candidates = |w: &World| update_origin(w).map(|_| near(&ids));
    assert!(update(&mut m, &mut w, 0.5, cx(false), candidates, 0, &mut ticking(0)));
    assert_eq!(band(&w, ids[0]), None, "nothing is rebuilt");

    let (mut w, _) = lod_world(0);
    *w.layout_origin_mut() = Some(Vec3::new(1.0, 2.0, 3.0));
    w.party_state_mut().selection.put(&[]);
    assert_eq!(update_origin(&w), None, "no controlled creature");
}

/// 0x006170CD: the controlled creature's area with no layout point (+0x658 null) answers false.
#[test]
fn update_origin_0x006170b0_without_a_layout_is_none() {
    let (mut w, ids) = lod_world(1);
    *w.layout_origin_mut() = None;
    assert!(crate::game::party::selection::get_controlled_creature_area(&w).is_some());
    assert_eq!(update_origin(&w), None);
    let mut m = LodManager::default();
    let candidates = |w: &World| update_origin(w).map(|_| near(&ids));
    assert!(update(&mut m, &mut w, 0.5, cx(false), candidates, 0, &mut ticking(0)));
    assert_eq!(band(&w, ids[0]), None);
}

/// Due with no origin (`UpdateOrigin` 0x006170B0 false, JZ at 0x006190A0) nothing is rebuilt: the queues an earlier
/// budget-capped pass left are kept and classified all the same.
#[test]
fn lod_manager_update_0x00619060_without_an_origin_classifies_the_queues_left() {
    let (mut w, ids) = lod_world(2);
    let mut m = LodManager::default();
    // A 1 ms budget with a clock moving 5 ms a reading lets one entry through.
    assert!(update(
        &mut m,
        &mut w,
        0.5,
        cx(false),
        |_| Some(near(&ids)),
        1,
        &mut ticking(5)
    ));
    assert_eq!(m.waiting(), [0, 0, 1]);
    assert_eq!(band(&w, ids[1]), None);
    m.ask();
    assert!(update(&mut m, &mut w, 0.0, cx(false), |_| None, 0, &mut ticking(0)));
    assert_eq!(m.waiting(), [0, 0, 0], "the entry left is worked off, not dropped");
    assert_eq!(band(&w, ids[1]), Some(0));
}

/// Not due, the candidates are not asked for, and `ClassifyDistancesTimed` still runs (0x006190B8) on what waits.
#[test]
fn lod_manager_update_0x00619060_not_due_classifies_without_rebuilding() {
    let (mut w, ids) = lod_world(2);
    let mut m = LodManager::default();
    assert!(update(
        &mut m,
        &mut w,
        0.5,
        cx(false),
        |_| Some(near(&ids)),
        1,
        &mut ticking(5)
    ));
    assert_eq!(m.waiting(), [0, 0, 1]);
    assert!(!update(
        &mut m,
        &mut w,
        0.0,
        cx(false),
        |_| unreachable!("not due"),
        0,
        &mut ticking(0)
    ));
    assert_eq!(m.waiting(), [0, 0, 0]);
    assert_eq!(band(&w, ids[1]), Some(0));
}

/// `ClassifyDistancesTimed` runs once in every call, due or not (0x006190AB, 0x006190B8): under a budget that lets
/// one entry through, each call works off exactly one.
#[test]
fn lod_manager_update_0x00619060_classifies_once_a_call() {
    let (mut w, ids) = lod_world(3);
    let mut m = LodManager::default();
    let mut slow = ticking(5);
    assert!(update(
        &mut m,
        &mut w,
        0.5,
        cx(false),
        |_| Some(near(&ids)),
        1,
        &mut slow
    ));
    assert_eq!(m.waiting(), [0, 0, 2], "the due call: one entry");
    assert!(!update(
        &mut m,
        &mut w,
        0.0,
        cx(false),
        |_| unreachable!("not due"),
        1,
        &mut slow
    ));
    assert_eq!(m.waiting(), [0, 0, 1], "a call not due: one more");
    assert!(!update(
        &mut m,
        &mut w,
        0.0,
        cx(false),
        |_| unreachable!("not due"),
        1,
        &mut slow
    ));
    assert_eq!(m.waiting(), [0, 0, 0]);
}

/// LodManager::Update 0x00619060: with no area layout (UpdateOrigin false) nothing is rebuilt, but the timer
/// reloads.
#[test]
fn lod_manager_update_without_an_origin_rebuilds_nothing() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mut m = LodManager::default();
    let mut clock = ticking(0);
    assert!(update(&mut m, &mut w, 0.5, cx(true), |_| None, 0, &mut clock));
    assert_eq!(band(&w, c), None);
    assert!(!update(
        &mut m,
        &mut w,
        0.0,
        cx(true),
        |_| unreachable!(),
        0,
        &mut clock
    ));
}

/// GameMode::Update 0x00694640 and ChunkManager::Update 0x005CA1B0: the camera sets this frame's focus, the LOD
/// pass reads +0x550, then the module update copies the focus there. So a pass reads the focus of the frame before.
#[test]
fn game_mode_update_lod_pass_reads_the_previous_frames_focus() {
    let mut origin = ChunkOrigin::default();
    assert_eq!(origin.point(), None, "nothing copied yet");
    let mut frames = Vec::new();
    for x in [1.0, 2.0, 3.0] {
        // The pass first, the copy after.
        frames.push(origin.point());
        origin.copy_focus(Vec3::new(x, 0.0, 0.0), true);
    }
    assert_eq!(
        frames,
        vec![None, Some(Vec3::new(1.0, 0.0, 0.0)), Some(Vec3::new(2.0, 0.0, 0.0))]
    );
    assert_eq!(origin.point(), Some(Vec3::new(3.0, 0.0, 0.0)));
}

/// ChunkManager::Update 0x005CA1B0 (0x005CA329): in explore the viewer jumped when it moved more than 30 m (900
/// squared, 3-D) from the last copy; in combat or from nowhere it never did.
#[test]
fn chunk_manager_update_viewer_jump_is_over_thirty_metres_in_explore() {
    let mut origin = ChunkOrigin::default();
    assert!(
        !origin.copy_focus(Vec3::ZERO, true),
        "a first copy has nothing to jump from"
    );
    assert!(
        !origin.copy_focus(Vec3::new(30.0, 0.0, 0.0), true),
        "exactly 30 m is not over"
    );
    assert!(
        origin.copy_focus(Vec3::new(30.0, 0.0, 30.5), true),
        "3-D: over 30 m by the height"
    );
    assert!(
        !origin.copy_focus(Vec3::new(90.0, 0.0, 30.5), false),
        "game mode 0 only"
    );
    assert!(!origin.copy_focus(Vec3::new(95.0, 0.0, 30.5), true), "a short step");
}

/// ChunkManager::SetViewer 0x005C97F0 from SnapToTarget 0x0076FCE0: the snap writes the viewer's point (ctl+0xC0)
/// to the new focus before registering it, and the one viewer is measured against itself, so a snap is no jump of
/// its own; the jump is Update's, from the last copy (0x005CA329), at the next copy of the moved focus.
#[test]
fn set_viewer_snap_far_away_jumps_once_at_the_update_copy() {
    let mut origin = ChunkOrigin::default();
    let here = Vec3::new(10.0, 10.0, 0.0);
    let far = Vec3::new(100.0, 10.0, 0.0);
    assert!(!origin.copy_focus(here, true), "the area's first copy");
    assert!(
        origin.copy_focus(far, true),
        "the update's copy after a 90 m snap is the jump"
    );
    assert!(
        !origin.copy_focus(far, true),
        "the next frames' copies of the same point are not"
    );
}

/// LodManager::UpdateObjectBand 0x00618A90: beyond band 2's outer edge (29.5) an object is put in band 3 at once; a
/// class 0 object in explore is band 0 at once; any other is queued by its class and left to
/// ClassifyDistancesTimed.
#[test]
fn lod_manager_update_object_band_puts_far_and_party_at_once_and_queues_the_rest() {
    let (mut w, [far, party, near_a, near_b]) = with_creatures();
    let list = [
        candidate(far, 40.0, 2),
        candidate(party, 20.0, 0),
        candidate(near_a, 12.0, 2),
        candidate(near_b, 3.0, 2),
    ];
    let mut m = LodManager::default();
    // A budget of 1 ms with a clock that moves 5 ms per reading lets one entry through.
    update(
        &mut m,
        &mut w,
        0.5,
        cx(true),
        |_| Some(list.to_vec()),
        1,
        &mut ticking(5),
    );
    assert_eq!(band(&w, far), Some(3), "beyond 29.5 at once");
    assert_eq!(band(&w, party), Some(0), "class 0 in explore at once");
    assert_eq!(
        m.waiting(),
        [0, 0, 1],
        "one entry went through the budget, the other waits"
    );
    assert_eq!(
        band(&w, near_b),
        Some(0),
        "the nearer entry of the queue goes first (LodLess)"
    );
    assert_eq!(band(&w, near_a), None, "and the farther waits");
    // The next update, no countdown due, drains the rest with no budget.
    let due = update(
        &mut m,
        &mut w,
        0.0,
        cx(true),
        |_| unreachable!("not due"),
        0,
        &mut ticking(0),
    );
    assert!(!due);
    assert_eq!(m.waiting(), [0, 0, 0]);
    assert_eq!(band(&w, near_a), Some(2), "12 m is band 2");
}

/// [`world`] with `N` creatures in its area.
fn with_creatures<const N: usize>() -> (World, [u32; N]) {
    let (mut w, area) = world();
    let cs = std::array::from_fn(|_| creature(&mut w, area, 0, Vec3::ZERO));
    (w, cs)
}

/// LodManager::UpdateObjectBand 0x00618A90: an id that names no object (GetObjectById null, JZ at 0x00618AAC) is
/// put in no band and no queue. Were it queued, being nearer and of a lower class, it would take the one entry the
/// budget lets through.
#[test]
fn update_object_band_0x00618a90_skips_an_id_that_names_no_object() {
    let (mut w, [real]) = with_creatures();
    let gone = 9999;
    assert!(w.get(gone).is_none());
    let list = [candidate(gone, 1.0, 1), candidate(real, 3.0, 2)];
    let mut m = LodManager::default();
    // A budget of 1 ms with a clock that moves 5 ms per reading lets one entry through.
    update(
        &mut m,
        &mut w,
        0.5,
        cx(false),
        |_| Some(list.to_vec()),
        1,
        &mut ticking(5),
    );
    assert_eq!(m.waiting(), [0, 0, 0], "nothing of the missing id was queued");
    assert_eq!(band(&w, real), Some(0));
    assert_eq!(band(&w, gone), None);
}

/// 0x00618ADD..0x00618AF6: beyond band 2's outer edge (its edge + 0.5, +0xD8: 29.5 m, a cutscene's 39.5 m) an
/// object is put in band 3 at once, a class 0 one in explore too; one on the edge is queued like any other.
#[test]
fn update_object_band_0x00618a90_beyond_band_twos_outer_edge_is_band_three_at_once() {
    for (cutscene, edge) in [(false, 29.5), (true, 39.5)] {
        let (mut w, [first, on_edge, beyond, party]) = with_creatures();
        let list = [
            candidate(first, 1.0, 2),
            candidate(on_edge, edge, 2),
            candidate(beyond, edge + 0.1, 2),
            candidate(party, edge + 0.1, 0),
        ];
        let mut m = LodManager::default();
        let pass = PassContext {
            cutscene,
            ..cx(!cutscene)
        };
        update(&mut m, &mut w, 0.5, pass, |_| Some(list.to_vec()), 1, &mut ticking(5));
        assert_eq!(band(&w, beyond), Some(3), "cutscene {cutscene}: past the edge, at once");
        assert_eq!(
            band(&w, party),
            Some(3),
            "cutscene {cutscene}: class 0 past the edge is band 3"
        );
        assert_eq!(
            band(&w, first),
            Some(0),
            "cutscene {cutscene}: the one entry the budget lets through"
        );
        assert_eq!(
            m.waiting(),
            [0, 0, 1],
            "cutscene {cutscene}: the object on the edge waits in its queue"
        );
        assert_eq!(band(&w, on_edge), None);
    }
}

/// 0x00618B05..0x00618B27: a class 0 object within band 2's outer edge in explore (game mode 0) is band 0 at once,
/// even 20 m off; outside explore it is queued and classified by its distance like the rest.
#[test]
fn update_object_band_0x00618a90_class_zero_in_explore_is_band_zero_at_once() {
    for (explore, expected) in [(true, 0), (false, 2)] {
        let (mut w, [c]) = with_creatures();
        let mut m = LodManager::default();
        update(
            &mut m,
            &mut w,
            0.5,
            cx(explore),
            |_| Some(vec![candidate(c, 20.0, 0)]),
            0,
            &mut ticking(0),
        );
        assert_eq!(band(&w, c), Some(expected), "explore {explore}");
    }
}

/// 0x00618B36..0x00618B42: any other object is queued under its own class with its distance (no band yet), class 1
/// and 2 in explore too; class 0 outside explore is queued under class 0.
#[test]
fn update_object_band_0x00618a90_queues_the_rest_by_class() {
    let (mut w, [zero, one, two]) = with_creatures();
    let list = [candidate(two, 1.0, 2), candidate(one, 1.0, 1), candidate(zero, 1.0, 0)];
    let mut m = LodManager::default();
    update(
        &mut m,
        &mut w,
        0.5,
        cx(false),
        |_| Some(list.to_vec()),
        1,
        &mut ticking(5),
    );
    assert_eq!(
        m.waiting(),
        [0, 1, 1],
        "class 0's queue went first; classes 1 and 2 wait in their own"
    );
    assert_eq!((band(&w, one), band(&w, two)), (None, None));
    // In explore class 1 and 2 are not band 0 at once: queued, then classified by their distance.
    let (mut w, [one, two]) = with_creatures();
    let mut m = LodManager::default();
    let list = [candidate(one, 20.0, 1), candidate(two, 20.0, 2)];
    update(
        &mut m,
        &mut w,
        0.5,
        cx(true),
        |_| Some(list.to_vec()),
        0,
        &mut ticking(0),
    );
    assert_eq!((band(&w, one), band(&w, two)), (Some(2), Some(2)));
}

/// ClassifyDistancesTimed 0x00618F80: the queues empty class 0 first, and a spent budget stops the queues after it
/// too.
#[test]
fn lod_manager_classify_distances_timed_drains_class_0_before_the_others_and_stops_on_the_budget() {
    let (mut w, [a, b]) = with_creatures();
    let list = [candidate(b, 1.0, 2), candidate(a, 15.0, 0)];
    let mut m = LodManager::default();
    // Not explore: class 0 is queued like the rest.
    update(
        &mut m,
        &mut w,
        0.5,
        cx(false),
        |_| Some(list.to_vec()),
        1,
        &mut ticking(5),
    );
    assert_eq!(band(&w, a), Some(2), "class 0 went first, though farther");
    assert_eq!(band(&w, b), None, "the budget was spent before class 2");
    assert_eq!(m.waiting(), [0, 0, 1]);
}

/// `CCCreature::FadeOutFinishedAnimation` 0x006AA8F0:
/// - the sheathe's 109 (0x6D) finished out of combat with the weapons sheathed turns the combat trees off
///   (`SetCombatTrees(0)` at 0x006AA922);
/// - 0x006AA91C: with the weapons still drawn (`WeaponsDrawn` 0x007C34C0), the sheathe's end leaves the trees.
#[test]
fn fade_out_finished_animation_ends_the_trees_for_a_sheathe_out_of_combat_with_the_weapons_sheathed() {
    assert!(finished_animation_ends_stance(UNEQUIP_ROW, CombatState::Out, false));
    assert!(!finished_animation_ends_stance(UNEQUIP_ROW, CombatState::Out, true));
}

/// 0x006AA902: any other row's end, the draw's 108 `equip` among them, leaves the trees, whatever the combat state
/// and the weapons say (#437).
#[test]
fn fade_out_finished_animation_keeps_the_trees_for_any_other_row() {
    for row in [108, UNEQUIP_ROW - 1, UNEQUIP_ROW + 1, 0] {
        for state in [0, 1, 2] {
            for drawn in [false, true] {
                let ends = finished_animation_ends_stance(row, CombatState::from_script(state), drawn);
                assert!(!ends, "row {row}, state {state}, drawn {drawn}");
            }
        }
    }
}

/// `IsInCombat` 0x006A2580: in combat is the combat state exactly 1 (`SETZ` at 0x006A258B); there the trees stay,
/// and any other state is out of combat.
#[test]
fn fade_out_finished_animation_keeps_the_trees_in_combat_state_1_only() {
    assert!(!finished_animation_ends_stance(
        UNEQUIP_ROW,
        CombatState::InCombat,
        false
    ));
    for state in [0, 2, -1] {
        let ends = finished_animation_ends_stance(UNEQUIP_ROW, CombatState::from_script(state), false);
        assert!(ends, "state {state}");
    }
}

/// The weapons' test is `WeaponsDrawn` 0x007C34C0 by the weapon-set record: a weapon and shield (record 1) with
/// only the main hand drawn is not drawn, so the sheathe's end turns the trees off; a single weapon (record 0) with
/// its main hand drawn keeps them.
#[test]
fn fade_out_finished_animation_reads_the_weapons_by_the_record() {
    use crate::game::combat::combat_data::{DrawnHand, WeaponSet};
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let combat = &mut w.creature_data_mut(c).combat;
    combat.set_weapons_drawn(true, DrawnHand::Main);
    combat.set_weapon_set(WeaponSet::of_id(1));
    let drawn = |w: &World| w.creature_data(c).combat.weapons_drawn();
    assert!(finished_animation_ends_stance(UNEQUIP_ROW, CombatState::Out, drawn(&w)));
    w.creature_data_mut(c).combat.set_weapon_set(WeaponSet::of_id(0));
    assert!(!finished_animation_ends_stance(
        UNEQUIP_ROW,
        CombatState::Out,
        drawn(&w)
    ));
}

/// The trees of a humanoid with a combat tree.
fn humanoid() -> AppearanceTrees {
    AppearanceTrees {
        model: "humanoid.anb".into(),
        combat_model: "combat_humanoid.anb".into(),
        ..AppearanceTrees::default()
    }
}

/// The trees' names in their order.
fn names(set: &TreeSet) -> Vec<String> {
    set.names().map(str::to_owned).collect()
}

/// `SetCombatTrees` replays the animation playing only where the name of the tree its clip is found in changed,
/// compared without case (0x006A82DA), and with a ModelTree or CombatModelTree empty leaves the trees as they were:
/// no change, no replay.
#[test]
fn set_combat_trees_replays_only_for_a_changed_tree_0x006a82da() {
    assert!(!combat_trees_replay(Some("Humanoid"), Some("humanoid")));
    assert!(combat_trees_replay(Some("humanoid"), Some("combat_humanoid")));
    assert!(!combat_trees_replay(None, None));
    let full = humanoid();
    let mut set = TreeSet::for_appearance(&full, false, &|_| false);
    let before = names(&set);
    let no_combat_tree = AppearanceTrees {
        combat_model: String::new(),
        ..full
    };
    set.set_combat_trees(true, &no_combat_tree, &[]);
    assert_eq!(names(&set), before);
}

/// `MovementController::SetCombatSpeed` (0x00A631D0): the byte +0xF9 takes the argument, on or off, from whatever
/// it held (0x00A631D4), and readers see it. 0x00A631D4 comes before the test of the anim controller (+0x70,
/// 0x00A631DF): a creature with no movement clips, whose cache knows no row nor tree, still holds the flag.
#[test]
fn set_combat_speed_0x00a631d0_stores_the_flag_given_without_an_anim_controller() {
    let mut cache = ClipCache::<u32>::new([]);
    assert!(!cache.combat_trees(), "the constructor's flag is clear");
    cache.set_combat_flag(true);
    assert!(cache.combat_trees());
    assert_eq!(cache.trees().names().count(), 0, "the flag alone touches no tree");
    cache.set_combat_flag(false);
    assert!(!cache.combat_trees());
}

/// `SetCombatTrees` (0x006A7F30) calls `SetCombatSpeed` (0x006A7F97) and only then moves its trees: the flag set is
/// kept through the list's change, and setting it moves no tree itself (the swap is
/// `MovementAnimController::SetCombat`'s and `SetCombatTrees`' own).
#[test]
fn set_combat_speed_0x00a631d0_flag_outlives_set_combat_trees_reorder() {
    let a = humanoid();
    let mut cache = ClipCache::<u32>::default();
    let mut trees = TreeSet::for_appearance(&a, false, &|_| false);
    cache.follow(&trees, |_, _| None);
    let before = names(cache.trees());
    cache.set_combat_flag(true);
    assert_eq!(names(cache.trees()), before);
    trees.set_combat_trees(true, &a, &[]);
    cache.follow(&trees, |_, _| None);
    assert!(cache.combat_trees());
}

/// The same value again changes nothing: +0xF9 is rewritten as it was and `SetCombat` returns at once where its
/// byte +0x6C already holds it (0x00A6BE48).
#[test]
fn set_combat_speed_0x00a631d0_same_value_changes_nothing() {
    for on in [false, true] {
        let mut cache = ClipCache::<u32>::new([(1, (7, 1.0))]);
        cache.set_combat_flag(on);
        let rows: Vec<_> = (0..3).map(|r| cache.get(&r).copied()).collect();
        cache.set_combat_flag(on);
        assert_eq!(cache.combat_trees(), on);
        assert_eq!((0..3).map(|r| cache.get(&r).copied()).collect::<Vec<_>>(), rows);
    }
}

/// The release of an effect's lent tree (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, `ApplyAnimationTree` kind
/// 2): a clip playing from the tree is played again, its row if it loops, else the pause (row 1); one of the
/// creature's own is left.
#[test]
fn on_sync_effect_removed_0x006b9330_replays_a_clip_of_the_lent_tree() {
    let loops = |row: i32| row == 2054;
    assert_eq!(lent_tree_replay(Some(2054), true, loops), Some(2054));
    assert_eq!(lent_tree_replay(Some(2019), true, loops), Some(1));
    assert_eq!(lent_tree_replay(None, true, loops), Some(1));
    assert_eq!(lent_tree_replay(Some(2054), false, loops), None);
}

#[test]
fn a_cast_clip_that_is_the_pause_is_none() {
    let cast = CASTS[2];
    let clip = |row, file: &str, pause| own_clip(row, Some(file.into()), Some(pause));
    assert_eq!(clip(cast, "c_rat.pause.ani", "c_rat.pause.ani"), None);
    assert_eq!(
        clip(cast, "c_golema.ua_acast.ani", "c_golema.dormant.ani").as_deref(),
        Some("c_golema.ua_acast.ani")
    );
    // Another row (a swing) is kept even where it is the pause's file.
    assert_eq!(
        clip(100, "c_rat.pause.ani", "c_rat.pause.ani").as_deref(),
        Some("c_rat.pause.ani")
    );
    assert_eq!(own_clip(cast, None, Some("p.ani")), None);
    // An evade that is the pause (the wolf's) is none.
    assert_eq!(clip(181, "c_wolf.pause.ani", "c_wolf.pause.ani"), None);
}

/// `CCCreature::Play` (0x006AA7E0): a creature without the row's animation returns after the let-go (`JZ
/// 0x006AA889`), asking no combat trees. The stance's step plays only rows the creature has, so a creature with
/// none of the draw's rows is given no row whose play would ask the trees.
#[test]
fn a_creature_without_the_draws_rows_is_given_no_row_that_asks_the_trees() {
    for drawn in [true, false] {
        assert_eq!(
            draw_or_sheathe_step(drawn, CombatState::Out, |_| false),
            StanceStep::Hands { unarmed: None }
        );
    }
    // With only the unarmed rows, those are what is played, and they ask the trees as the drawn state goes.
    let unarmed = |r: i32| r == UNARMED_DRAW_ANIMATION || r == UNARMED_SHEATHE_ANIMATION;
    for drawn in [true, false] {
        let StanceStep::Hands { unarmed: Some(row) } = draw_or_sheathe_step(drawn, CombatState::Out, unarmed) else {
            panic!("the unarmed row is played");
        };
        assert_eq!(combat_trees_asked_by(row), Some(drawn));
    }
}

/// The pass's point and a model 5 m from it.
const EYE: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const MODEL: Vec3 = Vec3::new(3.0, 4.0, 0.0);

/// LodManager::BandDistance 0x006170F0: an object in no area (+0x254 -1, 0x0061711A) is not measured, even where
/// the controlled creature is in no area either: the two -1s are not taken as the same area.
#[test]
fn band_distance_0x006170f0_an_object_in_no_area_is_unmeasured() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 1, Vec3::ZERO);
    w.put_in_area(c, OBJECT_INVALID);
    assert_eq!(
        band_distance(&w, c, EYE, Some(MODEL), 0.0, false),
        UNMEASURED_BAND_DISTANCE
    );
    let hero = w.hero();
    w.put_in_area(hero, OBJECT_INVALID);
    assert_eq!(
        band_distance(&w, c, EYE, Some(MODEL), 0.0, false),
        UNMEASURED_BAND_DISTANCE
    );
}

/// 0x0061713A: an object in another area than the controlled creature's (GetControlledCreatureAreaId 0x0069D320) is
/// not measured, and the 1000 is returned with no factor: a dead small creature's is not x1.5 nor x1.2, a door's
/// not halved.
#[test]
fn band_distance_0x006170f0_another_area_is_unmeasured_with_no_factor() {
    let (mut w, _) = world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = creature(&mut w, elsewhere, 1, Vec3::ZERO);
    set_health(&mut w, c, 0.0);
    let door = w.add(ObjectType::Placeable, "d", "d", elsewhere, Vec3::ZERO);
    assert_eq!(
        band_distance(&w, c, EYE, Some(MODEL), 1.0, false),
        UNMEASURED_BAND_DISTANCE
    );
    assert_eq!(
        band_distance(&w, door, EYE, Some(MODEL), 0.0, true),
        UNMEASURED_BAND_DISTANCE
    );
}

/// 0x0061714D: an object with no model is not measured, and no factor is put on the 1000.
#[test]
fn band_distance_0x006170f0_no_model_is_unmeasured() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 1, Vec3::ZERO);
    set_health(&mut w, c, 0.0);
    assert_eq!(band_distance(&w, c, EYE, None, 1.0, false), UNMEASURED_BAND_DISTANCE);
}

/// 0x00617164: the 3-D distance from the point to the model (z counts), not to the object's own position.
#[test]
fn band_distance_0x006170f0_is_the_3d_distance_to_the_model() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 1, Vec3::new(100.0, 0.0, 0.0));
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(100.0, 0.0, 0.0));
    assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 0.0, false), 5.0);
    assert_eq!(
        band_distance(&w, p, EYE, Some(Vec3::new(0.0, 3.0, 4.0)), 0.0, false),
        5.0
    );
}

/// 0x0061719E..0x00617202: a creature's size over a man's ([0x00C33B10], 1.8848077) scales it x1.5 under 0.7 and
/// x0.5 over 2; a size between, and a size of 1e-6 or less (0x006171B8), leave it.
#[test]
fn band_distance_0x006170f0_scales_a_creature_by_its_size() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 1, Vec3::ZERO);
    for (size, distance, case) in [
        (1.3, 7.5, "ratio 0.69"),
        (1.34, 5.0, "ratio 0.71"),
        (3.7, 5.0, "ratio 1.96"),
        (3.8, 2.5, "ratio 2.02"),
        (0.0, 5.0, "no size"),
        (1e-7, 5.0, "1e-7"),
        // 0x006171F6: a ratio of exactly 2 is not over 2.
        (2.0 * MAN_SIZE, 5.0, "ratio 2"),
    ] {
        assert_eq!(band_distance(&w, c, EYE, Some(MODEL), size, false), distance, "{case}");
    }
}

/// 0x00617229, 0x0061722F: the dead factor is the double 1.2 (0x00AFEBC0), the product stored as a float: 3 m gives
/// the float nearest 3.6, where the float product by the float 1.2 is one step above it.
#[test]
fn band_distance_0x006170f0_multiplies_the_dead_factor_as_a_double() {
    let (mut w, area) = world();
    let other = creature(&mut w, area, 1, Vec3::ZERO);
    set_health(&mut w, other, 0.0);
    let got = band_distance(&w, other, EYE, Some(Vec3::new(3.0, 0.0, 0.0)), 0.0, false);
    assert_eq!(got, 3.6_f32);
    assert_ne!(got, 3.0_f32 * 1.2_f32);
}

/// 0x006170F0 only reads (it stores to its own stack alone): asked again it answers the same, and the object's
/// area, position, LOD class and death are as they were.
#[test]
fn band_distance_0x006170f0_changes_nothing() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 1, Vec3::new(9.0, 0.0, 0.0));
    set_health(&mut w, c, 0.0);
    let before = (w.place(c).unwrap().position, w.model_state(c).unwrap().lod_class);
    let first = band_distance(&w, c, EYE, Some(MODEL), 1.0, false);
    assert_eq!(band_distance(&w, c, EYE, Some(MODEL), 1.0, false), first);
    let o = w.model_state(c).unwrap();
    let place = w.place(c).unwrap();
    assert_eq!((place.position, o.lod_class), before);
    assert_eq!(place.area, area);
    assert!(w.creature_dead(c));
}

/// 0x0061720A..0x00617229: a dead creature that is not an active party member (IsActivePartyMember 0x006A2CE0) is
/// x1.2, on top of its size's factor; a living one and a dead active party member are as they are.
#[test]
fn band_distance_0x006170f0_scales_the_dead_who_are_not_active_party_members() {
    let (mut w, area) = world();
    let hero = w.hero();
    let other = creature(&mut w, area, 1, Vec3::ZERO);
    assert_eq!(band_distance(&w, other, EYE, Some(MODEL), 0.0, false), 5.0);
    set_health(&mut w, other, 0.0);
    set_health(&mut w, hero, 0.0);
    let dead = (5.0 * DEAD_BAND_FACTOR) as f32;
    assert_eq!(band_distance(&w, other, EYE, Some(MODEL), 0.0, false), dead);
    let dead_small = (5.0 * 1.5 * DEAD_BAND_FACTOR) as f32;
    assert_eq!(band_distance(&w, other, EYE, Some(MODEL), 1.0, false), dead_small);
    let kept = band_distance(&w, hero, EYE, Some(MODEL), 0.0, false);
    assert_eq!(kept, 5.0, "a dead active party member keeps its distance");
}

/// 0x00617240: a door (BaseType +0x638 1) has its distance halved; another placeable's is as it is.
#[test]
fn band_distance_0x006170f0_halves_a_doors() {
    let (mut w, area) = world();
    let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
    assert_eq!(band_distance(&w, door, EYE, Some(MODEL), 0.0, true), 2.5);
    assert_eq!(band_distance(&w, door, EYE, Some(MODEL), 0.0, false), 5.0);
}

/// `CSSubActionHandler::PlayAnimation` (0x007A4390): a play whose float 3 is above 0 is set up at that speed, its
/// length divided by it; at 0 or under, at 1.0. [0x007A4390: `if (data->GetFloat(3) > 0) { speed = ...; length /=
/// speed }`; `QueueAimFireIfSeen` 0x007A4DD0 sets it to the aim's length over the attack's duration]
#[test]
fn play_animation_0x007a4390_float_3_is_the_set_ups_speed() {
    for (float, speed, seconds) in [(2.0, 2.0, 0.25), (0.0, 1.0, 0.5), (-1.0, 1.0, 0.5)] {
        let command = CommandData {
            kind: crate::game::commands::PLAY_ANIMATION,
            ints: vec![EVADE_V1],
            floats: vec![0.0, 0.0, 0.0, float],
            ..Default::default()
        };
        let mut playing = PlayingAnimation::new(&command);
        assert_eq!(playing.speed(), speed, "{float}");
        let AnimationStep::Run { seconds: wake, .. } = evade_step(&mut playing, 0.5) else {
            panic!("{float}: the set-up runs");
        };
        assert!((wake - seconds).abs() < 1e-3, "{float}: {wake}");
    }
}
