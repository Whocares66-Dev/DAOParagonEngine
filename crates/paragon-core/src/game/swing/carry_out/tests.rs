mod aim;

use super::super::{AIM, ATTACK_SWING, AttackOrder, FIRE};
use super::strike::melee_swing;
use super::*;
use crate::game::carrier::recorded::Recorded;
use crate::game::carry_out::sub_actions::{Runs, run_current_command};
use crate::game::carry_out::{Entry, SubAction, SubActionList};
use crate::game::combat::ability::DISABLED;
use crate::game::combat::attack::TARGET_DESTROYED;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::combat::attack::turn_toward::{PENDING_TURN_LEFT, PENDING_TURN_RIGHT};
use crate::game::commands::ATTACK;
use crate::game::commands::CommandData;
use crate::game::commands::contract_tests::Stage;
use crate::game::items::SLOT_RANGEDAMMO;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::delivery::functions;
use crate::world::resources::ClipEvents;
use crate::world::state::object::ObjectType;

/// The attacker's side of the runner for these tests: its attack's steps over the recorded host, the standing draw
/// (48) as long as the host's `stance` (none: done at once).
struct Attacker<'r, 'f> {
    f: &'r mut Functions<'f>,
    host: &'r mut Recorded,
    object: u32,
}

impl Runs for Attacker<'_, '_> {
    fn world(&mut self) -> &mut World {
        self.f.game.world
    }

    fn run(&mut self, entry: &mut Entry) -> Answer {
        if let Some(answer) = continue_swing(&self.f.game, self.object, entry) {
            return answer;
        }
        let Entry {
            action,
            spent_ms,
            length_ms,
            record,
            ..
        } = entry;
        let (f, host, object) = (&mut *self.f, &mut *self.host, self.object);
        match action {
            SubAction::AttackPrepare(order) => prepare_run(&mut f.game, host, object, *order),
            SubAction::AttackTurn { order, turning } => turn_run(&mut f.game, host, object, order.target, turning),
            SubAction::Strike(strike) => start_strike(
                &mut f.game,
                host,
                object,
                *strike,
                &mut record.data,
                *spent_ms,
                length_ms,
            ),
            SubAction::DrawOrSheathe { begun } if !*begun => {
                *begun = true;
                host.asked.push("draw");
                match host.stance {
                    Some(seconds) => {
                        *length_ms = (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
                        Answer::GoingOn
                    }
                    None => Answer::Done,
                }
            }
            SubAction::DrawOrSheathe { .. } if *spent_ms < *length_ms => Answer::GoingOn,
            SubAction::DrawOrSheathe { .. } => Answer::Done,
            _ => Answer::GoingOn,
        }
    }
}

/// The attacker's step at the clock's `now` (`host.now` moved there; the step's milliseconds the time since, at
/// least a frame's): its list run as `StepCommands` (0x0073D320) runs it, a failure ending the command. The
/// runner's answer.
fn step(f: &mut Functions<'_>, host: &mut Recorded, attacker: u32, now: f32) -> Answer {
    /// A frame's milliseconds, the least a step is told.
    const FRAME_MS: i32 = 16;
    let ms = ((now - host.now) * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
    host.now = now;
    let mut runs = Attacker {
        f: &mut *f,
        host,
        object: attacker,
    };
    let answer = run_current_command(&mut runs, attacker, ms.max(FRAME_MS));
    host.hear_plays(f.game.world, attacker);
    if let Answer::Failed(status) = answer {
        let tables = f.game.tables;
        f.game.world.complete(tables, attacker, status);
    }
    answer
}

/// Where the tests' attacker stands: the middle of [`open_ground`].
const HERE: Vec3 = Vec3::new(10.0, 10.0, 0.0);

/// A walk grid of open ground, 20 m a side in half-metre cells.
fn open_ground() -> crate::ai::pathfinding::grid::WalkGrid {
    let side = 40;
    crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; (side * side) as usize], side)
}

/// A host whose body stands at [`HERE`].
fn host() -> Recorded {
    Recorded {
        here: HERE,
        ..Recorded::default()
    }
}

/// An attacker at [`HERE`] with an attack at a target a metre along +x under way, the command forcing `forced` as
/// its result (0 for none), its list the steps `AttackStart` (0x00742FD0) adds; and the attack's order.
fn attacking(world: &mut World, forced: i32) -> (u32, u32, AttackOrder) {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let attacker = world.add(ObjectType::Creature, "attacker", "", area, HERE);
    let target = world.add(ObjectType::Creature, "target", "", area, HERE + Vec3::X);
    world.add_command(
        attacker,
        CommandData {
            kind: ATTACK,
            ints: vec![forced],
            objects: vec![target],
            ..CommandData::default()
        },
    );
    world.start_next(attacker, &crate::game::NoTables);
    let SubAction::AttackPrepare(order) = world.orders(attacker).unwrap().sub_actions.entries()[1].action else {
        panic!("an attack queues its preparation after the approach");
    };
    approached(world, attacker, order);
    (attacker, target, order)
}

/// The attacker's list made these steps.
fn list(world: &mut World, attacker: u32, steps: Vec<Entry>) {
    world.orders_mut(attacker).unwrap().sub_actions = SubActionList::of(steps);
}

/// The attack's list past its approach: its preparation alone (the approach answered 1).
fn approached(world: &mut World, attacker: u32, order: AttackOrder) {
    list(
        world,
        attacker,
        vec![Entry::giving_way(SubAction::AttackPrepare(order))],
    );
}

