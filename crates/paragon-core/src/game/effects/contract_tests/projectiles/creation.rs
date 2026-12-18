use super::*;
use crate::scripting::commands::names::{FIRE_PROJECTILE, GET_OBJECT_TYPE};

/// GetObjectType's answer for a projectile (OBJECT_TYPE_PROJECTILE).
const OBJECT_TYPE_PROJECTILE: i32 = 256;

/// When a script fires a projectile of type 0, the effect commands shall immediately push OBJECT_INVALID and make no
/// projectile. [FireProjectile/FireHomingProjectile 0x00661C70: 0x00661D72; CProjectile::LoadModel 0x007E7390,
/// 0x007E73D9]
#[test]
fn a_projectile_of_type_0_is_none() {
    let (mut w, me, them) = firing_world();
    let (a, _) = fired(&mut w, me, fire_projectile_ops(0, Vec3::ZERO, ONES, 9, 1, me));
    let (b, _) = fired(&mut w, me, fire_homing_ops(0, Vec3::ZERO, them, 9, me));
    let c = fire_model_row(&mut w, 0);
    for (case, id) in [
        ("FireProjectile", a),
        ("FireHomingProjectile", b),
        ("row 0 with its models at hand", c),
    ] {
        assert_eq!(id, OBJECT_INVALID, "{case}");
    }
    let none = w
        .ids()
        .into_iter()
        .all(|id| w.get(id).unwrap().kind != ObjectType::Projectile);
    assert!(none, "no projectile made");
}

/// When a script calls FireProjectile, the effect commands shall immediately push a new projectile holding its six
/// arguments as popped, the wide angle as any non-zero, and no target object. [0x00661C70 case 0xC1:
/// 0x00661C8D..0x00661D65, 0x00661D9D..0x00661DE3 (SETNZ 0x00661DD6), 0x00661CFC, 0x00661E33]
#[test]
fn fire_projectile_holds_its_arguments() {
    struct Case {
        case: &'static str,
        wide: i32,
        held: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "one is wide", wide: 1, held: true },
        Case { case: "two is wide", wide: 2, held: true },
        Case { case: "a negative is wide", wide: -1, held: true },
        Case { case: "zero is narrow", wide: 0, held: false },
    ];
    for Case { case, wide, held } in CASES {
        let (mut w, me, them) = firing_world();
        let source = Vec3::new(1.0, 2.0, 3.0);
        let point = Vec3::new(4.0, 5.0, 6.0);
        let (id, p) = fired(&mut w, me, fire_projectile_ops(7, source, point, 9, wide, them));
        let p = p.expect(case);
        assert_eq!(
            cmd(&mut w, None, me, GET_OBJECT_TYPE, &[O(id)]).0,
            [I(OBJECT_TYPE_PROJECTILE)],
            "{case}"
        );
        assert_eq!((p.kind, p.flying.at, p.point), (7, source, point), "{case}");
        assert_eq!((p.crust, p.wide_angle, p.event_target), (9, held, them), "{case}");
        assert_eq!((p.target, position_of(&w, id)), (OBJECT_INVALID, source), "{case}");
    }
}

/// FireHomingProjectile writes the target before StartProjectile (0x00679B41) checks for -1.
/// The first two CRT draws (41, 18467) select slots 1 and 7 of the default hook table.
#[test]
fn projectile_start_picks_a_hook_even_for_a_script_shot_at_a_stale_id() {
    let (mut w, me, them) = firing_world();
    let mut expected = *w.random();
    for (target, hook) in [(OBJECT_INVALID, 0), (them, 8), (12345, 15)] {
        let (_, p) = fired(&mut w, me, fire_homing_ops(1, Vec3::ZERO, target, 0, me));
        if target != OBJECT_INVALID {
            expected.crt_rand();
        }
        assert_eq!(p.unwrap().hook, hook, "target {target}");
        assert_eq!(*w.random(), expected, "target {target}");
    }
}

