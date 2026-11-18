//! The attack's requirements: the tests a swing's, a shot's and an attack's turn's run makes before the scripts are
//! asked, and their order (`CSSubActionHandler::Swing` 0x007A87C0, `ShotPending` 0x007A6490, `AttackPendingTurn`
//! 0x007A3460).

use super::*;
use crate::game::combat::ability::DISABLED;
use crate::game::combat::attack::TARGET_DESTROYED;
use crate::game::combat::attack::swing::{NO_SHOOTER, attack_pending, swing_run_failure};
use crate::game::combat::attack::tests_support::{
    Table, Tables as Kinds, command_result as result_is, fight as scripted, pending_ran, shot, turn, turn_scene,
};
use crate::game::combat::attack::turn_toward::FLAG_TURN_DISABLED;
use crate::game::effects::EffectData;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::test_support::world;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// Where the scenes' target stands from the attacker at the origin: 2 m along +x.
const TWO_AHEAD: Vec3 = Vec3::new(2.0, 0.0, 0.0);
/// [`Kinds`]' appearance rows: a humanoid, and a humanoid whose DefaultEffectFlags are the table's flags.
const HUMANOID: i32 = 1;
const FLAGGED: i32 = 4;

/// An effect whose flags are `flags`, held by `o`.
fn hold_flags(w: &mut World, o: u32, flags: i32) {
    w.get_mut(o).unwrap().effects.push(EffectData {
        flags,
        ..EffectData::default()
    });
}

/// What a case does to the scene before the run.
#[derive(Clone, Copy, Debug)]
enum Scene {
    Plain,
    AttackerDead,
    AttackerPlaceable,
    AttackerGone,
    AttackerDisabled,
    AttackerDisabledTargetGone,
    TargetGone,
    TargetDead,
    TargetPlaceableNoHealth,
    TargetAt(Vec3),
    NoSight,
}

/// If a swing's first run fails, then the attack shall immediately answer before the scripts, in this order: no living
/// attacker -1, bit 4 -8, no living target -7, out of reach, over 60 degrees or unseen -1. [Swing 0x007A87C0:
/// 0x007A880B, 0x007A8820, 0x007A8830, 0x007A888A, 0x007A8892, 0x007A88A9, 0x007A88FE, 0x007A8913]
#[test]
fn a_swings_first_run_fails_in_its_order_before_the_scripts() {
    let height = |degrees: f32| TWO_AHEAD.x * degrees.to_radians().tan();
    // (case, the scene, the answer: Ok for a swing that goes on, the scripts asked)
    let cases = [
        ("it goes on", Scene::Plain, Ok(())),
        ("a dead attacker", Scene::AttackerDead, Err(FAILED)),
        ("an attacker that is a placeable", Scene::AttackerPlaceable, Err(FAILED)),
        ("an attacker that is no object", Scene::AttackerGone, Err(FAILED)),
        ("a disabled attacker", Scene::AttackerDisabled, Err(DISABLED)),
        (
            "disabled, the target gone: disabled first",
            Scene::AttackerDisabledTargetGone,
            Err(DISABLED),
        ),
        ("a target gone", Scene::TargetGone, Err(TARGET_DESTROYED)),
        ("a dead target", Scene::TargetDead, Err(TARGET_DESTROYED)),
        (
            "a placeable with no health",
            Scene::TargetPlaceableNoHealth,
            Err(TARGET_DESTROYED),
        ),
        (
            "out of striking reach",
            Scene::TargetAt(Vec3::new(30.0, 0.0, 0.0)),
            Err(FAILED),
        ),
        (
            "59 degrees up",
            Scene::TargetAt(Vec3::new(2.0, 0.0, height(59.0))),
            Ok(()),
        ),
        (
            "61 degrees up",
            Scene::TargetAt(Vec3::new(2.0, 0.0, height(61.0))),
            Err(FAILED),
        ),
        (
            "61 degrees down",
            Scene::TargetAt(Vec3::new(2.0, 0.0, -height(61.0))),
            Err(FAILED),
        ),
        (
            "59 degrees down",
            Scene::TargetAt(Vec3::new(2.0, 0.0, -height(59.0))),
            Ok(()),
        ),
        ("unseen", Scene::NoSight, Err(FAILED)),
    ];
    for (case, scene, expected) in cases {
        let (mut w, mut scripts, mut a, mut t) = scripted(HIT, 0);
        let area = w.get(a).unwrap().area;
        let mut sight = true;
        match scene {
            Scene::Plain => {}
            Scene::AttackerDead => w.set_dead_for_test(a, true),
            Scene::AttackerPlaceable => {
                a = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
                w.get_mut(a).unwrap().state.insert("health", 5);
            }
            Scene::AttackerGone => a = OBJECT_INVALID,
            Scene::AttackerDisabled => hold_flags(&mut w, a, FLAG_SWING_DISABLED),
            Scene::AttackerDisabledTargetGone => {
                hold_flags(&mut w, a, FLAG_SWING_DISABLED);
                t = OBJECT_INVALID;
            }
            Scene::TargetGone => {
                w.destroy(t);
            }
            Scene::TargetDead => set_health(&mut w, t, 0.0),
            Scene::TargetPlaceableNoHealth => {
                t = w.add(ObjectType::Placeable, "p", "p", area, Vec3::X);
                w.get_mut(t).unwrap().state.insert("health", 0);
            }
            Scene::TargetAt(at) => w.get_mut(t).unwrap().position = at,
            Scene::NoSight => sight = false,
        }
        let got = swing(&mut w, &mut scripts, a, t, sight).map(|_| ());
        assert_eq!(got, expected, "{case}");
        if expected.is_err() && w.get(a).is_some() {
            // The scripts' SetAttackDuration would have set the attacker's swing time.
            assert_eq!(
                w.get(a).unwrap().creature.combat.attack_duration_ms(),
                0,
                "{case}: before the scripts"
            );
        }
    }
    // A swing whose scripts left no result on either hand fails -1 after them (GetSwingResults 0x006A40D0).
    let (mut w, mut scripts, a, t) = scripted(0, 0);
    assert_eq!(swing(&mut w, &mut scripts, a, t, true).map(|_| ()), Err(FAILED));
}