/// The attack's list at its blow of `kind`, set up as `swing` gives it (none: not yet run).
fn at_blow(world: &mut World, attacker: u32, order: AttackOrder, kind: StrikeKind, swing: Option<Swing>) {
    let underway = kind == StrikeKind::Swing && swing.is_some();
    let mut entry = Entry::new(
        SubAction::Strike(Strike {
            kind,
            target: order.target,
        }),
        kind.uninterruptible(),
    );
    if let Some(swing) = swing {
        world.creature_data_mut(attacker).attack.hands = swing.hands;
    }
    if underway {
        entry.record.data.set_flag(0, 1);
        entry.length_ms = 2000;
    }
    list(world, attacker, vec![entry]);
}

/// The types of the steps on the attacker's list.
fn steps(world: &World, attacker: u32) -> Vec<u32> {
    world
        .orders(attacker)
        .unwrap()
        .sub_actions
        .entries()
        .iter()
        .map(|e| e.action.number())
        .collect()
}

/// A melee swing under way for two seconds, the main hand's record `result` at `target`.
fn swinging(target: u32, result: i32) -> Swing {
    let mut swing = Swing::default();
    swing.hands[0].result = result;
    swing.hands[0].target = target;
    swing
}

/// The attacker disabled: an effect whose flags hold the swing's bit (`FLAG_SWING_DISABLED`).
fn disable(world: &mut World, attacker: u32) {
    world
        .effects_mut(attacker)
        .unwrap()
        .push(crate::game::effects::EffectData {
            flags: crate::game::combat::attack::swing::FLAG_SWING_DISABLED,
            ..Default::default()
        });
}

fn current_kind(world: &World, object: u32) -> Option<i32> {
    world.orders(object).unwrap().current.as_ref().map(|c| c.kind)
}

/// `AttackStart` (0x00742FD0) adds the preparation (50) giving way to a soft clear (byte 0), behind its approach (the
/// walks' own, `walks::uses`); `AttackPrepare` (0x007A6150) then adds the draw (48, byte 1) in front of the turn (39,
/// byte 0) and the swing (1, byte 1) for a creature whose weapons are not drawn.
#[test]
fn an_attacks_steps_are_the_exes_with_their_bytes() {
    let mut world = World::default();
    let (attacker, _, order) = attacking(&mut world, 1);
    let bytes = |world: &World| -> Vec<(u32, bool)> {
        let o = world.orders(attacker).unwrap();
        o.sub_actions
            .entries()
            .iter()
            .map(|e| (e.action.number(), e.uninterruptible))
            .collect()
    };
    assert_eq!(bytes(&world), [(50, false)]);
    approached(&mut world, attacker, order);
    let mut host = Recorded {
        stance: Some(1.0),
        ..host()
    };
    let mut f = functions(&mut world);
    assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::GoingOn);
    // The draw ran (taken out, put back at the front): 48 waits before 39 and 1.
    assert_eq!(bytes(f.game.world), [(48, true), (39, false), (1, true)]);
}

/// `AttackPrepare` (0x007A6150) and the approach before it fail -7 for a target gone: the command is ended with
/// that status.
#[test]
fn an_attack_whose_target_is_gone_ends_target_destroyed() {
    let mut world = World::default();
    let (attacker, target, _) = attacking(&mut world, 0);
    world.destroy(target);
    let mut host = host();
    let mut f = functions(&mut world);
    let destroyed = TARGET_DESTROYED;
    assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::Failed(destroyed));
    assert_eq!(f.game.world.command_ends(attacker).last().map(|e| e.status), Some(-7));
    assert_eq!(current_kind(f.game.world, attacker), None);
}

/// If a blow's first run finds both its attacker disabled (its effects' flags' bit 4) and its target gone, then the
/// attack shall end with the attacker's failure (-8), not the target's (-7), a swing and a shot alike. [Swing
/// 0x007A87C0: 0x007A8830 before 0x007A888A; ShotPending 0x007A6490: 0x007A6510 before 0x007A6530]
#[test]
fn a_disabled_attackers_blow_at_a_target_gone_ends_disabled() {
    for kind in [StrikeKind::Swing, StrikeKind::Shot] {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        at_blow(&mut world, attacker, order, kind, None);
        disable(&mut world, attacker);
        world.destroy(target);
        let mut host = host();
        let mut f = functions(&mut world);
        let disabled = DISABLED;
        assert_eq!(
            step(&mut f, &mut host, attacker, 0.0),
            Answer::Failed(disabled),
            "{kind:?}"
        );
    }
}

/// `AttackPrepare` (0x007A6150) puts the standing draw in front (sub-action 48), and the turn and the swing wait
/// for it; it runs once. Then the turn to face (0x007A51F0) holds the command while the angle is over a degree, and
/// the swing follows the run that finds it within one.
#[test]
fn an_attack_in_reach_waits_for_its_draw_then_turns_then_swings() {
    let mut world = World::default();
    let (attacker, _, order) = attacking(&mut world, 1);
    approached(&mut world, attacker, order);
    crate::test_support::give_walk_grid(&mut world, attacker, open_ground());
    let mut host = Recorded {
        stance: Some(1.0),
        ..host()
    };
    host.clips.insert(ATTACK_SWING, 2.0);
    let mut f = functions(&mut world);
    assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::GoingOn);
    assert_eq!(host.asked, ["draw"]);
    assert_eq!(step(&mut f, &mut host, attacker, 0.5), Answer::GoingOn);
    assert_eq!(host.asked, ["draw"], "the draw is waited for");
    // The draw over with the step's last milliseconds: what follows it waits for the next step (0x0073CB60).
    assert_eq!(step(&mut f, &mut host, attacker, 1.0), Answer::Done);
    assert_eq!(steps(f.game.world, attacker), [39, 1]);
    // The body faces +y and the target is along +x, so the controller is given the way.
    assert_eq!(step(&mut f, &mut host, attacker, 1.0), Answer::GoingOn);
    assert_eq!(host.asked, ["draw", "turn_toward"]);
    assert_eq!(steps(f.game.world, attacker), [39, 1]);
    // Within a degree: the goal is let go and the forced result swings, the clip less its fade of a fifth.
    host.asked.clear();
    assert_eq!(
        step(&mut f, &mut host, attacker, 1.0),
        Answer::GoingOn,
        "{:?}",
        host.lines
    );
    assert_eq!(host.asked, ["turn_toward", "turn_done", "play_at"]);
    assert_eq!(host.played, [ATTACK_SWING]);
    let steps = &f.game.world.orders(attacker).unwrap().sub_actions;
    assert!(steps.entries()[0].record.data.is_flag_set(0));
    assert_eq!(steps.entries()[0].length_ms, 1600);
}