/// StartProjectile uses the projectile's own record. An ability ignores a pending attack miss,
/// while the actual miss has just one possible hook and consumes no draw at load.
#[test]
fn projectile_start_rolls_once_for_an_ability_and_never_for_a_miss() {
    use crate::game::combat::attack::RESULT_MISS;
    use crate::game::effects::projectiles::load_projectile;
    use crate::test_support::Tables;

    let (mut w, target, shooter) = firing_world();
    w.creature_data_mut(shooter).attack.hands[0].result = RESULT_MISS;
    let mut expected = *w.random();
    expected.crt_rand();
    let ammo = crate::game::combat::attack::tests_support::weapon(&mut w, 27);
    w.holdings_mut(shooter)
        .unwrap()
        .equipped
        .insert(crate::game::items::SLOT_RANGEDAMMO, ammo);
    let tables = Tables {
        ints: &[
            (crate::tables::abi_base::ID, "Projectile", 42, 1),
            (crate::tables::bitm_base::ID, "Projectile", 27, 1),
        ],
        ..Tables::NONE
    };
    for (ability, hook) in [(Some(42), 8), (None, 5)] {
        let id = load_projectile(&mut w, &tables, shooter, target, Vec3::ZERO, ability).unwrap();
        assert_eq!(w.projectile(id).unwrap().hook, hook);
        assert_eq!(*w.random(), expected);
    }
}

/// When a script calls FireHomingProjectile, the effect commands shall immediately push a new projectile holding its
/// five arguments as popped, the target unchecked, the point (0, 0, 0), and no wide angle. [0x00661C70 case 0x172:
/// 0x00661D0D, 0x00661CC6..0x00661CD9, 0x00661D38, 0x00661DC1]
#[test]
fn fire_homing_projectile_holds_its_arguments() {
    let (mut w, me, them) = firing_world();
    // (case, target given)
    for (case, target) in [("a creature", them), ("an id of no object", 12345)] {
        let source = Vec3::new(1.0, 2.0, 3.0);
        let (id, p) = fired(&mut w, me, fire_homing_ops(8, source, target, 11, me));
        let p = p.expect(case);
        assert_eq!(
            (p.kind, p.flying.at, position_of(&w, id)),
            (8, source, source),
            "{case}"
        );
        assert_eq!((p.target, p.point), (target, Vec3::ZERO), "{case}");
        assert_eq!((p.crust, p.wide_angle, p.event_target), (11, false, me), "{case}");
    }
}

/// When a script fires a projectile, the projectile shall immediately be flying from its source, with no owner.
/// [0x00661C70: 0x00661E22; AttachToHoldNode 0x007E6F70: 0x007E6FB2, 0x007E705D, 0x007E70C0]
#[test]
fn a_scripts_projectile_flies_from_its_making() {
    let (mut w, me, them) = firing_world();
    let source = Vec3::new(1.0, 2.0, 0.5);
    let point = Vec3::new(6.0, 2.0, 0.5);
    let shots = [
        (
            "FireProjectile",
            fire_projectile_ops(3, source, point, 1043, 0, OBJECT_INVALID),
        ),
        (
            "FireHomingProjectile",
            fire_homing_ops(3, source, them, 1043, OBJECT_INVALID),
        ),
    ];
    for (case, ops) in shots {
        let (id, p) = fired(&mut w, me, ops);
        let p = p.expect(case);
        assert_eq!(position_of(&w, id), source, "{case}");
        assert_eq!(
            (p.owner, p.crust, p.phase),
            (OBJECT_INVALID, 1043, Phase::Flying),
            "{case}"
        );
        assert!(p.in_flight(), "{case}");
    }
}

/// When a maker makes a projectile, the projectile manager shall immediately hold it at the source with the maker's row
/// and writes, and no owner, target or event target the maker leaves unwritten. [CProjectile 0x007E8410: 0x007E8516,
/// 0x007E84A6..0x007E84B9, 0x007E8574..0x007E8580; CProjectile::New 0x00679670]
#[test]
fn a_made_projectile_has_its_makers_row_source_and_writes() {
    let mut w = World::default();
    let source = Vec3::new(1.0, 2.0, 3.0);
    let bare = added_projectile(&mut w, 7, OBJECT_INVALID, source, |_| {});
    let written = added_projectile(&mut w, 3, OBJECT_INVALID, Vec3::ZERO, |p| {
        p.owner = 9;
        p.crust = 2;
    });
    let p = w.projectile(bare).unwrap();
    assert_eq!(
        (position_of(&w, bare), p.kind),
        (source, 7),
        "the maker's row and source"
    );
    let unwritten = (p.owner, p.target, p.event_target, p.crust);
    assert_eq!(
        unwritten,
        (OBJECT_INVALID, OBJECT_INVALID, OBJECT_INVALID, 0),
        "the constructor's"
    );
    let p = w.projectile(written).unwrap();
    assert_eq!(
        (p.owner, p.crust, p.target),
        (9, 2, OBJECT_INVALID),
        "the maker's writes stand over them"
    );
}