/// The swing's first run of `attacker` at `target`, the attack's sight test at a creature answering `sight`.
fn swing(
    w: &mut World,
    scripts: &mut Table,
    attacker: u32,
    target: u32,
    sight: bool,
) -> Result<crate::game::combat::attack::attack_record::Swing, i32> {
    let data = crate::test_support::Collision {
        line_of_sight: Some(sight),
        attack_line_of_sight: Some(sight),
        ..crate::test_support::Collision::default()
    };
    let mut f = Functions::new(w);
    f.scripts = Some(scripts);
    f.data = Some(&data);
    attack_pending(&mut f, attacker, target, false)
}

/// While a swing's clip plays, the attack shall at each run test only its attacker, no living creature -1 and its
/// effects' bit 4 -8, a dying target leaving it to end with success. [Swing 0x007A87C0: 0x007A880B, 0x007A8820,
/// 0x007A8830, 0x007A8867]
#[test]
fn a_swing_under_way_tests_only_its_attacker() {
    let (mut w, area) = world();
    let me = armed(&mut w, area, HUMANOID, None);
    let held = armed(&mut w, area, FLAGGED, None);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::X);
    let disabled = Kinds {
        flags: FLAG_SWING_DISABLED,
    };
    let ask = |w: &mut World, c: u32| {
        let mut f = Functions::new(w);
        f.data = Some(&disabled);
        swing_run_failure(&f, c)
    };
    // (case, the attacker, the answer)
    let cases = [
        ("a living creature", me, None),
        ("disabled by its appearance's effect flags", held, Some(DISABLED)),
        ("a placeable", chest, Some(FAILED)),
        ("no object", OBJECT_INVALID, Some(FAILED)),
    ];
    for (case, c, expected) in cases {
        assert_eq!(ask(&mut w, c), expected, "{case}");
    }
    set_health(&mut w, me, 0.0);
    assert_eq!(ask(&mut w, me), Some(FAILED), "dead");

    let (mut s, a, t) = fight(CLOSE);
    attack(&mut s, a, t, HIT);
    until_swing(&mut s, a);
    set_health(&mut s.w, t, 0.0);
    until_ended(&mut s, a);
    assert_eq!(
        s.completes(a),
        [(ATTACK, SUCCESSFUL)],
        "the target's death is not asked"
    );

    let (mut s, a, t) = fight(CLOSE);
    attack(&mut s, a, t, HIT);
    until_swing(&mut s, a);
    hold_flags(&mut s.w, a, FLAG_SWING_DISABLED);
    s.frame(FRAME_MS);
    assert_eq!((s.current(a), s.previous(a)), (0, ATTACK), "ended in that step");
    assert_eq!(s.completes(a), [(ATTACK, DISABLED)]);
}