/// apr_base (2): row 47 has `HasTurnAttacks` set (the ogre's), every other row clear.
const OGRE: crate::test_support::Tables = crate::test_support::Tables {
    strings: &[
        (crate::tables::anim_base::ID, "AnimName", PENDING_TURN_RIGHT, "right"),
        (crate::tables::anim_base::ID, "AnimName", PENDING_TURN_LEFT, "left"),
    ],
    ints: &[
        (crate::TABLE_APPEARANCE, "HasTurnAttacks", 47, 1),
        (crate::TABLE_APPEARANCE, "HasTurnAttacks", crate::test_support::ANY, 0),
    ],
    ..crate::test_support::Tables::NONE
};

/// An attacker of `appearance` at [`HERE`] facing +y, in reach of its target a metre along +x (90 degrees off: a
/// side target), its list past the approach; its command result 1, as `COMMAND_PENDING` leaves it for the side turn
/// attack.
fn in_reach(world: &mut World, appearance: i32) -> (u32, u32, AttackOrder) {
    let (attacker, target, order) = attacking(world, 1);
    world.model_state_mut(attacker).unwrap().appearance = appearance;
    world.orders_mut(attacker).unwrap().command_result = 1;
    crate::test_support::set_health(world, target, 10.0);
    approached(world, attacker, order);
    (attacker, target, order)
}

/// A host with clips for both side turns and the swing, and a standing draw of `stance` seconds (none: nothing
/// drawn). The attacker's area is given open ground.
fn reach_host(world: &mut World, attacker: u32, stance: Option<f32>) -> Recorded {
    crate::test_support::give_walk_grid(world, attacker, open_ground());
    let mut host = Recorded { stance, ..host() };
    for row in [PENDING_TURN_RIGHT, PENDING_TURN_LEFT, ATTACK_SWING] {
        host.clips.insert(row, 2.0);
    }
    host
}

fn side_turn(world: &World, attacker: u32) -> Option<i32> {
    world
        .orders(attacker)?
        .sub_actions
        .entries()
        .iter()
        .find_map(|e| match &e.action {
            SubAction::PlayAnimation(play) => Some(play.playing.animation),
            _ => None,
        })
}

/// `AttackPrepare` (0x007A6150) fails -7 (0x007A646F) for a target that is dead (`ForScript_IsDead`, health at or
/// below 0, 0x007A61DC) before the draw (0x007A61EA) or any sub-action: the command ends, nothing is drawn, turned
/// or played.
#[test]
fn attack_prepare_0x007a6150_fails_a_dead_target_before_drawing() {
    let mut world = World::default();
    let (attacker, target, _) = in_reach(&mut world, 47);
    crate::test_support::set_health(&mut world, target, 0.0);
    let mut host = reach_host(&mut world, attacker, Some(1.0));
    let mut f = functions(&mut world);
    f.game.tables = &OGRE;
    let destroyed = TARGET_DESTROYED;
    assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::Failed(destroyed));
    assert!(host.asked.is_empty() && host.played.is_empty());
    assert_eq!(f.game.world.command_ends(attacker).last().map(|e| e.status), Some(-7));
}

/// The dead test is `ForScript_IsDead` (0x00695300 at 0x007A61D5): health at or below 0 for a target of any kind. A
/// placeable with no health left fails -7 (0x007A646F) before the draw is asked for (0x007A61EA); one with health
/// is prepared for, its draw waited for.
#[test]
fn attack_prepare_0x007a6150_fails_a_placeable_with_no_health_before_drawing() {
    for (health, goes_on) in [(0, false), (3, true)] {
        let mut world = World::default();
        let (attacker, creature, order) = in_reach(&mut world, 1);
        let area = world.place(creature).unwrap().area;
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, HERE + Vec3::X);
        if let Some(h) = world.placeable_mut(placeable) {
            h.durability.health = health;
        }
        approached(
            &mut world,
            attacker,
            AttackOrder {
                target: placeable,
                ..order
            },
        );
        let mut host = reach_host(&mut world, attacker, Some(1.0));
        let mut f = functions(&mut world);
        let answer = step(&mut f, &mut host, attacker, 0.0);
        let drew = host.asked.contains(&"draw");
        assert_eq!(drew, goes_on, "{health}: {:?}", host.lines);
        if goes_on {
            assert_eq!(answer, Answer::GoingOn, "the draw is waited for");
        } else {
            let destroyed = TARGET_DESTROYED;
            assert_eq!(answer, Answer::Failed(destroyed), "{health}");
        }
        assert!(host.played.is_empty());
    }
}

/// The standing draw is asked for first (`SetWeaponState(1, overlay 0)` at 0x007A61EA) and the side turn attack
/// queued behind it waits for it: nothing plays until the draw's clip is over.
#[test]
fn attack_prepare_0x007a6150_the_side_attack_waits_for_the_draw() {
    let mut world = World::default();
    let (attacker, _, _) = in_reach(&mut world, 47);
    let mut host = reach_host(&mut world, attacker, Some(1.0));
    let mut f = functions(&mut world);
    f.game.tables = &OGRE;
    assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::GoingOn);
    assert!(host.played.is_empty());
    assert_eq!(step(&mut f, &mut host, attacker, 0.5), Answer::GoingOn);
    assert!(host.played.is_empty());
    assert_eq!(step(&mut f, &mut host, attacker, 1.0), Answer::Done, "the draw over");
    assert!(host.played.is_empty());
    assert_eq!(
        step(&mut f, &mut host, attacker, 1.0),
        Answer::GoingOn,
        "{:?}",
        host.lines
    );
    assert!(side_turn(f.game.world, attacker).is_some());
    assert_eq!(
        steps(f.game.world, attacker),
        [crate::game::commands::SUBACTION_ANIMATION]
    );
}

