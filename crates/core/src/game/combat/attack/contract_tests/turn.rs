//! The attack's requirements: the turn to face a target or a point, and an attack's pending turn
//! (`CSSubActionHandler::TurnToward` 0x007A51F0, `TurnToObject` 0x007A69E0, `TurnToPoint` 0x007A6AF0,
//! `AttackPendingTurn` 0x007A3460).

use super::*;
use crate::game::combat::attack::tests_support::{
    PLAIN, Tables as Kinds, command_result as result_is, turn, turn_scene,
};
use crate::game::combat::attack::turn_toward::{
    PENDING_TURN_LEFT, PENDING_TURN_RIGHT, TURN_DISABLED, TurnRun, turn_goal, turn_to_object_way, turn_to_point_way,
    turn_toward_run,
};
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::test_support::world;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// [`Kinds`]' and [`PLAIN`]'s appearance rows: a humanoid, a beast, and a humanoid whose DefaultEffectFlags are the
/// table's flags; their base items: a bow, a staff, a sword.
const HUMANOID: i32 = 1;
const BEAST: i32 = 2;
const FLAGGED: i32 = 4;
const BOW: i32 = 10;
const STAFF: i32 = 12;
const SWORD: i32 = 13;
/// The effects' flag that stops a turn (bit 2).
const TURN_FLAG: i32 = 2;
/// Fixture: the float tolerance of a way's components and of a facing in degrees.
const TOLERANCE: f32 = 1e-3;

/// A placeable at (5, 6, 7) whose crust hook 1 is at (1, 2, 3): its strike point is not its place.
fn hooked(w: &mut World, area: u32) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(5.0, 6.0, 7.0));
    w.get_mut(p).unwrap().creature.crust_nodes = vec![(1, Vec3::new(1.0, 2.0, 3.0))];
    p
}

/// At each run of a turn toward a way, the attack shall immediately answer done for a way of no length or a facing
/// within 1 degree of it, else -8 if the effects' bit 2 is set, else turning on. [TurnToward 0x007A51F0: 0x007A521F,
/// 0x007A522A, 0x007A52C6, 0x007A52D3, 0x007A52F5, 0x007A5301, 0x007A53F8]
#[test]
fn a_turn_is_done_within_a_degree_and_fails_disabled_over_it() {
    let (mut w, area) = world();
    let me = armed(&mut w, area, HUMANOID, None);
    let held = armed(&mut w, area, FLAGGED, None);
    let disabled = Kinds { flags: TURN_FLAG };
    let ahead = Vec3::Y;
    // (case, the creature is held, its facing, the way, the run)
    let cases = [
        ("1 degree off", false, -1.0, ahead, TurnRun::Done),
        ("1.5 degrees off", false, -1.5, ahead, TurnRun::Turning),
        ("a way of no length", false, 90.0, Vec3::ZERO, TurnRun::Done),
        ("held, half a degree off", true, -0.5, ahead, TurnRun::Done),
        ("held, 1.5 degrees off", true, -1.5, ahead, TurnRun::Disabled),
        (
            "the target moved round to the left",
            false,
            0.0,
            Vec3::new(-1.0, 0.0, 0.0),
            TurnRun::Turning,
        ),
    ];
    for (case, is_held, facing, way, run) in cases {
        let mut f = Functions::new(&mut w);
        f.data = Some(&disabled);
        let c = if is_held { held } else { me };
        assert_eq!(turn_toward_run(&mut f, c, way, facing), run, "{case}");
    }
    assert_eq!(TURN_DISABLED, -8);
}