/// If a shot's run fails, then the attack shall immediately answer, before COMMAND_PENDING, the first in this order: no
/// living shooter -3, its effects' bit 4 -8, the target gone or dead -7. [ShotPending 0x007A6490: 0x007A64ED,
/// 0x007A6502, 0x007A6510, 0x007A6530, 0x007A6538]
#[test]
fn a_shots_run_fails_in_its_order_before_the_scripts() {
    // (case, the scene, the answer)
    let cases = [
        ("it goes on", Scene::Plain, Ok(())),
        (
            "a shooter that is a placeable",
            Scene::AttackerPlaceable,
            Err(NO_SHOOTER),
        ),
        ("a shooter that is no object", Scene::AttackerGone, Err(NO_SHOOTER)),
        (
            "a dead shooter, disabled, the target gone",
            Scene::AttackerDead,
            Err(NO_SHOOTER),
        ),
        (
            "disabled, the target gone: disabled first",
            Scene::AttackerDisabledTargetGone,
            Err(DISABLED),
        ),
        ("a disabled shooter", Scene::AttackerDisabled, Err(DISABLED)),
        ("a target that is no object", Scene::TargetGone, Err(TARGET_DESTROYED)),
        ("a dead target", Scene::TargetDead, Err(TARGET_DESTROYED)),
        (
            "a placeable with no health",
            Scene::TargetPlaceableNoHealth,
            Err(TARGET_DESTROYED),
        ),
    ];
    for (case, scene, expected) in cases {
        let (mut w, mut scripts, mut a, mut t) = turn_scene(TWO_AHEAD, result_is(1));
        let area = w.get(a).unwrap().area;
        match scene {
            Scene::AttackerDead => {
                hold_flags(&mut w, a, FLAG_SWING_DISABLED);
                w.set_dead_for_test(a, true);
                t = OBJECT_INVALID;
            }
            Scene::AttackerPlaceable => {
                a = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
                w.get_mut(a).unwrap().state.insert("health", 5);
            }
            Scene::AttackerGone => a = OBJECT_INVALID,
            Scene::AttackerDisabled => hold_flags(&mut w, a, FLAG_SWING_DISABLED),
            Scene::AttackerDisabledTargetGone => {
                hold_flags(&mut w, a, FLAG_SWING_DISABLED);
                t = OBJECT_INVALID;
            }
            Scene::TargetGone => t = OBJECT_INVALID,
            Scene::TargetDead => set_health(&mut w, t, 0.0),
            Scene::TargetPlaceableNoHealth => {
                t = w.add(ObjectType::Placeable, "p", "p", area, TWO_AHEAD);
                w.get_mut(t).unwrap().state.insert("health", 0);
            }
            _ => {}
        }
        let got = shot(&mut w, &mut scripts, a, t).map(|_| ());
        assert_eq!(got, expected, "{case}");
        if expected.is_err() && w.get(a).is_some() {
            assert!(!pending_ran(&w, a), "{case}: no event");
        }
    }
    // A placeable with health left is shot at, the scripts asked.
    let (mut w, mut scripts, a, t) = turn_scene(TWO_AHEAD, result_is(1));
    let area = w.get(t).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, TWO_AHEAD);
    w.get_mut(p).unwrap().state.insert("health", 3);
    assert!(shot(&mut w, &mut scripts, a, p).is_ok());
    assert!(pending_ran(&w, a));
    // The command result decides, not the hands: none set and the result 1 goes on, the result 0 fails -1 (0x007A65FC).
    let (mut w, mut scripts, a, t) = scripted(0, 0);
    w.get_mut(a).unwrap().command_result = 1;
    assert!(
        shot(&mut w, &mut scripts, a, t).is_ok(),
        "no hand set, the command result 1"
    );
    w.get_mut(a).unwrap().command_result = 0;
    assert_eq!(shot(&mut w, &mut scripts, a, t).map(|_| ()), Err(FAILED));
}

/// If an attack's turn fails, then the attack shall immediately answer, before COMMAND_PENDING, the first in this
/// order: the owner no creature -3, its effects' bit 4 or 2 -8, the target gone -7. [AttackPendingTurn 0x007A3460:
/// 0x007A347B, 0x007A34A1, 0x007A34C6, 0x007A34E9]
#[test]
fn an_attacks_turn_fails_in_its_order_before_the_scripts() {
    /// What a case does to the scene.
    #[derive(Clone, Copy, Debug)]
    enum Case {
        OwnerPlaceable,
        OwnerGone,
        Flags(i32),
        FlagsTargetGone(i32),
        TargetGone,
    }
    // (case, the scene, the answer)
    let cases = [
        ("an owner that is a placeable", Case::OwnerPlaceable, -3),
        ("an owner that is no object", Case::OwnerGone, -3),
        ("may not swing", Case::Flags(FLAG_SWING_DISABLED), DISABLED),
        ("may not turn", Case::Flags(FLAG_TURN_DISABLED), DISABLED),
        (
            "may not swing, the target gone",
            Case::FlagsTargetGone(FLAG_SWING_DISABLED),
            DISABLED,
        ),
        (
            "may not turn, the target gone",
            Case::FlagsTargetGone(FLAG_TURN_DISABLED),
            DISABLED,
        ),
        ("a target gone", Case::TargetGone, TARGET_DESTROYED),
    ];
    for (case, scene, expected) in cases {
        let (mut w, mut scripts, mut owner, target) = turn_scene(TWO_AHEAD, result_is(1));
        match scene {
            Case::OwnerPlaceable => {
                let area = w.get(target).unwrap().area;
                owner = w.add(ObjectType::Placeable, "post", "post", area, Vec3::ZERO);
                w.get_mut(owner).unwrap().script = "owner_core".into();
            }
            Case::OwnerGone => owner = OBJECT_INVALID,
            Case::Flags(flags) => hold_flags(&mut w, owner, flags),
            Case::FlagsTargetGone(flags) => {
                hold_flags(&mut w, owner, flags);
                w.destroy(target);
            }
            Case::TargetGone => {
                w.destroy(target);
            }
        }
        assert_eq!(
            turn(&mut w, &mut scripts, owner, target).map(|_| ()),
            Err(expected),
            "{case}"
        );
        if w.get(owner).is_some() {
            assert!(!pending_ran(&w, owner), "{case}: no event");
        }
    }
}
