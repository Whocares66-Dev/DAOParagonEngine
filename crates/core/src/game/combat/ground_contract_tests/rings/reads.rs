//! The rings' requirements: what the scripts read, GetMeleeRingPosition (0x0066CAC0) and GetCreaturesInMeleeRing
//! (0x006712F0), and the strike point a turn and a swing aim at, `CCCreature::GetStrikePoint` (slot 29, 0x006A4EA0).

use super::*;
use crate::game::combat::melee_ring::striking_point;
use crate::scripting::commands::names::GET_CREATURES_IN_MELEE_RING;
use crate::scripting::machine::{Error, Machine, Op, Script};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};

/// GetCreaturesInMeleeRing run by `caller` with `args`, as a script's ACTION runs it: the run's error, or the one
/// object array it pushed.
fn in_melee_ring(world: &mut World, caller: u32, args: &[Value]) -> Result<Vec<u32>, Error> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: GET_CREATURES_IN_MELEE_RING,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut Functions::new(world))?;
    match machine.stack() {
        [Value::Array(tag, items)] if *tag == crate::game::combat::OBJECTS => {
            Ok(items.to_vec().iter().map(|v| v.object().expect("an object")).collect())
        }
        other => panic!("one object array wanted, {other:?} found"),
    }
}

/// A creature of `row` and `group` at `at`, facing +Y.
fn grouped(world: &mut World, row: i32, group: i32, at: Vec3) -> u32 {
    let c = creature(world, row, at);
    world.get_mut(c).unwrap().state.insert("group", group);
    c
}

/// When a script asks GetMeleeRingPosition, the creature shall immediately answer ring i's stored centre; none for an
/// object that is no creature or an index, unsigned, at or past its count. [GetMeleeRingPosition 0x0066CAC0:
/// 0x0066CB2C, 0x0066CB4C, 0x0066CB54..0x0066CB61]
#[test]
fn get_melee_ring_position_answers_a_rings_stored_centre() {
    let mut world = World::default();
    let at = Vec3::new(1.0, 2.0, 3.0);
    let human = creature(&mut world, HUMAN, at);
    let dragon = creature(&mut world, HANDS, Vec3::ZERO);
    let right = Vec3::new(-3.0, 0.0, 0.0);
    world.get_mut(dragon).unwrap().creature.crust_nodes = vec![(RIGHT, right)];
    let area = world.get(human).unwrap().area;
    let chest = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    // (case, the object, the ring, the answer)
    let cases: [(&str, u32, i32, Option<Vec3>); 6] = [
        ("a human's ring 0", human, 0, Some(at)),
        ("an index at the count", human, 1, None),
        ("a negative index, as a huge one", human, -1, None),
        ("a dragon's ring 2, on its node", dragon, 2, Some(right)),
        ("past a dragon's count", dragon, 3, None),
        ("a placeable", chest, 0, None),
    ];
    for (case, who, ring, want) in cases {
        assert_eq!(ring_centre(&mut with_book(&mut world), who, ring), want, "{case}");
    }
}

