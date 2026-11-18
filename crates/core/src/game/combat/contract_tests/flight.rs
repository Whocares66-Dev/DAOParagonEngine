//! The combat page's requirements: a projectile's flight, one update at a time (`CProjectile::Launch` 0x007E80E0,
//! `UpdateFlying` 0x007E9170, `SweepCollision` 0x007E8C10, `ComputeLaunchAngle` 0x007E7CF0, `ComputeStuckPosition`
//! 0x007E6A80, `ScatterMissAim` 0x007E76D0): where it goes, how fast, what stops it and where it sticks. A flight is
//! asked through [`Flying::update`], the call the projectile manager's update makes each frame.

use super::*;
use crate::game::combat::ability::Flight;
use crate::game::combat::projectile::{
    ARROW_MASK, ARROW_SWEEP_BEYOND_SPACE, ArrowStop, Flying, LONGEST_FLIGHT, SILENT_SURFACE, Struck, arrow_stopped_by,
    arrow_sweep_skip, launch_angle, scatter_miss_aim, struck_by_static_ray, stuck_depth,
};
use crate::math::Quat;
use crate::random::Randoms;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;

/// prj_base's Arrow row: 60 m/s, swept against the level.
const ARROW: Flight = Flight {
    initial: 60.0,
    acceleration: 0.0,
    min: 60.0,
    top: 60.0,
    simulation: false,
    mass: 0.0,
    static_collisions: true,
    dynamic_collisions: false,
    length: 0.0,
    width: 0.0,
};

/// A ballistic row: 30 m/s, mass 2, swept.
const TRAP: Flight = Flight {
    initial: 30.0,
    simulation: true,
    mass: 2.0,
    ..ARROW
};

/// The gravity a ballistic row's velocity gains each second, times its mass (the three floats at 0x00C11840).
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -9.81);

/// A straight flight ends within this of its aim (0x00B23A4C).
const ARRIVED_WITHIN: f32 = 0.01;

/// The shortest step that does not end a flight (0x007E9530).
const SHORTEST_STEP: f32 = 1e-6;

/// The shooter's and the target's ids the flights are given.
const SHOOTER: u32 = 1;
const TARGET: u32 = 2;

/// The launch's way is the y axis of a quaternion made through degrees (`ToAngle`'s factor at 0x00AF0E50,
/// `FromYawPitchRoll`'s at 0x00AF14C0, not exact inverses): a way is within this of the one asked, per metre and per
/// turn.
const LAUNCH_SLACK: f32 = 1e-6;

#[track_caller]
fn assert_near(got: Vec3, wanted: Vec3, scale: f32) {
    assert!(
        got.distance(wanted) <= LAUNCH_SLACK * scale,
        "{got:?}, wanted {wanted:?}"
    );
}

/// One update of `p` of `dt` toward `aim` with a skip no flight reaches, so a straight row is never swept (a sweep
/// asked fails the test).
fn step(p: &mut Flying, flight: &Flight, dt: f32, aim: Vec3) -> (Option<ArrowStop>, bool) {
    p.update(
        flight,
        dt,
        aim,
        f32::INFINITY,
        SHOOTER,
        TARGET,
        &mut || 0,
        &mut |_, _, _| panic!("swept"),
    )
}

/// A projectile at `at` launched by its first update toward `aim`: nothing moves.
fn launched(at: Vec3, flight: &Flight, aim: Vec3) -> Flying {
    let mut p = Flying::new(at);
    assert_eq!(step(&mut p, flight, 0.1, aim), (None, false));
    assert_eq!(p.at, at);
    p
}

/// A hold node's world turn: a quarter turn about +x, so its y axis points up (+z).
fn hold_turn() -> Quat {
    Quat::from_axis_angle(Vec3::X, std::f32::consts::FRAC_PI_2)
}

/// A straight row at `speed` m/s, neither accelerating nor swept.
fn straight_at(speed: f32) -> Flight {
    Flight {
        initial: speed,
        min: speed,
        top: speed,
        static_collisions: false,
        ..ARROW
    }
}

/// A projectile's state before its launch, for a case.
#[derive(Clone, Copy)]
enum Held {
    /// Not held: `GetLaunchRotation` turns it.
    Loose,
    /// Released from its owner's hold in [`hold_turn`].
    Held,
}