/// A ranged attack (int 1 == 1, 0x007A61FE) turns to face and shoots (39, 2): never the side turn attack, even for
/// an appearance with `HasTurnAttacks` and a target 90 degrees off.
#[test]
fn attack_prepare_0x007a6150_a_ranged_attack_never_strikes_to_the_side() {
    let mut world = World::default();
    let (attacker, _, order) = in_reach(&mut world, 47);
    approached(
        &mut world,
        attacker,
        AttackOrder {
            ranged: Some(20.0),
            ..order
        },
    );
    let mut host = reach_host(&mut world, attacker, None);
    let mut f = functions(&mut world);
    f.game.tables = &OGRE;
    assert_eq!(
        step(&mut f, &mut host, attacker, 0.0),
        Answer::GoingOn,
        "the turn goes on"
    );
    assert!(host.asked.contains(&"turn_toward"));
    assert!(side_turn(f.game.world, attacker).is_none());
    assert_eq!(steps(f.game.world, attacker), [39, 2]);
}

/// A melee attacker with `HasTurnAttacks` and its target 90 degrees off queues the side turn attack alone (13,
/// 0x007A644C): it plays the side clip (the target on its right, 179) with no turn to face and no swing clip.
#[test]
fn attack_prepare_0x007a6150_strikes_a_side_target_with_the_turn_attack_alone() {
    let mut world = World::default();
    let (attacker, _, _) = in_reach(&mut world, 47);
    let mut host = reach_host(&mut world, attacker, None);
    let mut f = functions(&mut world);
    f.game.tables = &OGRE;
    assert_eq!(
        step(&mut f, &mut host, attacker, 0.0),
        Answer::GoingOn,
        "{:?}",
        host.lines
    );
    assert!(!host.asked.contains(&"turn_toward"));
    assert_eq!(side_turn(f.game.world, attacker), Some(PENDING_TURN_RIGHT));
}

/// AttackPendingTurn (0x007A3440) queues a placed PlayAnimation. Its 1200 ms
/// finish on the 24th 50 ms update, even when the frame clock rounds down.
#[test]
fn side_attack_uses_the_timed_animation_step() {
    let mut s = crate::game::commands::contract_tests::Stage::new();
    s.data = Some(&OGRE);
    let attacker = s.creature(HERE);
    let target = s.creature(HERE + Vec3::X);
    s.w.add_command(
        attacker,
        CommandData {
            kind: ATTACK,
            objects: vec![target],
            ..Default::default()
        },
    );
    s.w.start_next(attacker, &OGRE);
    s.w.orders_mut(attacker).unwrap().command_result = 1;
    let order = AttackOrder {
        target,
        ranged: None,
        spaces: 0.0,
    };
    at_blow(&mut s.w, attacker, order, StrikeKind::TurnAttack, None);
    s.bodies
        .get_mut(&attacker)
        .unwrap()
        .clips
        .insert(PENDING_TURN_RIGHT, 1.2);
    s.frame(50.0);
    assert_eq!(s.fighters[&attacker].played, [PENDING_TURN_RIGHT]);
    let creature = s.w.creature(attacker).unwrap();
    assert_eq!(creature.facing_asked, Some(Vec3::ZERO));
    assert_eq!(creature.root_motion.end_ms(), crate::game::sync::end_ms(0.25, 1200));
    for _ in 0..23 {
        s.frame(50.0);
    }
    let turn = &s.w.orders(attacker).unwrap().sub_actions.entries()[0];
    assert_eq!(turn.action.number(), crate::game::commands::SUBACTION_ANIMATION);
    assert_eq!((turn.spent_ms, turn.length_ms), (1150, 1200));
    assert!(turn.uninterruptible);
    s.frame(50.0);
    assert!(steps(&s.w, attacker).is_empty());
    assert_eq!(s.fighters[&attacker].played, [PENDING_TURN_RIGHT]);
}

/// Without `HasTurnAttacks`, or with the target ahead (under 45 degrees off), the attacker turns to face (39)
/// before its swing (1, 0x007A63E9): the turn is asked and no side clip plays.
#[test]
fn attack_prepare_0x007a6150_otherwise_turns_to_face_then_swings() {
    for (appearance, at) in [(1, HERE + Vec3::X), (47, HERE + Vec3::Y)] {
        let mut world = World::default();
        let (attacker, target, _) = in_reach(&mut world, appearance);
        world.place_mut(target).unwrap().position = at;
        let mut host = reach_host(&mut world, attacker, None);
        // The host's body faces as the world's does, +y.
        host.orientation = Some(Vec3::Y);
        let mut f = functions(&mut world);
        f.game.tables = &OGRE;
        // The preparation and the turn, then the swing within a degree.
        for now in [0.0, 0.1, 0.2] {
            step(&mut f, &mut host, attacker, now);
        }
        assert_eq!(steps(f.game.world, attacker), [1], "{appearance}: {:?}", host.lines);
        assert!(side_turn(f.game.world, attacker).is_none(), "{appearance}");
        assert!(host.played.contains(&ATTACK_SWING), "{appearance}");
        if appearance == 1 {
            assert!(host.asked.contains(&"turn_toward"), "a side target is turned to");
        }
    }
}