/// What makes the projectile of [`a_projectile_is_in_the_area_given_or_the_controlled_creatures`].
#[derive(Clone, Copy)]
enum Maker {
    /// A maker giving the area of that index, or none.
    Given(Option<usize>),
    /// FireProjectile.
    Script,
    /// FireHomingProjectile at a creature in the first area.
    Homing,
}

/// When a projectile is made, the projectile manager shall immediately put it in the area given, else in the controlled
/// creature's area, else in no area. [CProjectile::Start 0x007E8700: 0x007E8711..0x007E8728; 0x00661C70: 0x00661E18]
#[test]
fn a_projectile_is_in_the_area_given_or_the_controlled_creatures() {
    struct Case {
        case: &'static str,
        hero_in: Option<usize>,
        controlled: bool,
        maker: Maker,
        expect: Option<usize>,
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "the area given, not the controlled creature's", hero_in: Some(1), controlled: true, maker: Maker::Given(Some(0)), expect: Some(0) },
        Case { case: "none given: the controlled creature's", hero_in: Some(1), controlled: true, maker: Maker::Given(None), expect: Some(1) },
        Case { case: "a script's: the controlled creature's", hero_in: Some(1), controlled: true, maker: Maker::Script, expect: Some(1) },
        Case { case: "a homing one's: not its target's or caller's", hero_in: Some(1), controlled: true, maker: Maker::Homing, expect: Some(1) },
        Case { case: "the controlled creature in no area", hero_in: None, controlled: true, maker: Maker::Given(None), expect: None },
        Case { case: "nobody controlled", hero_in: Some(1), controlled: false, maker: Maker::Given(None), expect: None },
    ];
    for Case {
        case,
        hero_in,
        controlled,
        maker,
        expect,
    } in cases
    {
        let (mut w, areas) = start_world(hero_in);
        if !controlled {
            w.party_state_mut().selection.put(&[]);
        }
        let me = w.add(ObjectType::Placeable, "catapult", "c", areas[0], Vec3::ZERO);
        let them = w.add(ObjectType::Creature, "t", "t", areas[0], Vec3::ZERO);
        let id = match maker {
            Maker::Given(area) => {
                let area = area.map_or(OBJECT_INVALID, |i| areas[i]);
                added_projectile(&mut w, 5, area, Vec3::ZERO, |_| {})
            }
            Maker::Script => fired(&mut w, me, fire_projectile_ops(7, Vec3::ZERO, ONES, 0, 0, me)).0,
            Maker::Homing => fired(&mut w, me, fire_homing_ops(7, Vec3::ZERO, them, 0, me)).0,
        };
        assert_eq!(area_of(&w, id), expect.map_or(OBJECT_INVALID, |i| areas[i]), "{case}");
    }
}

/// When a projectile is made in an area, the projectile manager shall never put it on that area's object lists.
/// [CProjectile::Start 0x007E8700: 0x007E8728 writes the id alone; CCArea::AddObject 0x0068BF90 not called]
#[test]
fn a_projectile_is_on_no_areas_object_list() {
    let (mut w, [_, b]) = start_world(Some(1));
    let hero = w.hero();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", b, Vec3::new(1.0, 0.0, 0.0));
    let given = added_projectile(&mut w, 5, b, Vec3::new(0.5, 0.0, 0.0), |_| {});
    let taken = added_projectile(&mut w, 5, OBJECT_INVALID, Vec3::new(2.0, 0.0, 0.0), |_| {});
    assert_eq!((area_of(&w, given), area_of(&w, taken)), (b, b));
    assert_eq!(w.objects_by_x(b), [hero, chest]);
}

/// When a projectile's row model loads, the projectile shall immediately fly with the model box's length and width.
/// [CProjectile::LoadModel 0x007E7390: 0x007E7494, 0x007E7610, 0x007E7633]
#[test]
fn a_loaded_model_gives_the_flight_its_length_and_width() {
    let mut w = World::default();
    let id = fire_model_row(&mut w, MEASURED_ROW);
    let p = w.projectile(id).unwrap();
    assert!(p.in_flight());
    let flight = p.flight.as_ref().unwrap();
    assert_eq!((flight.length, flight.width), (0.9, 0.2));
}