/// When a projectile not yet launched is updated, the projectile shall immediately take the initial speed along its
/// launch turn, toward the aim or along a held model's y axis, and move nothing. [Launch 0x007E80E0: 0x007E816F,
/// 0x007E81D9, 0x007E82A6..0x007E82F3; GetLaunchRotation 0x007E7F20]
#[test]
fn a_launch_takes_the_initial_speed_along_its_turn_and_moves_nothing() {
    let at = Vec3::new(1.0, 2.0, 3.0);
    // (case, held, the row, the aim from `at`, the way it leaves)
    let cases = [
        ("toward the aim", Held::Loose, ARROW, Vec3::new(10.0, 0.0, 0.0), Vec3::X),
        (
            "climbing with the way (its elevation)",
            Held::Loose,
            ARROW,
            Vec3::new(3.0, 0.0, 4.0),
            Vec3::new(0.6, 0.0, 0.8),
        ),
        (
            "toward an aim above and ahead",
            Held::Loose,
            ARROW,
            Vec3::new(0.0, 3.0, 4.0),
            Vec3::new(0.0, 0.6, 0.8),
        ),
        (
            "straight above: up",
            Held::Loose,
            ARROW,
            Vec3::new(0.0, 0.0, 5.0),
            Vec3::Z,
        ),
        (
            "on itself: Normalized's (1, 0, 0)",
            Held::Loose,
            ARROW,
            Vec3::ZERO,
            Vec3::X,
        ),
        (
            "held: along the model's turn, away from the aim",
            Held::Held,
            ARROW,
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::Z,
        ),
        (
            "held and ballistic, out of the arc's reach: along its turn",
            Held::Held,
            TRAP,
            Vec3::new(80.0, 0.0, 0.0),
            Vec3::Z,
        ),
    ];
    for (case, held, flight, aim, way) in cases {
        let mut p = match held {
            Held::Loose => Flying::new(at),
            Held::Held => Flying::new(at).held_in(hold_turn()),
        };
        assert_eq!(step(&mut p, &flight, 0.5, at + aim), (None, false), "{case}");
        assert_eq!(
            (p.at, p.flown, p.launched(), p.lost()),
            (at, 0.0, true, false),
            "{case}"
        );
        assert_near(p.heading(), way, 2.0);
        assert_near(p.velocity, way * flight.initial, 2.0 * flight.initial);
    }
}

/// When a ballistic projectile not held is launched, the projectile shall immediately pitch it by its arc's launch
/// angle, the low root's or the high one's when wide, toward the aim across the ground. [GetLaunchRotation 0x007E7F20:
/// 0x007E7F86, 0x007E7FA4; the angle to 1e-2 degrees]
#[test]
fn a_ballistic_launch_pitches_by_its_arcs_angle() {
    // (case, from, the aim's offset, wide, the horizontal distance and the height the angle is asked of)
    let cases = [
        (
            "a level aim, the low arc",
            Vec3::ZERO,
            Vec3::new(30.0, 0.0, 0.0),
            false,
            30.0,
            0.0,
        ),
        (
            "a level aim, the high arc",
            Vec3::ZERO,
            Vec3::new(30.0, 0.0, 0.0),
            true,
            30.0,
            0.0,
        ),
        (
            "the height apart from the distance",
            Vec3::new(1.0, 1.0, 2.0),
            Vec3::new(12.0, 16.0, 3.0),
            false,
            20.0,
            3.0,
        ),
    ];
    for (case, from, offset, wide, x, y) in cases {
        let mut p = Flying::new(from).with_wide_angle(wide);
        step(&mut p, &TRAP, 0.1, from + offset);
        let want = launch_angle(TRAP.initial, TRAP.mass, x, y, wide).unwrap();
        let got = p.heading().elevation();
        assert!(want > 1.0 && (got - want).abs() < 1e-2, "{case}: {got} {want}");
        assert!(
            (p.heading().to_angle() - offset.to_angle()).abs() < 1e-3,
            "{case}: the yaw"
        );
    }
}

/// If a ballistic projectile not held is launched at an aim its arc cannot reach, then the projectile shall immediately
/// be lost, its flight ended, never moved. [Launch 0x007E80E0 into MarkForRemoval 0x007E6850; ComputeLaunchAngle
/// 0x007E7CF0]
#[test]
fn a_ballistic_launch_out_of_reach_is_lost() {
    // (case, the aim, lost)
    let cases = [
        ("80 m is past a 30 m/s, mass 2 arc", Vec3::new(80.0, 0.0, 0.0), true),
        ("(30, 40) is 50 m off", Vec3::new(30.0, 40.0, 0.0), true),
        ("10 m is in reach", Vec3::new(10.0, 0.0, 0.0), false),
        ("straight up is flown, not removed", Vec3::new(0.0, 0.0, 500.0), false),
    ];
    for (case, aim, lost) in cases {
        let mut p = Flying::new(Vec3::ZERO);
        assert_eq!(step(&mut p, &TRAP, 0.1, aim), (None, lost), "{case}");
        assert_eq!((p.lost(), p.unreachable(), p.at), (lost, lost, Vec3::ZERO), "{case}");
        assert_eq!(p.velocity == Vec3::ZERO, lost, "{case}");
    }
}