/// The choice is `AttackPrepare`'s own run's (the angle at 0x007A630F, the sub-actions queued then): a target that
/// moves while the draw plays changes neither the side attack chosen nor the turn and swing chosen.
#[test]
fn attack_prepare_0x007a6150_chooses_once_before_the_draw() {
    for (start, moved, side) in [
        (HERE + Vec3::X, HERE + Vec3::Y, true),
        (HERE + Vec3::Y, HERE + Vec3::X, false),
    ] {
        let mut world = World::default();
        let (attacker, target, _) = in_reach(&mut world, 47);
        world.place_mut(target).unwrap().position = start;
        let mut host = reach_host(&mut world, attacker, Some(1.0));
        host.orientation = Some(Vec3::Y);
        {
            let mut f = functions(&mut world);
            f.game.tables = &OGRE;
            assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::GoingOn, "the draw");
        }
        world.place_mut(target).unwrap().position = moved;
        let mut f = functions(&mut world);
        f.game.tables = &OGRE;
        step(&mut f, &mut host, attacker, 1.0);
        step(&mut f, &mut host, attacker, 1.0);
        assert_eq!(
            side_turn(f.game.world, attacker).is_some(),
            side,
            "{start:?} then {moved:?}: {:?}",
            host.lines
        );
    }
}

/// Table 104 with one row for a main hand's hit, its animation `row`: the row every forced hit picks. Its second
/// row, an off hand's miss, makes the key's hands field two bits wide, as the game's table is
/// (`ComputeColumnWidths` 0x00A3AE10): a key of both hands is past a field one bit wide and finds nothing.
fn one_hit_row(row: i32) -> crate::test_support::TableRows {
    use crate::game::swing::{NO_LIST_ANSWER, SWING_TABLE};
    /// The table's row id of the one row, and its hands and result: the main hand's hit.
    const ID: i32 = 1;
    const MAIN_HAND: i32 = 1;
    const HIT: i32 = 1;
    /// The second row's id, hands and result: the off hand's miss.
    const OFF_ID: i32 = 2;
    const OFF_HAND: i32 = 2;
    const MISS: i32 = 3;
    crate::test_support::TableRows::default()
        .int(SWING_TABLE, "WeaponWield", ID, MAIN_HAND)
        .int(SWING_TABLE, "AttackerResult", ID, HIT)
        .int(SWING_TABLE, "AttackerAnimation", ID, row)
        .int(SWING_TABLE, "WeaponWield", OFF_ID, OFF_HAND)
        .int(SWING_TABLE, "AttackerResult", OFF_ID, MISS)
        .ids(SWING_TABLE, &[NO_LIST_ANSWER, ID, OFF_ID])
}

/// Drives an attack in reach, forcing a hit, through its draw and its turn to the swing, with `host`'s clips and
/// the swings' table `data`; answers the swing's end.
fn swing_played(host: &mut Recorded, data: &dyn crate::world::game::Data) -> i32 {
    let mut world = World::default();
    let (attacker, _, order) = attacking(&mut world, 1);
    approached(&mut world, attacker, order);
    host.stance = Some(1.0);
    crate::test_support::give_walk_grid(&mut world, attacker, open_ground());
    let mut f = functions(&mut world);
    f.game.tables = data;
    for now in [0.0, 1.0, 1.0, 1.0] {
        step(&mut f, host, attacker, now);
    }
    f.game.world.orders(attacker).unwrap().sub_actions.entries()[0].length_ms
}

/// PlayAttackAnimationRow (0x006A41A0) falls back to Attack v1 only for a missing node.
/// Starting at 1 s, each chosen clip runs for its own length less its 20% fade.
#[test]
fn the_swing_is_timed_by_the_clip_that_actually_plays() {
    let row = ATTACK_SWING + 1;
    for (available, played, ms) in [(false, ATTACK_SWING, 1600), (true, row, 800)] {
        let mut host = host();
        host.clips.insert(ATTACK_SWING, 2.0);
        if available {
            host.clips.insert(row, 1.0);
        }
        let length_ms = swing_played(&mut host, &one_hit_row(row));
        assert_eq!(host.played, [played]);
        assert_eq!(length_ms, ms, "row {played}");
    }
}

/// Swing returns RemainingMs <= 0 (0x007A8BB0). At 10.001 s the 800 ms swing's f32 deadline
/// rounds past 10.801 s, even though the creature has had all fifty 16 ms updates.
#[test]
fn swing_finishes_on_the_last_millisecond_granted_to_the_attacker() {
    let mut world = World::default();
    let (attacker, _, order) = attacking(&mut world, 1);
    at_blow(&mut world, attacker, order, StrikeKind::Swing, None);
    crate::test_support::give_walk_grid(&mut world, attacker, open_ground());
    let mut host = host();
    host.clips.insert(ATTACK_SWING, 1.0);
    let mut f = functions(&mut world);
    assert_eq!(step(&mut f, &mut host, attacker, 10.001), Answer::GoingOn);
    for ms in (10_017..10_801).step_by(16) {
        assert_eq!(step(&mut f, &mut host, attacker, ms as f32 / 1000.0), Answer::GoingOn);
    }
    let entry = &f.game.world.orders(attacker).unwrap().sub_actions.entries()[0];
    assert_eq!((entry.length_ms, entry.spent_ms), (800, 784));
    assert_eq!(step(&mut f, &mut host, attacker, 10.801), Answer::Done);
}