/// When a script asks GetCreaturesInMeleeRing for an arc from the owner's facing, the command shall immediately push
/// the bodies on its ceil(length / 9) places from the start's, each once in the order met. [GetCreaturesInMeleeRing
/// 0x006712F0: 0x006713F0..0x0067141C, 0x00671434; GetBodiesInArc 0x007CC4F0: 0x007CC4FA, 0x007CC506, 0x007CC515,
/// 0x007CC530..0x007CC590; ArcLength 0x007CAD50; WrapAngle 0x007CAD20]
#[test]
fn get_creatures_in_melee_ring_answers_the_bodies_on_the_arc_from_the_facing() {
    /// (case, the bodies as (place, row) in the order made, the owner's facing, the arc's start and end, the bodies
    /// pushed by their index among those made, the place a narrow attacker from afar claims first)
    struct Case(
        &'static str,
        &'static [(usize, i32)],
        Vec3,
        f32,
        f32,
        &'static [usize],
        Option<usize>,
    );
    const B5_6: &[(usize, i32)] = &[(5, NARROW), (6, NARROW)];
    let cases = [
        Case(
            "0 to 9: place 0",
            &[(0, NARROW), (20, NARROW)],
            Vec3::Y,
            0.0,
            9.0,
            &[0],
            None,
        ),
        Case(
            "9 to 0 goes round from place 1",
            &[(0, NARROW), (20, NARROW)],
            Vec3::Y,
            9.0,
            0.0,
            &[1],
            None,
        ),
        Case(
            "405 to 414 is 45 to 54",
            &[(5, NARROW)],
            Vec3::Y,
            405.0,
            414.0,
            &[0],
            None,
        ),
        Case("-315 to -306 too", &[(5, NARROW)], Vec3::Y, -315.0, -306.0, &[0], None),
        Case(
            "0 to 360: the whole ring",
            &[(0, NARROW), (39, NARROW)],
            Vec3::Y,
            0.0,
            360.0,
            &[0, 1],
            None,
        ),
        Case("equal ends: no place", B5_6, Vec3::Y, 50.0, 50.0, &[], None),
        Case("from the place the start is in", B5_6, Vec3::Y, 53.0, 55.0, &[0], None),
        Case(
            "a length within one place: one place",
            B5_6,
            Vec3::Y,
            45.0,
            46.0,
            &[0],
            None,
        ),
        Case(
            "a length into a second place: two",
            B5_6,
            Vec3::Y,
            45.0,
            54.5,
            &[0, 1],
            None,
        ),
        Case(
            "a length of 3 from 53: one place, though 56 is place 6's",
            B5_6,
            Vec3::Y,
            53.0,
            56.0,
            &[0],
            None,
        ),
        Case(
            "355 to 10 through place 0",
            &[(39, NARROW), (0, NARROW), (1, NARROW)],
            Vec3::Y,
            355.0,
            10.0,
            &[0, 1],
            None,
        ),
        Case(
            "from the owner's facing",
            &[(0, NARROW), (10, NARROW)],
            Vec3::X,
            0.0,
            9.0,
            &[1],
            None,
        ),
        Case(
            "behind the turn",
            &[(0, NARROW), (10, NARROW)],
            Vec3::X,
            -90.0,
            -81.0,
            &[0],
            None,
        ),
        Case(
            "each once, in the order met",
            &[(6, NARROW), (4, HUMAN)],
            Vec3::Y,
            27.0,
            72.0,
            &[1, 0],
            None,
        ),
        Case("a claim is no body", &[], Vec3::Y, 45.0, 63.0, &[], Some(5)),
    ];
    for Case(case, bodies, facing, start, end, want, claimed) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
        let made: Vec<u32> = bodies
            .iter()
            .map(|&(p, row)| creature(&mut world, row, at_bearing(Vec3::ZERO, middle(p), radius(HUMAN_SPACE))))
            .collect();
        if let Some(p) = claimed {
            let a = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(p), FAR));
            claim(&mut world, a, owner).unwrap();
        }
        perceive(&mut world, owner, &made);
        refresh_open(&mut world, owner);
        world.get_mut(owner).unwrap().orientation = facing;
        let got = in_melee_ring(&mut world, owner, &[O(owner), F(start), F(end), I(0)]).unwrap();
        let want: Vec<u32> = want.iter().map(|&i| made[i]).collect();
        assert_eq!(got, want, "{case}");
    }
}