/// When a projectile flies on, the projectile shall immediately turn its model along its velocity with no roll; before
/// its launch it gives the model no turn. [GetModelRotation 0x007E6D80; UpdateFlying 0x007E95E0..0x007E95FA]
#[test]
fn the_models_turn_follows_the_flight_with_no_roll() {
    let unlaunched = Flying::new(Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(
        (unlaunched.rotation(), unlaunched.heading()),
        (None, Vec3::ZERO),
        "before the launch"
    );
    for (case, flight) in [("a straight row", ARROW), ("a ballistic row", TRAP)] {
        let p = launched(Vec3::ZERO, &flight, Vec3::new(10.0, 10.0, 2.0));
        let turn = p.rotation().expect("launched");
        assert_near(turn.y_axis(), p.heading(), 1.0);
        assert!(
            turn.x_axis().z.abs() < LAUNCH_SLACK,
            "{case}: no roll, {:?}",
            turn.x_axis()
        );
    }
    let aim = Vec3::new(-3.0, 4.0, 2.0);
    let p = launched(Vec3::ZERO, &ARROW, aim);
    assert_near(p.rotation().unwrap().y_axis(), aim.normalized(), 2.0);
    let mut p = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
    assert_eq!(
        step(&mut p, &ARROW, 1.0 / 60.0, Vec3::new(0.0, 10.0, 0.0)),
        (None, false)
    );
    assert_eq!(p.heading(), Vec3::Y, "the aim moved: the new way");
    assert_near(p.rotation().unwrap().y_axis(), Vec3::Y, 2.0);
}

/// After a held projectile's launch, its model shall keep the held turn, roll and all, until an update that flies on.
/// [Launch 0x007E80E0: SetModelRotation 0x007E81D9; UpdateFlying 0x007E95E0..0x007E95FA]
#[test]
fn a_held_launch_keeps_the_models_own_turn_until_it_flies_on() {
    let aim = Vec3::new(10.0, 0.0, 0.0);
    let mut p = Flying::new(Vec3::ZERO).held_in(hold_turn());
    assert_eq!(p.rotation(), None);
    step(&mut p, &ARROW, 0.1, aim);
    assert_eq!(p.rotation(), Some(hold_turn()));
    step(&mut p, &ARROW, 1.0 / 60.0, aim);
    assert_eq!(
        p.rotation(),
        Some(Quat::from_yaw_pitch_roll(Vec3::X.to_angle(), Vec3::X.elevation(), 0.0))
    );
    assert!(
        (p.at.x - 1.0).abs() < 1e-4 && p.at.y.abs() < 1e-4 && p.at.z.abs() < 1e-4,
        "{:?}",
        p.at
    );
}

/// When a projectile is released from its owner's hold node, the projectile shall leave from the node's place plus the
/// node's turn of (0, 0, its offset), with the node's turn. [AttachToHoldNode 0x007E6F70; Launch 0x007E819D]
#[test]
fn a_held_arrow_leaves_from_its_models_place_in_the_node() {
    let node = Vec3::new(1.0, 2.0, 3.0);
    let mut p = Flying::released_from(node, hold_turn(), 0.5);
    assert_near(p.at, Vec3::new(1.0, 1.5, 3.0), 4.0);
    let at = p.at;
    step(&mut p, &ARROW, 0.1, Vec3::new(10.0, 0.0, 0.0));
    assert_eq!(p.at, at);
    assert_near(p.heading(), Vec3::Z, 1.0);
    assert_eq!(Flying::released_from(node, hold_turn(), 0.0).at, node);
}

/// When a straight projectile flies, the projectile shall immediately take its last speed plus acceleration x dt,
/// rounded once, floored at MinSpeed then cut to TopSpeed, toward its aim now. [UpdateFlying 0x007E9170: 0x007E91F6,
/// 0x007E9216..0x007E92E1, 0x007E92EF]
#[test]
fn a_straight_projectile_flies_its_stepped_speed_at_its_aim() {
    let rising = Flight {
        initial: 5.0,
        acceleration: 10.0,
        min: 15.0,
        top: 100.0,
        static_collisions: false,
        ..ARROW
    };
    let aim = Vec3::new(100.0, 0.0, 0.0);
    let mut p = launched(Vec3::ZERO, &rising, aim);
    step(&mut p, &rising, 0.1, aim);
    assert_eq!(
        (p.velocity, p.at),
        (Vec3::new(15.0, 0.0, 0.0), Vec3::new(1.5, 0.0, 0.0)),
        "the floor lifts it once"
    );
    for want in [16.0, 17.0] {
        step(&mut p, &rising, 0.1, aim);
        assert!(
            (p.speed() - want).abs() < 1e-4,
            "the acceleration adds on: {} {want}",
            p.speed()
        );
    }
    // (case, the row, the last speed, dt, the new speed)
    let cut = Flight {
        min: 20.0,
        top: 10.0,
        ..rising
    };
    let fine = Flight {
        acceleration: 1.0 + 2f32.powi(-9),
        min: 0.0,
        top: 10.0,
        ..ARROW
    };
    // Acceleration x dt is 2^-24 x (1 + 2^-27): a float's product is 2^-24, the tie that rounds 1 + 2^-24 to 1.
    let fine_dt = (1.0 - 2f32.powi(-9) + 2f32.powi(-18)) * 2f32.powi(-24);
    let cases = [
        ("cut to the top", rising, 150.0, 0.1, 100.0),
        ("the top taken where the floor is above it", cut, 0.0, 0.1, 10.0),
        ("the sum rounded once, wide", fine, 1.0, fine_dt, 1.0 + f32::EPSILON),
    ];
    for (case, flight, speed, dt, after) in cases {
        assert_eq!(flight.step(speed, dt), after, "{case}");
    }
    // The aim moves: the velocity turns to it, its length the row's.
    let mut p = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
    p.update(
        &ARROW,
        0.01,
        Vec3::new(0.0, 10.0, 0.0),
        0.0,
        SHOOTER,
        TARGET,
        &mut || 0,
        &mut |_, _, _| None,
    );
    assert!(p.at.x.abs() < 1e-6 && (p.at.y - 0.6).abs() < 1e-5, "{:?}", p.at);
    assert!((p.speed() - ARROW.initial).abs() < 1e-3);
}

/// When a ballistic projectile flies, the projectile shall immediately add gravity times its mass times dt to its
/// velocity and never re-aim it. [UpdateFlying 0x007E9321..0x007E937E]
#[test]
fn a_ballistic_projectile_falls_by_its_mass_and_is_not_re_aimed() {
    let mut p = launched(Vec3::ZERO, &TRAP, Vec3::new(20.0, 0.0, 0.0));
    let before = p.velocity;
    p.update(
        &TRAP,
        0.1,
        Vec3::new(0.0, 20.0, 0.0),
        0.0,
        SHOOTER,
        TARGET,
        &mut || 0,
        &mut |_, _, _| None,
    );
    assert_eq!(p.velocity, before + GRAVITY * TRAP.mass * 0.1, "the aim moved aside");
    let aim = Vec3::new(30.0, 0.0, 0.0);
    let mut p = launched(Vec3::ZERO, &TRAP, aim);
    let v0 = p.velocity;
    for _ in 0..5 {
        p.update(&TRAP, 0.1, aim, 1.6, SHOOTER, TARGET, &mut || 0, &mut |_, _, _| None);
    }
    assert!((p.velocity.z - (v0.z - 9.81)).abs() < 1e-3);
    assert_eq!(p.velocity.x, v0.x);
}

/// When a projectile's aim is strictly nearer than its step, the projectile shall immediately end the step on the aim,
/// a tie keeping the step's end. [UpdateFlying 0x007E93A6..0x007E9446: FCOMPP 0x007E9438]
#[test]
fn a_step_ends_on_an_aim_nearer_than_it() {
    let weightless = Flight { mass: 0.0, ..TRAP };
    // (case, the aim, where the step ends)
    let cases = [
        (
            "an aim half the step away",
            Vec3::new(0.0, 0.5, 0.0),
            Vec3::new(0.0, 0.5, 0.0),
        ),
        (
            "an aim at the step's length: a tie",
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ),
    ];
    for (case, aim, end) in cases {
        let mut p = launched(Vec3::ZERO, &TRAP, Vec3::new(20.0, 0.0, 0.0));
        p.velocity = Vec3::new(10.0, 0.0, 0.0);
        let got = p.update(
            &weightless,
            0.1,
            aim,
            0.0,
            SHOOTER,
            TARGET,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert_eq!(
            (got, p.at),
            ((None, false), end),
            "{case}: a ballistic row put on its aim flies on"
        );
    }
}

/// When a step moves a projectile under 1e-6 m, or a straight projectile ends within 0.01 m of its aim, the projectile
/// shall immediately end its flight, keeping the heading it had. [UpdateFlying 0x007E9530..0x007E95B2, 0x007E961E]
#[test]
fn a_flight_ends_on_a_step_under_a_micron_or_within_a_centimetre() {
    let crawl = Flight {
        initial: SHORTEST_STEP,
        min: 0.0,
        top: SHORTEST_STEP,
        static_collisions: false,
        ..ARROW
    };
    let mut p = launched(Vec3::ZERO, &crawl, Vec3::new(10.0, 0.0, 0.0));
    assert_eq!(
        step(&mut p, &crawl, 0.5, Vec3::new(10.0, 0.0, 0.0)),
        (None, true),
        "a crawl"
    );
    assert!(p.at.x > 0.0);
    // (case, the aim's x, the flight ends)
    let cases = [
        ("5 mm short of the aim: ended there", 1.005, true),
        ("2 cm short: flown on", 1.02, false),
    ];
    let flight = straight_at(10.0);
    for (case, aim_x, ends) in cases {
        let aim = Vec3::new(aim_x, 0.0, 0.0);
        let mut p = launched(Vec3::ZERO, &flight, aim);
        assert_eq!(step(&mut p, &flight, 0.1, aim), (None, ends), "{case}");
        assert!(p.at.x < aim_x, "{case}: not put on the aim");
        assert_eq!(aim.distance(p.at) < ARRIVED_WITHIN, ends, "{case}");
    }
    let mut p = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
    let before = p.heading();
    let aim = Vec3::new(0.0, 0.5, 0.0);
    let got = p.update(&ARROW, 0.1, aim, 100.0, SHOOTER, TARGET, &mut || 0, &mut |_, _, _| {
        panic!("swept")
    });
    assert_eq!(
        (got, p.at, p.heading()),
        ((None, true), aim, before),
        "an arriving step keeps the heading"
    );
}

/// When a ballistic projectile flies its arc to its aim, the projectile shall end the flight clamped on the aim, within
/// 1e-4 m, never lost. [UpdateFlying 0x007E9170; the arc integrated by velocity in steps of 2 ms]
#[test]
fn a_ballistic_flight_lands_on_its_aim_and_ends_there() {
    // (case, the aim, wide)
    let cases = [
        ("a level aim", Vec3::new(30.0, 0.0, 0.0), false),
        ("a raised aim, the high arc", Vec3::new(20.0, 20.0, 3.0), true),
        ("a lowered aim", Vec3::new(25.0, 0.0, -6.0), false),
    ];
    for (case, aim, wide) in cases {
        let mut p = Flying::new(Vec3::ZERO).with_wide_angle(wide);
        assert_eq!(
            p.update(&TRAP, 0.0, aim, 0.0, SHOOTER, TARGET, &mut || 0, &mut |_, _, _| None),
            (None, false)
        );
        assert!((p.speed() - TRAP.initial).abs() < 1e-3, "{case}");
        let (mut peak, mut ended) = (0.0f32, false);
        for _ in 0..4000 {
            let (stop, arrived) = p.update(&TRAP, 0.002, aim, 0.0, SHOOTER, TARGET, &mut || 0, &mut |_, _, _| None);
            assert_eq!(stop, None, "{case}");
            peak = peak.max(p.at.z);
            if arrived {
                ended = true;
                break;
            }
        }
        assert!(ended && !p.lost(), "{case}");
        assert!(p.at.distance(aim) < 1e-4, "{case}: {:?}", p.at);
        assert!(peak > 0.0, "{case}");
    }
}

/// A world with a creature of apr_base row `appearance` (the caster) and a placeable.
fn caster_world(appearance: i32) -> (World, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let caster = world.add(ObjectType::Creature, "caster", "caster", area, Vec3::ZERO);
    world.get_mut(caster).unwrap().appearance = appearance;
    let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
    (world, caster, door)
}

/// The caster's skip over the attack's appearance table.
fn skip_of(world: &mut World, caster: u32) -> f32 {
    let mut f = Functions::new(world);
    f.data = Some(&crate::game::combat::attack::tests_support::Appearances);
    arrow_sweep_skip(&f, caster)
}

/// When a projectile asks its caster's space, the projectile shall immediately answer the caster creature's personal
/// space now plus 1.2 m, and 0 for a caster that is no creature. [IsInsideCasterSpace 0x007E6A10: 0x007E6A3F, the
/// virtual call at 0x007E6A4B, 0x007E6A4D]
#[test]
fn the_skip_is_the_casters_space_now_plus_1_2_m() {
    // The attack's appearance table: row 1's PerSpace 0.35, row 7's 0.7.
    let (mut w, caster, door) = caster_world(1);
    assert_eq!(skip_of(&mut w, caster), 0.35 + ARROW_SWEEP_BEYOND_SPACE, "row 1");
    w.get_mut(caster).unwrap().appearance = 7;
    assert_eq!(
        skip_of(&mut w, caster),
        0.7 + ARROW_SWEEP_BEYOND_SPACE,
        "read again at each call: row 7"
    );
    for id in [door, 999, OBJECT_INVALID] {
        assert_eq!(skip_of(&mut w, id), 0.0, "{id}: no creature");
    }
}

/// Whether one update of a projectile under `flight` that has flown `flown`, toward 10 m off, asks the sweep.
fn sweeps(flight: &Flight, flown: f32, skip: f32) -> bool {
    let aim = Vec3::new(10.0, 0.0, 0.0);
    let mut p = launched(Vec3::ZERO, flight, aim);
    p.flown = flown;
    let mut asked = false;
    p.update(
        flight,
        1.0 / 60.0,
        aim,
        skip,
        SHOOTER,
        TARGET,
        &mut || 0,
        &mut |_, _, mask| {
            assert_eq!(mask, ARROW_MASK);
            asked = true;
            None
        },
    );
    asked
}

/// When a projectile has flown at least its skip, the projectile shall immediately sweep its step under the arrow's
/// mask, a ballistic row from its first step and a row without StaticCollisions never. [IsInsideCasterSpace 0x007E6A10:
/// JNZ 0x007E6A29, 0x007E6A61..0x007E6A68; SweepCollision 0x007E8C10]
#[test]
fn a_step_is_swept_once_the_skip_is_flown() {
    /// Fixture: a skip of the attack's row 7 caster.
    const SKIP: f32 = 0.7 + ARROW_SWEEP_BEYOND_SPACE;
    let ballistic = Flight {
        simulation: true,
        mass: 1.0,
        ..ARROW
    };
    let unswept = Flight {
        static_collisions: false,
        ..ARROW
    };
    // (case, the row, the distance flown, swept)
    let cases = [
        ("under the skip", ARROW, 0.0, false),
        ("just under it", ARROW, SKIP - 0.01, false),
        ("at it: a tie is outside", ARROW, SKIP, true),
        ("past it", ARROW, SKIP + 0.01, true),
        ("a ballistic row at its first step", ballistic, 0.0, true),
        ("a row without StaticCollisions", unswept, 5.0, false),
    ];
    for (case, flight, flown, swept) in cases {
        assert_eq!(sweeps(&flight, flown, SKIP), swept, "{case}");
    }
    assert!(
        sweeps(&ARROW, 0.0, 0.0),
        "a skip of 0, no creature caster: swept from the first step"
    );
}

/// An arrow launched from the origin toward `aim`, flown 2 m, then stopped on its next update by `struck` at `point`,
/// with each `rand()` answering `roll`: the stop, the arrow and how many rolls were drawn.
fn stopped_by(
    length: f32,
    aim: Vec3,
    point: Vec3,
    struck: Struck,
    target: u32,
    roll: u32,
) -> (Option<ArrowStop>, Flying, u32) {
    let flight = Flight { length, ..ARROW };
    let mut p = launched(Vec3::ZERO, &flight, aim);
    p.flown = 2.0;
    let mut drawn = 0;
    let (stop, _) = p.update(
        &flight,
        5.0 / 60.0,
        aim,
        1.6,
        SHOOTER,
        target,
        &mut || {
            drawn += 1;
            roll
        },
        &mut |_, _, _| Some((point, struck)),
    );
    (stop, p, drawn)
}

/// When a sweep meets a wall, or an object neither target nor shooter, the projectile shall immediately stop at the hit
/// point moved along its heading by its stuck depth, counted in the distance flown. [UpdateFlying
/// 0x007E946F..0x007E9516; SweepCollision 0x007E8CF9, 0x007E8D01]
#[test]
fn a_sweeps_stop_sticks_the_projectile_along_its_heading() {
    let aim = Vec3::new(10.0, 0.0, 0.0);
    let hit = Vec3::new(3.0, 0.0, 0.0);
    let wall = Struck::Wall { surface: Some(5) };
    // (case, what is met, the target, stopped, the object struck)
    let cases = [
        ("a wall", wall, TARGET, true, None),
        ("another object", Struck::Object(9), TARGET, true, Some(9)),
        ("the shooter", Struck::Object(SHOOTER), TARGET, false, None),
        ("the target", Struck::Object(TARGET), TARGET, false, None),
        (
            "a miss's former target, its target cleared",
            Struck::Object(TARGET),
            OBJECT_INVALID,
            true,
            Some(TARGET),
        ),
    ];
    for (case, struck, target, stopped, object) in cases {
        let (stop, p, _) = stopped_by(2.0, aim, hit, struck, target, 0);
        assert_eq!(stop.is_some(), stopped, "{case}");
        assert_eq!(arrow_stopped_by(struck, SHOOTER, target), stopped, "{case}");
        let Some(stop) = stop else {
            assert!((p.flown - (2.0 + 5.0)).abs() < 1e-4, "{case}: flown on, {}", p.flown);
            continue;
        };
        assert_eq!((stop.point, stop.object), (hit, object), "{case}");
        assert_eq!(stop.stuck, hit + p.heading() * stuck_depth(2.0, 0), "{case}");
        assert_eq!(
            (p.at, p.flown),
            (stop.stuck, 2.0 + stop.stuck.distance(Vec3::ZERO)),
            "{case}"
        );
    }
    // Along a slanted heading each component moves by its share; a hit off the side moves along the heading alone.
    let (stop, p, _) = stopped_by(2.0, Vec3::new(3.0, 4.0, 0.0), Vec3::new(1.0, 1.0, 1.0), wall, TARGET, 0);
    let (stop, h) = (stop.unwrap(), p.heading());
    for ((s, q), h) in stop
        .stuck
        .to_array()
        .iter()
        .zip(stop.point.to_array())
        .zip(h.to_array())
    {
        assert!((s - (q + h * 1.5)).abs() < 1e-6, "{:?}", stop.stuck);
    }
    let (stop, _, _) = stopped_by(2.0, aim, Vec3::new(3.0, 1.0, 0.0), wall, TARGET, 0);
    assert_near(stop.unwrap().stuck, Vec3::new(4.5, 1.0, 0.0), 4.5);
}

/// When a falling projectile is stopped, the projectile shall stick it along the heading it flew the step in with, not
/// the velocity gravity bent in that step. [ComputeStuckPosition 0x007E6A80: GetOrientation 0x00A5CD00, GetYAxis
/// 0x004CBD30]
#[test]
fn a_falling_projectile_sticks_along_the_heading_it_had_going_into_the_step() {
    let flight = Flight { length: 2.0, ..TRAP };
    let aim = Vec3::new(30.0, 0.0, 0.0);
    let mut p = launched(Vec3::ZERO, &flight, aim);
    assert_eq!(
        p.update(&flight, 0.1, aim, 0.0, SHOOTER, TARGET, &mut || 0, &mut |_, _, _| None),
        (None, false)
    );
    let before = p.heading();
    let hit = Vec3::new(5.0, 0.0, 1.0);
    let (stop, _) = p.update(&flight, 0.1, aim, 0.0, SHOOTER, TARGET, &mut || 0, &mut |_, _, _| {
        Some((hit, Struck::Wall { surface: None }))
    });
    let bent = p.velocity.normalized();
    assert!(
        (bent.z - before.z).abs() > 1e-3,
        "gravity bent the step: {before:?} {bent:?}"
    );
    assert_eq!(stop.unwrap().stuck, hit + before * 1.5);
}

/// When a projectile sticks, its depth shall be its model's length times (0.75 - 0.25 x (rand() % 100) / 100), one roll
/// drawn, the part held back rounded to a float once and then the difference. [ComputeStuckPosition 0x007E6A80:
/// 0x007E6A90..0x007E6A9B, FSTP 0x007E6AD5, 0x007E6AE3]
#[test]
fn a_stuck_projectile_sits_half_to_three_quarters_of_its_length_in() {
    // (case, the model's length, the roll, the depth)
    let cases = [
        ("at roll 0, three quarters", 2.0, 0, 1.5),
        ("at roll 1", 2.0, 1, 2.0 - (0.5 + 0.5 * 0.01)),
        ("at roll 25", 2.0, 25, 2.0 - (0.5 + 0.5 * 0.25)),
        ("at roll 50", 2.0, 50, 1.25),
        ("at roll 99", 2.0, 99, 1.005),
        ("roll 150 is roll 50", 2.0, 150, 1.25),
        ("roll 100 is roll 0", 2.0, 100, 1.5),
        ("a length of 0 sits at the hit point", 0.0, 37, 0.0),
    ];
    for (case, length, roll, depth) in cases {
        assert!(
            (stuck_depth(length, roll) - depth).abs() < 1e-6,
            "{case}: {}",
            stuck_depth(length, roll)
        );
    }
    assert_eq!(
        stuck_depth(2.0, 32767),
        stuck_depth(2.0, 67),
        "rand()'s greatest taken modulo 100"
    );
    for roll in 1..100 {
        assert!(
            stuck_depth(2.0, roll) < stuck_depth(2.0, roll - 1),
            "deeper at the lower roll {roll}"
        );
    }
    // Length 1, roll 57: rounded only twice, the depth is the float just below 0.6075.
    let depth = stuck_depth(1.0, 57);
    assert_eq!(depth.to_bits(), 0.6075f32.to_bits() - 1);
    let (length, roll) = (1.0f32, 57.0f32);
    assert_ne!(
        depth,
        length - (length * 0.25 + length * roll / 100.0 * 0.25),
        "not each step rounded"
    );
    let (stop, _, drawn) = stopped_by(
        2.0,
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
        Struck::Wall { surface: None },
        TARGET,
        150,
    );
    assert_eq!(drawn, 1, "one roll a stop");
    assert!((stop.unwrap().stuck.x - (3.0 + 1.25)).abs() < 1e-6);
}

/// When the arrow's ray meets a shape, the projectile shall immediately stop only on an owned placeable, as that
/// object, or on static geometry, a wall sounding its surface unless marked 0x1000. [World::ClassifyHit 0x00648B70;
/// SweepCollision 0x007E8C10; PlaySurfaceHitSound 0x007E67F0]
#[test]
fn the_arrows_ray_stops_only_on_its_kinds() {
    /// The groups of a placeable's shape and of static geometry.
    const PLACEABLES: u32 = 0x4;
    const STATIC_GEOMETRY: u32 = 0x20;
    // (case, the shape's groups, its owner, what stops the arrow)
    let cases = [
        (
            "a placeable with an owner",
            PLACEABLES,
            Some(7),
            Some(Struck::Object(7)),
        ),
        (
            "static geometry: a wall of its surface",
            STATIC_GEOMETRY,
            None,
            Some(Struck::Wall { surface: Some(3) }),
        ),
        (
            "static geometry with 0x1000: no surface",
            STATIC_GEOMETRY | SILENT_SURFACE,
            None,
            Some(Struck::Wall { surface: None }),
        ),
        ("a placeable with no owner", PLACEABLES, None, None),
        ("both groups, no owner", PLACEABLES | STATIC_GEOMETRY, None, None),
        ("0x1000 alone", SILENT_SURFACE, None, None),
        ("0x1000 alone with an owner", SILENT_SURFACE, Some(7), None),
    ];
    for (case, groups, owner, stop) in cases {
        assert_eq!(struck_by_static_ray(groups, owner, 3), stop, "{case}");
    }
    let (stop, _, _) = stopped_by(
        0.0,
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::new(3.0, 0.0, 0.0),
        Struck::Wall { surface: Some(5) },
        TARGET,
        0,
    );
    let stop = stop.unwrap();
    assert_eq!(
        (stop.surface, stop.point, stop.object),
        (Some(5), Vec3::new(3.0, 0.0, 0.0), None),
        "the surface rides the stop"
    );
}

/// When a miss's scatter has turned a projectile, its launch shall immediately take the velocity along the way to the
/// miss's aim at the initial speed, a ballistic row's and a held arrow's too. [ScatterMissAim 0x007E76D0:
/// SetModelRotation 0x007E79BC; Launch 0x007E822A]
#[test]
fn a_misss_launch_leaves_along_the_scatters_way() {
    let (p, a) = (Vec3::new(0.0, 0.0, 1.0), Vec3::new(20.0, 5.0, 1.0));
    // (case, the row, held)
    let cases = [
        ("a straight row", ARROW, Held::Loose),
        ("a ballistic row, off its arc", TRAP, Held::Loose),
        ("a held arrow", ARROW, Held::Held),
    ];
    for (case, flight, held) in cases {
        let mut random = Randoms::default();
        let mut arrow = match held {
            Held::Loose => Flying::new(p),
            Held::Held => Flying::new(p).held_in(hold_turn()),
        };
        let aim = scatter_miss_aim(&mut random, &mut arrow, Some(&flight), a);
        let way = (aim - p).normalized();
        let turn = arrow.rotation().expect("turned by the scatter");
        assert_near(turn.y_axis(), way, 4.0);
        assert_ne!(turn, hold_turn(), "{case}");
        assert_eq!(step(&mut arrow, &flight, 0.1, aim), (None, false), "{case}");
        assert_eq!(arrow.at, p, "{case}");
        assert_near(arrow.velocity, way * flight.initial, 4.0 * flight.initial);
        assert!((aim.distance(p) - LONGEST_FLIGHT).abs() < 1.0, "{case}: 1000 m out");
    }
}

/// If a miss's arrow not held has a ballistic arc that cannot reach the usual aim, then the projectile shall be lost at
/// its launch, its two draws made all the same; a held one solves no arc. [ScatterMissAim 0x007E76D0; GetLaunchRotation
/// 0x007E7F20 into MarkForRemoval 0x007E6850]
#[test]
fn a_misss_arc_is_tested_toward_the_usual_aim() {
    // (case, held, the usual aim, lost)
    let cases = [
        ("loose, out of reach", Held::Loose, Vec3::new(80.0, 0.0, 0.0), true),
        (
            "loose, in reach although its aim is 1000 m out",
            Held::Loose,
            Vec3::new(20.0, 0.0, 0.0),
            false,
        ),
        ("held, out of reach", Held::Held, Vec3::new(80.0, 0.0, 0.0), false),
    ];
    for (case, held, a, lost) in cases {
        let mut random = Randoms::default();
        let mut arrow = match held {
            Held::Loose => Flying::new(Vec3::ZERO),
            Held::Held => Flying::new(Vec3::ZERO).held_in(hold_turn()),
        };
        let aim = scatter_miss_aim(&mut random, &mut arrow, Some(&TRAP), a);
        assert_eq!(arrow.lost(), lost, "{case}");
        let mut by_hand = Randoms::default();
        by_hand.crt_rand();
        by_hand.crt_rand();
        assert_eq!(random.crt_rand(), by_hand.crt_rand(), "{case}: two draws");
        let ended = arrow.update(&TRAP, 0.1, aim, 0.0, SHOOTER, TARGET, &mut || 0, &mut |_, _, _| None);
        assert_eq!(ended, (None, lost), "{case}");
        assert_eq!(arrow.speed() > 0.0, !lost, "{case}");
    }
}

/// The answer a launch angle's case asks for.
#[derive(Clone, Copy, Debug)]
enum Angle {
    /// These degrees, to 1e-3.
    Near(f64),
    /// Exactly 0, with no removal.
    Zero,
    /// No arc: the projectile marked for removal.
    NoArc,
    /// Not a number.
    Nan,
}

/// When a ballistic launch solves its arc, the launch angle shall immediately be the low root's degrees, the high
/// root's when wide, 0 within 1e-6 m across, none for a discriminant not above 0. [ComputeLaunchAngle 0x007E7CF0:
/// 0x007E7D9A, 0x007E7E0C, 0x007E7E9F, JNP 0x007E7EC1, FMUL 0x007E7EAB]
#[test]
fn the_launch_angle_is_the_arcs_root_in_degrees() {
    /// `ComputeLaunchAngle`'s gravity, its degrees factor (0x00B23A80, 0x00AF0E50) and its least distance (0x00B23A64).
    const G: f64 = 9.810_000_419_616_7;
    const DEGREES: f64 = 57.29582595825195;
    const LEAST: f32 = 1e-6;
    let low = 0.5 * (2.0 * G * 30.0 / 900.0).asin();
    let high = std::f64::consts::FRAC_PI_2 - low;
    // (case, speed, mass, across, height, wide, the angle)
    let cases = [
        (
            "the low arc, in the exe's degrees",
            30.0,
            2.0,
            30.0,
            0.0,
            false,
            Angle::Near(low * DEGREES),
        ),
        (
            "the high arc when wide",
            30.0,
            2.0,
            30.0,
            0.0,
            true,
            Angle::Near(high * DEGREES),
        ),
        ("at 1e-6 m across: 0", 30.0, 2.0, LEAST, 500.0, false, Angle::Zero),
        ("at none across, wide: 0", 30.0, 2.0, 0.0, 500.0, true, Angle::Zero),
        (
            "a distance not a number: 0",
            30.0,
            2.0,
            f32::NAN,
            5.0,
            true,
            Angle::Zero,
        ),
        ("50 m: no arc", 30.0, 2.0, 50.0, 0.0, false, Angle::NoArc),
        ("50 m wide: no arc", 30.0, 2.0, 50.0, 0.0, true, Angle::NoArc),
        ("an aim too high: no arc", 30.0, 2.0, 10.0, 60.0, false, Angle::NoArc),
        (
            "an infinite speed: no number, no arc",
            f32::INFINITY,
            2.0,
            10.0,
            5.0,
            false,
            Angle::NoArc,
        ),
        ("no mass: the minus root's 0/0", 30.0, 0.0, 10.0, 0.0, false, Angle::Nan),
        (
            "no mass, wide: the minus root's 0/0 all the same",
            30.0,
            0.0,
            10.0,
            0.0,
            true,
            Angle::Nan,
        ),
        ("no mass, an aim above", 30.0, 0.0, 10.0, 5.0, false, Angle::Nan),
        ("no mass, an aim below", 30.0, 0.0, 10.0, -5.0, false, Angle::Nan),
        (
            "a square past a float's range kept wide",
            1e20,
            2.0,
            10.0,
            0.0,
            false,
            Angle::Near(90.0),
        ),
        ("the same, wide", 1e20, 2.0, 10.0, 0.0, true, Angle::Near(90.0)),
        (
            "g x under a float's range kept wide: the flat arc",
            30.0,
            1e-41,
            2e-6,
            0.0,
            false,
            Angle::Zero,
        ),
        (
            "the same, wide: the quarter turn",
            30.0,
            1e-41,
            2e-6,
            0.0,
            true,
            Angle::Near(90.0),
        ),
    ];
    for (case, speed, mass, x, y, wide, want) in cases {
        let got = launch_angle(speed, mass, x, y, wide);
        match want {
            Angle::Near(degrees) => {
                let got = f64::from(got.expect(case));
                assert!((got - degrees).abs() < 1e-3, "{case}: {got} {degrees}");
            }
            Angle::Zero => assert_eq!(got, Some(0.0), "{case}"),
            Angle::NoArc => assert_eq!(got, None, "{case}"),
            Angle::Nan => assert!(got.is_some_and(f32::is_nan), "{case}: {got:?}"),
        }
    }
    assert!(
        launch_angle(30.0, 2.0, LEAST * 2.0, 5.0, false).unwrap() > 0.0,
        "past 1e-6 m an arc is solved"
    );
    for rise in [0.0, 5.0, -5.0] {
        let low = launch_angle(30.0, 2.0, 30.0, rise, false).unwrap();
        let high = launch_angle(30.0, 2.0, 30.0, rise, true).unwrap();
        assert!(low < 45.0 && high > 45.0 && low < high, "rise {rise}: {low} {high}");
    }
    let level = launch_angle(30.0, 2.0, 20.0, 0.0, false).unwrap();
    assert!(
        launch_angle(30.0, 2.0, 20.0, 5.0, false).unwrap() > level,
        "a higher aim is a steeper low arc"
    );
}