/// A swing under way (`CSSubActionHandler::Swing` 0x007A87C0, its later runs): the command strikes nothing itself,
/// whatever its attacker's record says, and is done when the swing's time is out, not before: its list empty, the
/// command finished for its owner's next step to end with success.
#[test]
fn a_swing_under_way_strikes_nothing_itself_and_is_done_when_its_time_is_out() {
    let mut world = World::default();
    let (attacker, target, order) = attacking(&mut world, 0);
    let swing = swinging(target, crate::game::combat::attack::RESULT_MISS);
    at_blow(&mut world, attacker, order, StrikeKind::Swing, Some(swing));
    let mut host = host();
    let mut f = functions(&mut world);
    assert_eq!(step(&mut f, &mut host, attacker, 1.1), Answer::GoingOn);
    assert_eq!(f.game.world.ecs().resource::<ClipEvents>().waiting(), 0);
    assert_eq!(step(&mut f, &mut host, attacker, 2.0), Answer::Done);
    assert_eq!(current_kind(f.game.world, attacker), Some(ATTACK));
    assert!(f.game.world.finished(attacker));
}

/// `CSSubActionHandler::Swing` (0x007A87C0) tests its attacker before the wait on every run (0x007A8830 before
/// 0x007A8867): an attacker disabled mid-clip (its effects' bit 4) ends the swing -8, its blow not yet struck never
/// landing.
#[test]
fn swing_0x007a87c0_an_attacker_disabled_mid_clip_ends_minus_eight() {
    let mut world = World::default();
    let (attacker, target, order) = attacking(&mut world, 0);
    at_blow(
        &mut world,
        attacker,
        order,
        StrikeKind::Swing,
        Some(swinging(target, 1)),
    );
    disable(&mut world, attacker);
    let mut host = host();
    let mut f = functions(&mut world);
    let disabled = DISABLED;
    assert_eq!(step(&mut f, &mut host, attacker, 0.6), Answer::Failed(disabled));
    assert_eq!(f.game.world.command_ends(attacker).last().map(|e| e.status), Some(-8));
    assert_eq!(current_kind(f.game.world, attacker), None, "the command is over");
}

/// Swing checks the attacker's effects (0x007A8830) before flag 0 sends the swing to its wait (0x007A8867).
#[test]
fn swing_checks_the_attacker_on_its_final_tick_without_a_carrier() {
    use crate::game::carry_out::tests::{Bare, step_with_tables};

    let mut world = World::default();
    let (attacker, target, order) = attacking(&mut world, 0);
    at_blow(
        &mut world,
        attacker,
        order,
        StrikeKind::Swing,
        Some(swinging(target, 1)),
    );
    let mut host = Bare {
        stepped_at: Some(0.0),
        ..Bare::default()
    };
    // Bare::attacking always stamps the carrier with the current time on entry.
    host.carrier.now = -1.0;
    step_with_tables(&mut world, &mut host, attacker, 1.0, None);
    assert_eq!(host.carrier.now, -1.0);
    let entry = &world.orders(attacker).unwrap().sub_actions.entries()[0];
    assert!(entry.record.data.is_flag_set(0));
    assert_eq!((entry.spent_ms, entry.remaining_ms()), (1000, 1000));

    disable(&mut world, attacker);
    step_with_tables(&mut world, &mut host, attacker, 2.0, None);
    assert_eq!(host.carrier.now, -1.0);
    assert_eq!(world.command_ends(attacker).last().map(|e| e.status), Some(DISABLED));
    assert_eq!(current_kind(&world, attacker), None);
}

/// A later run of the swing (its flag 0 set, 0x007A8867 `JNZ 0x007a8bb0`) only waits its time out (`RemainingMs`
/// 0x007A1AE0): the target is not asked again, so a target that dies mid-clip leaves the swing to go on, and it is
/// done once its time is over.
#[test]
fn swing_0x007a87c0_a_later_run_waits_without_testing_the_target() {
    let mut world = World::default();
    let (attacker, target, order) = attacking(&mut world, 0);
    at_blow(
        &mut world,
        attacker,
        order,
        StrikeKind::Swing,
        Some(swinging(target, 1)),
    );
    world.set_dead_for_test(target, true);
    let mut host = host();
    let mut f = functions(&mut world);
    assert_eq!(step(&mut f, &mut host, attacker, 0.6), Answer::GoingOn);
    assert_eq!(
        step(&mut f, &mut host, attacker, 1.5),
        Answer::GoingOn,
        "still within its time"
    );
    assert_eq!(step(&mut f, &mut host, attacker, 2.0), Answer::Done);
    assert_eq!(current_kind(f.game.world, attacker), Some(ATTACK));
}

/// A swing whose key merges to a result of 0 (0x007A8991 `JZ 0x007a8a7f`) plays no clip: its time stays 0 and flag
/// 0 clear, so the run answers 1 at once (0x007A8BB0, `RemainingMs` 0), with no lunge.
#[test]
fn swing_0x007a87c0_a_result_of_zero_plays_nothing_and_ends_at_once() {
    let mut world = World::default();
    let (attacker, target, _) = attacking(&mut world, 0);
    let mut host = Recorded { now: 1.0, ..host() };
    let mut f = functions(&mut world);
    let set_up = melee_swing(&mut f.game, &mut host, attacker, target, Swing::default());
    assert!(matches!(set_up, Ok(None)), "{set_up:?}");
    assert!(host.played.is_empty(), "{:?}", host.played);
    assert!(!f.game.world.creature_data(attacker).root_motion.is_lunging());
}

const BOW: i32 = 19;
const ARROWS: i32 = 27;
const OFFSET: f32 = 0.25;
const BOWS: crate::test_support::Tables = crate::test_support::Tables {
    strings: &[
        (crate::tables::anim_base::ID, "AnimName", AIM, "aim"),
        (crate::tables::anim_base::ID, "AnimName", FIRE, "fire"),
    ],
    ints: &[(crate::game::items::BITM_BASE, "Projectile", ARROWS, 7)],
    floats: &[(crate::game::items::BITM_BASE, "ProjectileOffset", BOW, OFFSET)],
};