/// When a script asks GetCreaturesInMeleeRing with its hostile flag exactly 1, the command shall immediately push only
/// the bodies hostile to the owner, in the order met; any other flag keeps them all. [GetCreaturesInMeleeRing
/// 0x006712F0: 0x0067143E; ForScript_IsObjectHostile 0x0064BB40; RemoveAt 0x004A62E0]
#[test]
fn get_creatures_in_melee_ring_keeps_only_the_hostile_with_a_flag_of_1() {
    /// The owner's group, a group hostile to it, and one that is not.
    const OWN: i32 = 5;
    const FOE: i32 = 6;
    const OTHER: i32 = 7;
    let mut world = World::default();
    world.set_hostile(OWN, FOE, true);
    let owner = grouped(&mut world, ALWAYS, OWN, Vec3::ZERO);
    let on = |p: usize| at_bearing(Vec3::ZERO, middle(p), radius(HUMAN_SPACE));
    // Two that are not hostile in a row: a removal does not step past the next body.
    let f1 = grouped(&mut world, NARROW, OWN, on(0));
    let f2 = grouped(&mut world, NARROW, OTHER, on(1));
    let h1 = grouped(&mut world, NARROW, FOE, on(2));
    let h2 = grouped(&mut world, NARROW, FOE, on(3));
    perceive(&mut world, owner, &[f1, f2, h1, h2]);
    refresh_open(&mut world, owner);
    // (case, the flag, the bodies pushed)
    let cases: [(&str, i32, Vec<u32>); 4] = [
        ("1: the hostile alone", 1, vec![h1, h2]),
        ("0: all", 0, vec![f1, f2, h1, h2]),
        ("2: all", 2, vec![f1, f2, h1, h2]),
        ("-1: all", -1, vec![f1, f2, h1, h2]),
    ];
    for (case, flag, want) in cases {
        let got = in_melee_ring(&mut world, owner, &[O(owner), F(0.0), F(36.0), I(flag)]).unwrap();
        assert_eq!(got, want, "{case}");
    }
}

/// When a script calls GetCreaturesInMeleeRing, the command shall immediately pop the owner, the start, the end and the
/// hostile flag in that order, then the ring only if given, else ring 0. [GetCreaturesInMeleeRing 0x006712F0:
/// 0x00671329, 0x00671361, 0x00671375, 0x0067138F, 0x0067139D, 0x006713A1, 0x006713D4, 0x006713DD, 0x006714AF;
/// MeleeRings:: GetBodiesInArc 0x007CC6E0: 0x007CC6E6, 0x007CC6F9]
#[test]
fn get_creatures_in_melee_ring_pops_its_arguments_the_ring_last_and_optional() {
    const NODE: Vec3 = Vec3::new(20.0, 0.0, 0.0);
    let mut world = World::default();
    let owner = creature(&mut world, SPARSE, Vec3::ZERO);
    world.get_mut(owner).unwrap().creature.crust_nodes = vec![(LEFT, NODE)];
    // Ring 0 and ring 1 are both of ring 0's space, update-always.
    let r = radius(HALF_SPACE);
    let b0 = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(0), r));
    let far = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(20), r));
    let b1 = creature(&mut world, NARROW, at_bearing(NODE, middle(0), r));
    perceive(&mut world, owner, &[b0, far, b1]);
    refresh_open(&mut world, owner);
    let area = world.get(owner).unwrap().area;
    let chest = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    // (case, the arguments, the bodies pushed)
    let cases: [(&str, Vec<Value>, Vec<u32>); 9] = [
        ("four arguments: ring 0", vec![O(owner), F(0.0), F(9.0), I(0)], vec![b0]),
        (
            "the fifth is the ring",
            vec![O(owner), F(0.0), F(9.0), I(0), I(1)],
            vec![b1],
        ),
        (
            "the second is the start",
            vec![O(owner), F(9.0), F(0.0), I(0)],
            vec![far],
        ),
        (
            "a ring at the count",
            vec![O(owner), F(0.0), F(360.0), I(0), I(3)],
            vec![],
        ),
        (
            "a negative ring, as a huge one",
            vec![O(owner), F(0.0), F(360.0), I(0), I(-1)],
            vec![],
        ),
        (
            "the least ring",
            vec![O(owner), F(0.0), F(360.0), I(0), I(i32::MIN)],
            vec![],
        ),
        (
            "an owner that is a placeable",
            vec![O(chest), F(0.0), F(360.0), I(0)],
            vec![],
        ),
        ("no object", vec![O(OBJECT_INVALID), F(0.0), F(360.0), I(0)], vec![]),
        (
            "an owner with no body on the arc",
            vec![O(owner), F(90.0), F(99.0), I(0)],
            vec![],
        ),
    ];
    for (case, args, want) in cases {
        assert_eq!(in_melee_ring(&mut world, owner, &args).unwrap(), want, "{case}");
    }
}