/// If a projectile's row model does not load, then the projectile shall immediately be out of flight, its
/// length and width 0. [LoadModel 0x007E7390: 0x007E746D; MarkForRemoval 0x007E6850 (+0x444 = 2)]
#[test]
fn a_projectile_whose_model_fails_is_not_flying() {
    let mut w = World::default();
    let broken = fire_model_row(&mut w, BROKEN_ROW);
    let good = fire_model_row(&mut w, MEASURED_ROW);
    let p = w.projectile(broken).unwrap();
    assert!(!p.in_flight());
    let flight = p.flight.as_ref().unwrap();
    assert_eq!((flight.length, flight.width), (0.0, 0.0));
    assert!(w.projectile(good).unwrap().in_flight(), "a loaded one flies");
}

/// If a projectile's model does not load, then the projectile manager shall remove it at the first update of a frame
/// with game time and no pause, with no impact. [ClientAIMaster::Update 0x0064A2D0: 0x0064A314, 0x0064A4D2..0x0064A4DB;
/// CProjectileManager::Update 0x00679D20]
#[test]
fn a_projectile_whose_model_fails_goes_at_the_first_update_with_game_time() {
    let (mut w, broken, _) = fired_by_placeable(|f, me| fire_at(f, BROKEN_ROW, Vec3::new(0.0, 1.0, 0.0), me));
    // The host's frames: the first of no game time, the second paused, the third with time.
    let mut step = 0;
    let trace = Trace::run(
        &mut w,
        |w| {
            let mut seen: Vec<&str> = due(w).iter().map(|_| "an event").collect();
            if w.get(broken).is_none() {
                seen.push("gone");
            }
            seen
        },
        |_| {},
        3,
        |w| {
            step += 1;
            let secs: f32 = if step == 1 { 0.0 } else { 0.05 };
            w.set_paused(step == 2, false);
            w.clock_mut().now += f64::from(secs);
            if w.projectile_update_secs(secs).is_some() {
                fly_projectiles(w, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
            }
        },
    );
    trace.within_updates(3, 3, &"gone");
    trace.never(&"an event");
}

/// Fixture for `CProjectile::LoadModel` (0x007E7390): prj_base's rows 0, `MEASURED_ROW` and `BROKEN_ROW`, each flying
/// at 10 m/s. The measured row's model loads with a box 0.9 long and 0.2 wide; the others' models do not load and have
/// no box.
struct ModelRows;

/// Fixture: the row whose model loads and is measured.
const MEASURED_ROW: i32 = 4;

impl crate::world::game::Data for ModelRows {
    fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
        (table == TABLE_PROJECTILES && matches!(column, "InitialSpeed" | "TopSpeed")).then_some(10.0)
    }
    fn projectile_length(&self, projectile: i32) -> Option<f32> {
        (projectile == MEASURED_ROW).then_some(0.9)
    }
    fn projectile_width(&self, projectile: i32) -> Option<f32> {
        (projectile == MEASURED_ROW).then_some(0.2)
    }
    fn projectile_model_loads(&self, projectile: i32) -> Option<bool> {
        Some(projectile == MEASURED_ROW)
    }
}

/// Fires a projectile of `row` from a placeable in an area, with [`ModelRows`] at hand.
fn fire_model_row(world: &mut World, row: i32) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let me = world.add(ObjectType::Placeable, "catapult", "c", area, Vec3::ZERO);
    let to = Vec3::new(0.0, 1.0, 0.0);
    rule(world, Some(&ModelRows), |f| fire_at(f, row, to, me)).0
}

/// A world with two areas and the hero controlled, in the area `hero_in` indexes (in none for `None`).
fn start_world(hero_in: Option<usize>) -> (World, [u32; 2]) {
    let mut w = World::default();
    let areas = [
        w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO),
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO),
    ];
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    w.put_in_area(hero, hero_in.map_or(OBJECT_INVALID, |i| areas[i]));
    (w, areas)
}

/// A script calling FireProjectile (0xC1) with these arguments: pushed last to first, so nType is popped first.
fn fire_projectile_ops(kind: i32, source: Vec3, point: Vec3, crust: i32, wide: i32, event_target: u32) -> Vec<Op> {
    let mut ops = vec![
        Op::Const(Value::Object(event_target)),
        Op::Const(Value::Int(wide)),
        Op::Const(Value::Int(crust)),
    ];
    push_vector(&mut ops, point);
    push_vector(&mut ops, source);
    ops.extend([
        Op::Const(Value::Int(kind)),
        Op::Action {
            command: FIRE_PROJECTILE,
            args: 6,
        },
        Op::Retn,
    ]);
    ops
}