fn equip(world: &mut World, attacker: u32, base_item: i32, slot: i32) -> u32 {
    let id = world.add(
        ObjectType::Item,
        "i",
        "i",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    let mut item = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item,
        stack: 2,
        ..Default::default()
    });
    item.owner = attacker;
    world.insert_part(id, item);
    world.holdings_mut(attacker).unwrap().equipped.insert(slot, id);
    id
}

/// Begin ShotPending with a forced hit. The first update starts Aim. Each test supplies the
/// ammunition and marks that the shooter's actual clip events will find.
fn shooting() -> (Stage, u32, u32) {
    let mut s = Stage::new();
    s.data = Some(&BOWS);
    let attacker = s.creature(HERE);
    let target = s.creature(HERE + Vec3::Y);
    s.show(attacker);
    s.w.add_command(
        attacker,
        CommandData {
            kind: ATTACK,
            ints: vec![1],
            objects: vec![target],
            ..Default::default()
        },
    );
    s.w.start_next(attacker, &BOWS);
    let order = AttackOrder {
        target,
        ranged: Some(20.0),
        spaces: 0.0,
    };
    at_blow(&mut s.w, attacker, order, StrikeKind::Shot, None);
    s.w.creature_data_mut(attacker).combat.set_aim_loop_duration(1.0);
    let body = s.bodies.get_mut(&attacker).unwrap();
    body.clips.extend([(AIM, 1.0), (FIRE, 0.5)]);
    s.fighters.entry(attacker).or_default().clips.clone_from(&body.clips);
    s.frame(50.0);
    assert_eq!(steps(&s.w, attacker), [37, 6, 37]);
    assert_eq!(s.fighters[&attacker].played, [AIM]);
    (s, attacker, target)
}

#[test]
fn a_bow_attack_waits_before_firing() {
    let (mut s, attacker, _) = shooting();
    // Spend Aim's 1000 ms, start the wait on the next update, then spend 400 ms of it.
    for _ in 0..(20 + 1 + 8) {
        s.frame(50.0);
    }
    assert_eq!(steps(&s.w, attacker), [6, 37]);
    let wait = &s.w.orders(attacker).unwrap().sub_actions.entries()[0];
    assert_eq!((wait.spent_ms, wait.length_ms), (400, 1000));
    assert_eq!(s.fighters[&attacker].played, [AIM]);
}

/// The arrow is made at Aim's load mark, held until Fire's launch mark, and survives
/// the end of the command (0x006B6F60, 0x006AFA40, 0x007A4DD0).
#[test]
fn a_shots_arrow_is_held_from_its_load_and_flies_as_its_own_object_from_its_launch() {
    use crate::game::effects::projectiles::Phase;
    let (mut s, attacker, target) = shooting();
    let arrows = equip(&mut s.w, attacker, ARROWS, SLOT_RANGEDAMMO);
    let marks = &mut s.fighters.get_mut(&attacker).unwrap().marks;
    marks.insert(AIM, vec![(0.125, 9, "")]);
    marks.insert(FIRE, vec![(0.125, 10, "")]);
    for _ in 0..3 {
        s.frame(50.0);
    }
    // Crossing a mark queues it for the next client pass.
    assert!(s.w.loaded_shots(attacker).unwrap().queue.is_empty());
    s.frame(50.0);
    let id = s.w.loaded_shots(attacker).unwrap().queue[0];
    let held = s.w.projectile(id).expect("made at the load");
    assert_eq!(
        (held.phase, held.owner, held.target, held.kind),
        (Phase::Held, attacker, target, 7)
    );
    assert_eq!((held.offset, held.crust), (0.0, 0));
    // Finish Aim, spend the wait and start Fire. The arrow is still held.
    for _ in 0..(16 + 1 + 20 + 1) {
        s.frame(50.0);
    }
    assert_eq!(s.fighters[&attacker].played, [AIM, FIRE]);
    assert_eq!(s.w.loaded_shots(attacker).unwrap().queue, [id]);
    assert_eq!(s.w.item(arrows).unwrap().stack, 2);
    for _ in 0..4 {
        s.frame(50.0);
    }
    assert_eq!(steps(&s.w, attacker), [37], "Fire plays on");
    assert!(s.w.loaded_shots(attacker).unwrap().queue.is_empty());
    assert_eq!(s.w.item(arrows).unwrap().stack, 1);
    let flying = s.w.projectile(id).unwrap();
    assert_eq!(flying.phase, Phase::Flying);
    // CProjectile::UpdateFlying (0x007E9170) launches it on its next update.
    assert!(!flying.flying.launched());
    assert_eq!(
        flying.flying.at,
        HERE + Vec3::Z * crate::game::swing::ARROW_LAUNCH_HEIGHT
    );
    assert_eq!(flying.target, target);
    for _ in 0..6 {
        s.frame(50.0);
    }
    assert!(s.w.finished(attacker));
    assert!(s.w.projectile(id).is_some(), "the arrow flies on after the command");
}

/// AttachToHoldNode (0x007E6F70) uses ProjectileOffset and ITEM_CRUST as they stood at load.
#[test]
fn a_held_arrow_hangs_at_its_weapons_offset_with_its_ammunitions_crust() {
    const CRUST: i32 = 12;
    let (mut s, attacker, _) = shooting();
    equip(&mut s.w, attacker, BOW, crate::game::items::SLOT_MAIN);
    let arrows = equip(&mut s.w, attacker, ARROWS, SLOT_RANGEDAMMO);
    s.w.script_state_mut(arrows)
        .unwrap()
        .locals
        .ints
        .insert("ITEM_CRUST".into(), CRUST);
    s.raise(attacker, 9, "");
    s.frame(50.0);
    let id = s.w.loaded_shots(attacker).unwrap().queue[0];
    let held = s.w.projectile(id).unwrap();
    assert_eq!(
        crate::game::effects::projectiles::attach_to_hold_node(held.offset),
        Vec3::new(0.0, 0.0, OFFSET)
    );
    assert_eq!(
        (held.crust, held.base_item, held.from_ammunition),
        (CRUST, ARROWS, true)
    );
    s.w.script_state_mut(arrows)
        .unwrap()
        .locals
        .ints
        .insert("ITEM_CRUST".into(), 0);
    s.frame(50.0);
    assert_eq!(s.w.projectile(id).unwrap().crust, CRUST);
}