/// When a turn to an object begins, the attack shall immediately aim at the target's position for an owner with a
/// ranged weapon, else its strike point; none for a dead owner or a target gone. [TurnToObject 0x007A69E0: 0x007A6A01,
/// 0x007A6A16, 0x007A6A44, 0x007A6A4A, 0x007A6A76, 0x007A6A78..0x007A6A8B]
#[test]
fn a_turn_to_an_object_aims_at_its_strike_point_unless_ranged() {
    /// Who turns.
    #[derive(Clone, Copy, Debug)]
    enum Owner {
        Armed(i32, Option<i32>),
        Dead,
        Placeable,
    }
    const PLACE: Vec3 = Vec3::new(5.0, 6.0, 7.0);
    const HOOK: Vec3 = Vec3::new(1.0, 2.0, 3.0);
    // (case, the owner, the target is the hooked placeable (else no object), the goal)
    let cases = [
        ("a bow: the place", Owner::Armed(HUMANOID, Some(BOW)), true, Some(PLACE)),
        (
            "a staff: the place",
            Owner::Armed(HUMANOID, Some(STAFF)),
            true,
            Some(PLACE),
        ),
        (
            "a sword: the strike point",
            Owner::Armed(HUMANOID, Some(SWORD)),
            true,
            Some(HOOK),
        ),
        (
            "an empty hand: the strike point",
            Owner::Armed(HUMANOID, None),
            true,
            Some(HOOK),
        ),
        (
            "a beast's bow: the strike point",
            Owner::Armed(BEAST, Some(BOW)),
            true,
            Some(HOOK),
        ),
        ("a dead owner", Owner::Dead, true, None),
        ("an owner that is a placeable", Owner::Placeable, true, None),
        ("a target gone", Owner::Armed(HUMANOID, Some(BOW)), false, None),
    ];
    for (case, owner, has_target, goal) in cases {
        let (mut w, area) = world();
        let target = if has_target {
            hooked(&mut w, area)
        } else {
            OBJECT_INVALID
        };
        let o = match owner {
            Owner::Armed(appearance, item) => armed(&mut w, area, appearance, item),
            Owner::Dead => {
                let o = armed(&mut w, area, HUMANOID, Some(BOW));
                set_health(&mut w, o, 0.0);
                o
            }
            Owner::Placeable => w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO),
        };
        let mut f = Functions::new(&mut w);
        f.data = Some(&PLAIN);
        assert_eq!(turn_goal(&f, o, target), goal, "{case}");
    }
}

/// When a turn to an object or a point runs, the attack shall immediately hand the turn the way from the owner to the
/// goal made unit with its z kept, +x for one within 1 mm. [TurnToObject 0x007A6AAC, 0x007A6AB5, 0x007A6AD2;
/// TurnToPoint 0x007A6AF0: 0x007A6B5B, 0x007A6B64, 0x007A6B79; Vector3::Normalized 0x00451A30]
#[test]
fn a_turns_way_is_the_unit_way_to_its_goal() {
    let here = Vec3::new(2.0, 3.0, 0.0);
    let from = Vec3::new(1.0, 2.0, 1.0);
    // (case, the goal, the owner, the way)
    let cases = [
        ("level", Vec3::new(4.0, 6.0, 1.0), from, Vec3::new(0.6, 0.8, 0.0)),
        ("far", Vec3::new(31.0, 42.0, 1.0), from, Vec3::new(0.6, 0.8, 0.0)),
        ("straight up", Vec3::new(1.0, 2.0, 3.0), from, Vec3::Z),
        ("slanting up", Vec3::new(4.0, 2.0, 5.0), from, Vec3::new(0.6, 0.0, 0.8)),
        ("on the owner", here, here, Vec3::X),
        (
            "half a millimetre off",
            here + Vec3::new(0.0, 0.0005, 0.0),
            here,
            Vec3::X,
        ),
        (
            "half a millimetre off, up",
            here + Vec3::new(0.0005, 0.0, 0.0005),
            here,
            Vec3::X,
        ),
    ];
    for (case, goal, owner, way) in cases {
        for (kind, got) in [
            ("object", turn_to_object_way(goal, owner)),
            ("point", turn_to_point_way(goal, owner)),
        ] {
            assert!((got - way).length() < TOLERANCE, "{case} ({kind}): {got:?}");
        }
    }
    // The way +x of a goal on the owner is turned toward, not done as a way of no length is.
    let (mut w, area) = world();
    let me = armed(&mut w, area, HUMANOID, None);
    let held = armed(&mut w, area, FLAGGED, None);
    let disabled = Kinds { flags: TURN_FLAG };
    let mut f = Functions::new(&mut w);
    f.data = Some(&disabled);
    let on = turn_to_point_way(here, here);
    assert_eq!(turn_toward_run(&mut f, me, on, Vec3::Y.to_angle()), TurnRun::Turning);
    assert_eq!(turn_toward_run(&mut f, me, on, Vec3::X.to_angle()), TurnRun::Done);
    assert_eq!(
        turn_toward_run(&mut f, me, here - here, Vec3::Y.to_angle()),
        TurnRun::Done
    );
    // A goal ahead: what TurnToward answers.
    let target = f
        .world
        .add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 5.0, 0.0));
    let way = turn_to_object_way(turn_goal(&f, me, target).unwrap(), Vec3::ZERO);
    assert_eq!(turn_toward_run(&mut f, me, way, Vec3::Y.to_angle()), TurnRun::Done);
    assert_eq!(turn_toward_run(&mut f, me, way, Vec3::X.to_angle()), TurnRun::Turning);
    assert_eq!(
        turn_toward_run(&mut f, held, way, Vec3::X.to_angle()),
        TurnRun::Disabled
    );
}