/// If an argument of GetCreaturesInMeleeRing is not of its type, then the script shall immediately fail, the ring
/// among them where it is given. [GetCreaturesInMeleeRing 0x006712F0 at 0x00671332]
#[test]
fn get_creatures_in_melee_ring_fails_the_script_on_an_argument_of_the_wrong_type() {
    let mut world = World::default();
    let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
    let s = || Value::String(std::sync::Arc::from("x"));
    let cases: [(&str, Vec<Value>); 5] = [
        ("the owner", vec![s(), F(0.0), F(9.0), I(0)]),
        ("the start", vec![O(owner), s(), F(9.0), I(0)]),
        ("the end", vec![O(owner), F(0.0), s(), I(0)]),
        ("the flag", vec![O(owner), F(0.0), F(9.0), s()]),
        ("the ring", vec![O(owner), F(0.0), F(9.0), I(0), s()]),
    ];
    for (case, args) in cases {
        assert!(in_melee_ring(&mut world, owner, &args).is_err(), "{case}");
    }
}

/// When a creature's strike point is asked from a point, the creature shall immediately answer the centre of its
/// nearest ring by 3-D distance less radius not closed all round, else its position. [GetStrikePoint 0x006A4EA0:
/// 0x006A4ED1, 0x006A4ED8..0x006A4EF3; NearestUsableRing 0x007CC1A0: 0x007CC259..0x007CC286; BuildEdgeDistanceKeys
/// 0x007CBCA0; ArcLength 0x007CAD50]
#[test]
fn a_creatures_strike_point_is_its_nearest_usable_rings_centre() {
    /// (case, the creature's row and place, its crust nodes, the point asked from, the strike point)
    struct Case(&'static str, i32, Vec3, &'static [(i32, Vec3)], Vec3, Vec3);
    const AT: Vec3 = Vec3::new(3.0, 4.0, 5.0);
    const O3: Vec3 = Vec3::ZERO;
    const X10: Vec3 = Vec3::new(10.0, 0.0, 0.0);
    const HAND_ONE: &[(i32, Vec3)] = &[(LEFT, X10)];
    const HANDS_APART: &[(i32, Vec3)] = &[(LEFT, X10), (RIGHT, Vec3::new(-10.0, 0.0, 0.0))];
    const FAR_OFF: Vec3 = Vec3::new(500.0, 500.0, 0.0);
    const FROM_N: Vec3 = Vec3::new(0.0, 2.0, 0.0);
    const AHEAD: Vec3 = Vec3::new(0.0, MOST_OFFSET * OFFSET_SHARE, 0.0);
    const CASES: &[Case] = &[
        Case(
            "ring 0 closed all round and no other: the position",
            CLOSED,
            AT,
            &[],
            O3,
            AT,
        ),
        Case("from any side", CLOSED, AT, &[], Vec3::new(10.0, 4.0, 5.0), AT),
        Case(
            "ring 0's offset moves it off the creature",
            FAR_FORWARD,
            O3,
            &[],
            Vec3::new(0.0, 5.0, 0.0),
            AHEAD,
        ),
        Case(
            "from behind too",
            FAR_FORWARD,
            O3,
            &[],
            Vec3::new(0.0, -5.0, 0.0),
            AHEAD,
        ),
        Case(
            "from the left the left hand",
            HANDS,
            O3,
            HANDS_APART,
            Vec3::new(15.0, 0.0, 0.0),
            X10,
        ),
        Case(
            "from the right the right hand",
            HANDS,
            O3,
            HANDS_APART,
            Vec3::new(-15.0, 0.0, 0.0),
            Vec3::new(-10.0, 0.0, 0.0),
        ),
        Case(
            "a closed ring 0 passed even from its centre",
            HANDS,
            O3,
            &[(LEFT, X10), (RIGHT, Vec3::new(-20.0, 0.0, 0.0))],
            O3,
            X10,
        ),
        Case("0 to 360 is closed", CLOSED_R1, O3, HAND_ONE, FROM_N, X10),
        Case("0 to 350 is usable", ALMOST_R1, O3, HAND_ONE, FROM_N, O3),
        Case(
            "350 to 340 goes round, 350 degrees, usable",
            WRAPPED_R1,
            O3,
            HAND_ONE,
            FROM_N,
            O3,
        ),
        Case("an arc not a number is usable", NAN_R1, O3, HAND_ONE, FROM_N, O3),
        Case(
            "equal keys: ring 0",
            TWO,
            O3,
            &[(LEFT, Vec3::new(4.0, 0.0, 0.0))],
            Vec3::new(2.0, 0.0, 0.0),
            O3,
        ),
        Case(
            "equal keys swapped: ring 0",
            TWO,
            Vec3::new(4.0, 0.0, 0.0),
            &[(LEFT, O3)],
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 0.0),
        ),
        Case(
            "a broodmother's 75 to -67 is usable",
            BROOD,
            Vec3::new(50.0, 0.0, 0.0),
            &[],
            Vec3::new(50.0, 10.0, 0.0),
            Vec3::new(50.0, 0.0, 0.0),
        ),
        Case(
            "each ring its own: the left",
            EDGE,
            FAR_OFF,
            &[(LEFT, Vec3::new(-10.0, 0.0, 0.0)), (RIGHT, X10)],
            Vec3::new(-9.0, 0.0, 0.0),
            Vec3::new(-10.0, 0.0, 0.0),
        ),
        Case(
            "each ring its own: the right",
            EDGE,
            FAR_OFF,
            &[(LEFT, Vec3::new(-10.0, 0.0, 0.0)), (RIGHT, X10)],
            Vec3::new(9.0, 0.0, 0.0),
            X10,
        ),
        Case(
            "and ring 0",
            EDGE,
            FAR_OFF,
            &[(LEFT, Vec3::new(-10.0, 0.0, 0.0)), (RIGHT, X10)],
            FAR_OFF,
            FAR_OFF,
        ),
        Case(
            "the height counts",
            EDGE,
            FAR_OFF,
            &[(LEFT, Vec3::new(0.0, 0.0, 8.0)), (RIGHT, Vec3::new(5.0, 0.0, 0.0))],
            O3,
            Vec3::new(5.0, 0.0, 0.0),
        ),
        Case(
            "below zero inside a smaller ring",
            EDGE,
            FAR_OFF,
            &[(LEFT, Vec3::new(3.0, 0.0, 0.0)), (RIGHT, O3)],
            O3,
            O3,
        ),
        Case(
            "the distance less the radius, not their squares",
            EDGE,
            FAR_OFF,
            &[(LEFT, Vec3::new(-6.0, 0.0, 0.0)), (RIGHT, Vec3::new(3.6, 0.0, 0.0))],
            O3,
            Vec3::new(-6.0, 0.0, 0.0),
        ),
    ];
    for &Case(case, row, at, nodes, from, want) in CASES {
        let mut world = World::default();
        let c = creature(&mut world, row, at);
        world.get_mut(c).unwrap().creature.crust_nodes = nodes.to_vec();
        let _ = centre(&mut world, c, 0);
        let got = striking_point(&with_book(&mut world), c, from);
        assert!(near(got, want), "{case}: {got:?}");
    }
}

/// When the strike point of an object that is no creature or placeable is asked, the object shall immediately answer
/// its position, from wherever it is asked and with no ring offset. [CCObject::GetStrikePoint 0x0069A090:
/// 0x0069A094..0x0069A0AB]
#[test]
fn an_object_of_another_kind_strikes_at_its_position() {
    let kinds = [
        ObjectType::Item,
        ObjectType::Trigger,
        ObjectType::Waypoint,
        ObjectType::Sound,
        ObjectType::AreaOfEffect,
        ObjectType::Projectile,
        ObjectType::Store,
    ];
    let at = Vec3::new(3.0, -4.0, 5.0);
    for kind in kinds {
        let mut world = World::default();
        let area = world.get(world.hero()).unwrap().area;
        let o = world.add(kind, "o", "o", area, at);
        // An appearance whose ring 0 would sit along the facing, were the object a creature.
        world.get_mut(o).unwrap().appearance = FAR_FORWARD;
        for from in [Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), Vec3::new(-5.0, 9.0, 3.0), at] {
            assert_eq!(
                striking_point(&with_book(&mut world), o, from),
                at,
                "{kind:?} from {from:?}"
            );
        }
    }
}