/// The attacker's two hands' records as the scripts left them: a hit (1) for the main hand, a critical (2) for the
/// off.
fn records(target: u32) -> [Hand; 2] {
    [
        Hand {
            result: 1,
            target,
            effect: 4,
        },
        Hand {
            result: 2,
            target,
            effect: 5,
        },
    ]
}

/// OnAnimEventProjectileLoad (0x006B6F60) transfers the main hand's record to the arrow.
#[test]
fn a_shots_load_hands_the_main_hands_record_to_the_arrow_and_resets_the_shooters() {
    let (mut s, attacker, target) = shooting();
    equip(&mut s.w, attacker, ARROWS, SLOT_RANGEDAMMO);
    s.w.creature_data_mut(attacker).attack.hands = records(target);
    s.frame(50.0);
    assert_eq!(
        s.w.creature_data(attacker).attack.hands,
        records(target),
        "before the load"
    );
    s.raise(attacker, 9, "");
    s.frame(50.0);
    let hands = s.w.creature_data(attacker).attack.hands;
    assert_eq!(hands[0], Hand::RESET);
    assert_eq!(
        (hands[0].result, hands[0].target, hands[0].effect),
        (0, crate::scripting::value::OBJECT_INVALID, -1)
    );
    assert_eq!(hands[1], records(target)[1], "the off hand's record is not touched");
    let id = s.w.loaded_shots(attacker).unwrap().queue[0];
    assert_eq!(s.w.projectile(id).unwrap().record, records(target)[0]);
}

/// The load appends one projectile and sets the look-at's loaded parts (0x006B72B5..0x006B72EE).
#[test]
fn a_shots_load_queues_its_arrow_and_sets_the_look_at_once() {
    let (mut s, attacker, _) = shooting();
    equip(&mut s.w, attacker, ARROWS, SLOT_RANGEDAMMO);
    s.w.loaded_shots_mut(attacker).unwrap().queue.push(3);
    s.raise(attacker, 9, "");
    s.frame(50.0);
    s.frame(50.0);
    let loaded = s.w.loaded_shots(attacker).unwrap();
    let made = loaded.queue[1];
    assert!(s.w.projectile(made).is_some());
    assert_eq!(loaded.queue, [3, made], "pushed on the back, once");
    assert_eq!(loaded.look_parts, crate::game::end_shared::LOADED_LOOK_PARTS);
    assert!(loaded.look_loaded);
}

/// Without a projectile row (0x006B709F), the marks leave the attack record and look-at alone.
#[test]
fn a_shot_with_no_projectile_loads_nothing_and_keeps_the_record() {
    let (mut s, attacker, target) = shooting();
    s.w.creature_data_mut(attacker).attack.hands = records(target);
    s.raise(attacker, 9, "");
    s.frame(50.0);
    assert_eq!(steps(&s.w, attacker), [37, 6, 37]);
    assert_eq!(s.w.creature_data(attacker).attack.hands, records(target));
    let loaded = s.w.loaded_shots(attacker).unwrap();
    assert!(loaded.queue.is_empty());
    assert!(!loaded.look_loaded);
}

/// A queued load mark arriving after its attack was cleared makes no arrow (0x006B6F7B).
#[test]
fn a_shot_whose_command_is_gone_loads_nothing() {
    let (mut s, attacker, _) = shooting();
    equip(&mut s.w, attacker, ARROWS, SLOT_RANGEDAMMO);
    s.raise(attacker, 9, "");
    s.w.clear_all_commands(&BOWS, attacker);
    assert_eq!(current_kind(&s.w, attacker), None);
    s.frame(50.0);
    let loaded = s.w.loaded_shots(attacker).unwrap();
    assert!(loaded.queue.is_empty() && !loaded.look_loaded);
}

/// The shot's step (0x007A6490, then 0x007A4DD0) queues nothing for a target the level's ray does not see: the step
/// is done with no shot made, and the command, its list empty, is finished for its next step to end with success.
#[test]
fn a_target_not_seen_is_not_shot_at_and_the_command_ends_in_success() {
    let mut world = World::default();
    let (attacker, _, order) = attacking(&mut world, 1);
    let order = AttackOrder {
        ranged: Some(20.0),
        ..order
    };
    at_blow(&mut world, attacker, order, StrikeKind::Shot, None);
    let mut host = Recorded {
        blind: true,
        orientation: Some(Vec3::X),
        ..host()
    };
    let mut f = functions(&mut world);
    assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::Done);
    assert!(host.played.is_empty());
    assert!(
        f.game
            .world
            .ids()
            .into_iter()
            .all(|id| f.game.world.projectile(id).is_none())
    );
    assert!(f.game.world.finished(attacker));
}

#[test]
fn audit_ai_fire_without_load_does_not_create_an_arrow() {
    // RaiseProjectileLaunched (0x006AFA40, 0x006985A0) pops a loaded projectile. Only event 9 creates it.
    let (mut s, attacker, _) = shooting();
    equip(&mut s.w, attacker, ARROWS, SLOT_RANGEDAMMO);
    for _ in 0..(20 + 1 + 20 + 1) {
        s.frame(50.0);
    }
    assert_eq!(s.fighters[&attacker].played, [AIM, FIRE]);
    s.raise(attacker, 10, "");
    s.frame(50.0);
    assert_eq!(steps(&s.w, attacker), [37]);
    assert!(s.w.ids().into_iter().all(|id| s.w.projectile(id).is_none()));
}