/// When an attack's pending turn goes on, the attack shall immediately play 179 and face up x way for a target right of
/// the owner's orientation as its script left it, else 180 and face way x up. [AttackPendingTurn 0x007A3460:
/// 0x007A35BB, 0x007A35C9, 0x007A35D1, 0x007A35DD, 0x007A35FC, 0x007A3614..0x007A3650; ToAngle 0x004EE570]
#[test]
fn an_attacks_pending_turn_plays_179_right_or_180_left() {
    /// What a case's owner holds and where its target stands.
    #[derive(Clone, Copy, Debug)]
    enum Case {
        At(Vec3),
        Oriented(Vec3, Vec3),
        Door,
        TurnedByScript,
    }
    // (case, the scene, the clip, the facing)
    let cases = [
        (
            "ahead right",
            Case::At(Vec3::new(2.0, 2.0, 0.0)),
            PENDING_TURN_RIGHT,
            45.0,
        ),
        (
            "ahead left",
            Case::At(Vec3::new(-2.0, 2.0, 0.0)),
            PENDING_TURN_LEFT,
            -45.0,
        ),
        (
            "behind left",
            Case::At(Vec3::new(-2.0, -2.0, 0.0)),
            PENDING_TURN_LEFT,
            45.0,
        ),
        (
            "straight right",
            Case::At(Vec3::new(2.0, 0.0, 0.0)),
            PENDING_TURN_RIGHT,
            0.0,
        ),
        (
            "behind right",
            Case::At(Vec3::new(2.0, -2.0, 0.0)),
            PENDING_TURN_RIGHT,
            -45.0,
        ),
        (
            "straight ahead: not over 0",
            Case::At(Vec3::new(0.0, 2.0, 0.0)),
            PENDING_TURN_LEFT,
            -90.0,
        ),
        (
            "on the owner: the way +x",
            Case::At(Vec3::ZERO),
            PENDING_TURN_RIGHT,
            0.0,
        ),
        (
            "on the owner facing -x",
            Case::Oriented(Vec3::ZERO, Vec3::new(-1.0, 0.0, 0.0)),
            PENDING_TURN_LEFT,
            180.0,
        ),
        (
            "an upright orientation has no right",
            Case::Oriented(Vec3::new(2.0, 2.0, 0.0), Vec3::Z),
            PENDING_TURN_LEFT,
            -135.0,
        ),
        (
            "a long tilted orientation keeps its side",
            Case::Oriented(Vec3::new(2.0, 2.0, 0.0), Vec3::new(0.0, 3.0, 0.5)),
            PENDING_TURN_RIGHT,
            45.0,
        ),
        ("a door's hook on the left", Case::Door, PENDING_TURN_LEFT, -45.0),
        (
            "its script turned it to face -y",
            Case::TurnedByScript,
            PENDING_TURN_LEFT,
            180.0,
        ),
    ];
    for (case, scene, clip, facing) in cases {
        let (at, tail) = match scene {
            Case::At(at) | Case::Oriented(at, _) => (at, result_is(1)),
            Case::Door => (Vec3::new(2.0, 0.0, 0.0), result_is(1)),
            Case::TurnedByScript => {
                // SetFacing(OBJECT_SELF, 180, FALSE): facing -y, its right -x.
                let mut tail = vec![
                    Op::Const(I(0)),
                    Op::Const(F(180.0)),
                    Op::SelfObject,
                    Op::Action {
                        command: crate::scripting::commands::names::SET_FACING,
                        args: 3,
                    },
                ];
                tail.extend(result_is(1));
                (Vec3::new(2.0, 0.0, 0.0), tail)
            }
        };
        let (mut w, mut scripts, owner, mut target) = turn_scene(at, tail);
        match scene {
            Case::Oriented(_, orientation) => w.get_mut(owner).unwrap().orientation = orientation,
            Case::Door => {
                let area = w.get(owner).unwrap().area;
                target = w.add(ObjectType::Placeable, "door", "door", area, Vec3::new(2.0, 0.0, 0.0));
                w.get_mut(target).unwrap().creature.crust_nodes = vec![(1, Vec3::new(-2.0, 2.0, 0.0))];
            }
            _ => {}
        }
        let turned = turn(&mut w, &mut scripts, owner, target).unwrap();
        assert_eq!(turned.clip, clip, "{case}: {turned:?}");
        let off = (turned.facing - facing).rem_euclid(360.0);
        assert!(off.min(360.0 - off) < TOLERANCE, "{case}: {turned:?}, wanted {facing}");
    }
}
