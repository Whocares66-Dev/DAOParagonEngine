//! How fast a mover goes: the speed easing toward the speed asked (`UpdateSpeed` 0x00A635D0), the step it makes of
//! the update's whole milliseconds (`StepLength` 0x00A63100, `CCCreature::UpdateMovement` 0x006BB890), and the slope's
//! cut of a run (`SlopeFactor` 0x00A63450).

use super::*;
use crate::ai::movement::transition::Kind;
use crate::ai::movement::{
    ACCELERATION, SLOPE_CUT, controller_ms, ms_seconds, root_step_ms, slope_factor, step_length, update_speed,
};

/// A slope of 30 degrees climbing north, and level ground.
const UP_30: Vec3 = Vec3::new(0.0, -0.5, 0.866_025_4);
const LEVEL: Vec3 = Vec3::new(0.0, 0.0, 1.0);
const NORTH: Vec3 = Vec3::new(0.0, 1.0, 0.0);

/// One 16 ms update's change of speed at the acceleration, metres a second.
fn eased() -> f32 {
    ms_seconds(16) * ACCELERATION
}

/// Whenever the movement controller's speed is not the speed asked, it shall move it toward it by 8 m/s² of the
/// update's whole milliseconds without passing it. [UpdateSpeed 0x00A635D0: 0x00A635D1, 0x00A63602,
/// 0x00A63613..0x00A6362E, 0x00A63669..0x00A636A4]
#[test]
fn the_speed_eases_toward_the_speed_asked_by_the_acceleration() {
    struct Case {
        name: &'static str,
        speed: f32,
        asked: f32,
        ms: i32,
        start_clip: bool,
        alignment: f32,
        after: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a start clip takes a higher speed at once", speed: 0.0, asked: 3.5, ms: 16, start_clip: true, alignment: 1.0, after: 3.5 },
        Case { name: "a start clip takes a lower speed at once", speed: 3.5, asked: 1.5, ms: 16, start_clip: true, alignment: 1.0, after: 1.5 },
        Case { name: "a start clip, reversed, lower", speed: 3.5, asked: 1.5, ms: 16, start_clip: true, alignment: -1.0, after: 1.5 },
        Case { name: "a start clip, reversed, higher", speed: 1.0, asked: 3.5, ms: 16, start_clip: true, alignment: -1.0, after: 3.5 },
        Case { name: "climbs by the acceleration", speed: 1.0, asked: 3.5, ms: 16, start_clip: false, alignment: 1.0, after: 1.0 + eased() },
        Case { name: "climbs from standing", speed: 0.0, asked: 3.5, ms: 16, start_clip: false, alignment: 1.0, after: eased() },
        Case { name: "a climb past lands on it", speed: 3.4, asked: 3.5, ms: 100, start_clip: false, alignment: 1.0, after: 3.5 },
        Case { name: "comes down by the acceleration", speed: 3.5, asked: 1.5, ms: 16, start_clip: false, alignment: 1.0, after: 3.5 - eased() },
        Case { name: "a fall past lands on it", speed: 1.6, asked: 1.5, ms: 100, start_clip: false, alignment: 1.0, after: 1.5 },
        Case { name: "at the speed asked stays", speed: 3.5, asked: 3.5, ms: 16, start_clip: false, alignment: 1.0, after: 3.5 },
        Case { name: "reversed takes a lower speed at once", speed: 3.5, asked: 1.5, ms: 16, start_clip: false, alignment: -0.5, after: 1.5 },
        Case { name: "reversed at the speed asked stays", speed: 3.5, asked: 3.5, ms: 16, start_clip: false, alignment: -1.0, after: 3.5 },
        Case { name: "an alignment of 0 is not reversed", speed: 3.5, asked: 1.5, ms: 16, start_clip: false, alignment: 0.0, after: 3.5 - eased() },
        Case { name: "reversed climbs by the acceleration", speed: 1.0, asked: 3.5, ms: 16, start_clip: false, alignment: -1.0, after: 1.0 + eased() },
        Case { name: "no milliseconds, no change up", speed: 2.0, asked: 3.5, ms: 0, start_clip: false, alignment: 1.0, after: 2.0 },
        Case { name: "no milliseconds, no change down", speed: 2.0, asked: 1.5, ms: 0, start_clip: false, alignment: 1.0, after: 2.0 },
        Case { name: "twice the milliseconds, twice the change", speed: 0.0, asked: 10.0, ms: 32, start_clip: false, alignment: 1.0, after: 2.0 * eased() },
    ];
    for case in cases {
        assert_eq!(
            update_speed(case.speed, case.asked, case.ms, case.start_clip, case.alignment),
            case.after,
            "{}",
            case.name
        );
    }
}

/// When the movement controller's update steps a walker with a way, the movement controller shall immediately write the
/// speed asked as its target and ease toward it. [Update 0x00A644E0: 0x00A64553, 0x00A64565..0x00A64567; UpdateSpeed
/// 0x00A635D0: 0x00A635F3]
#[test]
fn the_speed_steps_only_while_moving_with_a_way() {
    let mut c = walker_in(1);
    c.speed = 1.0;
    c.step_speed(false, 4.0, 33, false);
    assert_eq!(look(&c).speed, 1.0, "no way: kept");
    c.step_speed(true, 4.0, 33, false);
    assert_eq!(
        (look(&c).target_speed, look(&c).speed),
        (4.0, update_speed(1.0, 4.0, 33, false, 0.0))
    );
    hold_transition(&mut c, Kind::Start);
    c.step_speed(true, 2.5, 33, true);
    assert_eq!(
        (look(&c).target_speed, look(&c).speed),
        (2.5, 2.5),
        "a start clip takes it at once"
    );
    for state in [3, 4] {
        for way in [false, true] {
            let mut c = walker_in(state);
            c.speed = 3.0;
            c.target_speed = 0.0;
            c.step_speed(way, 4.0, 33, false);
            assert_eq!(
                (look(&c).speed, look(&c).target_speed),
                (0.0, 0.0),
                "state {state}, way {way}"
            );
        }
    }
}

/// The movement controller shall make an update's step the speed times its whole milliseconds times the double at
/// 0x00AE7118, the float 0.001 widened, rounded to a float once, signed and unclamped. [StepLength 0x00A63100: 0x00A6310A]
#[test]
fn the_step_is_the_speed_times_the_whole_milliseconds() {
    struct Case {
        name: &'static str,
        speed: f32,
        ms: i32,
        step: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a run's 16 ms", speed: 3.5, ms: 16, step: 0.056 },
        Case { name: "a second at 1.875", speed: 1.875, ms: 1000, step: 1.875_000_1 },
        Case { name: "50 ms at 2", speed: 2.0, ms: 50, step: 0.1 },
        Case { name: "one millisecond", speed: 1.0, ms: 1, step: 0.001 },
        Case { name: "no milliseconds", speed: 3.5, ms: 0, step: 0.0 },
        Case { name: "negative milliseconds step back", speed: 2.0, ms: -50, step: -0.1 },
        Case { name: "a negative speed steps back", speed: -2.0, ms: 50, step: -0.1 },
        Case { name: "no clamp", speed: 1000.0, ms: 1000, step: 1_000.000_06 },
        Case { name: "no speed", speed: 0.0, ms: 1000, step: 0.0 },
    ];
    for case in cases {
        assert_eq!(step_length(case.speed, case.ms), case.step, "{}", case.name);
    }
}

/// When a creature's movement is updated, the creature's movement shall give the controller the frame's seconds as
/// whole milliseconds, the product with 1000 truncated, the remainder not kept. [UpdateMovement 0x006BB890:
/// 0x006BB8B0..0x006BB8B9, the double at 0x00AEBC00; RootMotion::Update 0x00A65ED0]
#[test]
fn the_frame_time_is_whole_milliseconds_truncated() {
    struct Case {
        name: &'static str,
        seconds: f32,
        ms: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a 60 Hz frame", seconds: 1.0 / 60.0, ms: 16 },
        Case { name: "a 144 Hz frame", seconds: 1.0 / 144.0, ms: 6 },
        Case { name: "under a millisecond", seconds: 0.0009, ms: 0 },
        Case { name: "no time", seconds: 0.0, ms: 0 },
        Case { name: "16.9 ms", seconds: 0.0169, ms: 16 },
        Case { name: "999.9 ms", seconds: 0.999_9, ms: 999 },
    ];
    for case in cases {
        assert_eq!(controller_ms(case.seconds), case.ms, "{}", case.name);
    }
    let mut bits = 0u32;
    while f32::from_bits(bits) < 0.25 {
        let s = f32::from_bits(bits);
        assert_eq!(controller_ms(s), (f64::from(s) * 1000.0).trunc() as i32, "{s:e}");
        bits += 61;
    }
    assert!((ms_seconds(16) - 0.016).abs() < 1e-7);
    assert_eq!(
        (root_step_ms(16, 1.0), root_step_ms(16, 0.5), root_step_ms(1, 0.9)),
        (16, 8, 0)
    );
}

/// Whenever a run out of combat climbs, the movement controller shall cut its step and the speed shown to the animation
/// by `max(0, 1 − 0.65 × d)`. [SlopeFactor 0x00A63450: 0x00A63459, 0x00A6345F, 0x00A6346C, 0x00A63476..0x00A63492,
/// 0x00A634B4..0x00A634E5; PushAnimInput 0x00A63520]
#[test]
fn a_run_uphill_is_cut_by_the_slope() {
    struct Case {
        name: &'static str,
        state: u8,
        combat: bool,
        normal: Vec3,
        heading: Vec3,
        factor: f32,
    }
    let up_30 = 1.0 - (0.5 * SLOPE_CUT) as f32;
    let wall = Vec3::new(0.0, -1.0, 0.0);
    #[rustfmt::skip]
    let cases = [
        Case { name: "a run up 30 degrees", state: 2, combat: false, normal: UP_30, heading: NORTH, factor: up_30 },
        Case { name: "a heading twice as long cuts twice", state: 2, combat: false, normal: UP_30, heading: Vec3::new(0.0, 2.0, 0.0), factor: 1.0 - 0.65 },
        Case { name: "straight into a wall, unit heading", state: 2, combat: false, normal: wall, heading: NORTH, factor: 1.0 - 0.65 },
        Case { name: "d of one or more stops the step", state: 2, combat: false, normal: wall, heading: Vec3::new(0.0, 2.0, 0.0), factor: 0.0 },
        Case { name: "level ground", state: 2, combat: false, normal: LEVEL, heading: NORTH, factor: 1.0 },
        Case { name: "downhill", state: 2, combat: false, normal: UP_30, heading: Vec3::new(0.0, -1.0, 0.0), factor: 1.0 },
        Case { name: "across", state: 2, combat: false, normal: UP_30, heading: Vec3::new(1.0, 0.0, 0.0), factor: 1.0 },
        Case { name: "a NaN heading", state: 2, combat: false, normal: UP_30, heading: Vec3::new(f32::NAN, 1.0, 0.0), factor: 1.0 },
        Case { name: "the combat flag", state: 2, combat: true, normal: UP_30, heading: NORTH, factor: 1.0 },
        Case { name: "a walk", state: 1, combat: false, normal: UP_30, heading: NORTH, factor: 1.0 },
        Case { name: "idle", state: 0, combat: false, normal: UP_30, heading: NORTH, factor: 1.0 },
        Case { name: "stopping", state: 3, combat: false, normal: UP_30, heading: NORTH, factor: 1.0 },
        Case { name: "turning", state: 4, combat: false, normal: UP_30, heading: NORTH, factor: 1.0 },
    ];
    for case in cases {
        let mut c = walker_in(case.state);
        c.speed = 4.0;
        c.slope = Some(0.5);
        assert_eq!(
            c.slope_factor(2.0, case.normal, case.heading, case.combat),
            2.0 * case.factor,
            "{}",
            case.name
        );
        assert_eq!(
            c.slope,
            Some(case.factor),
            "{}: the factor kept, set at each call",
            case.name
        );
    }
    assert_eq!(slope_factor(wall, NORTH), 1.0 - 0.65);
    let mut c = walker_in(2);
    c.speed = 4.0;
    c.slope_factor(0.5, UP_30, NORTH, false);
    assert_eq!(
        c.push_anim_input(true, 0.0, false).unwrap().speed,
        4.0 * up_30,
        "the speed shown to the animation"
    );
}

/// The appearance row the speed tests' creature has.
const SPEED_ROW: i32 = 7;

/// A creature of appearance [`SPEED_ROW`] on a world of its own.
fn speed_creature() -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = SPEED_ROW;
    (w, c)
}

/// apr_base's four speeds of [`SPEED_ROW`], each its own.
const FOUR_SPEEDS: crate::test_support::Tables = crate::test_support::Tables {
    floats: &[
        (crate::tables::apr_base::ID, "Game_WalkSpeed", SPEED_ROW, 1.5),
        (crate::tables::apr_base::ID, "Game_RunSpeed", SPEED_ROW, 6.0),
        (crate::tables::apr_base::ID, "Game_CbtSpeed", SPEED_ROW, 4.0),
        (crate::tables::apr_base::ID, "Game_CbtStrFSpeed", SPEED_ROW, 2.5),
    ],
    ..crate::test_support::Tables::NONE
};

/// When the movement controller asks the speed it wants while walking or running, it shall immediately take its
/// appearance's apr_base cell of the column its flags choose: with the combat flag clear `Game_WalkSpeed` walking and
/// `Game_RunSpeed` running, a move target or none; with it set `Game_CbtStrFSpeed` with a move target and
/// `Game_CbtSpeed` without, walking or running. [GetSpeed 0x00A63120: 0x00A6312E, 0x00A6313D..0x00A6314C,
/// 0x00A63153..0x00A6315F, 0x00A6318A (`CRules::GetFloat` 0x00A2CC80 of table 2, the row +0xEC); SetCombatSpeed
/// 0x00A631D0]
#[test]
fn the_speed_wanted_is_the_appearances_column_of_the_controllers_flags() {
    struct Case {
        name: &'static str,
        running: bool,
        combat: bool,
        move_target: Option<u32>,
        wanted: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "walking out of combat: Game_WalkSpeed", running: false, combat: false, move_target: None, wanted: 1.5 },
        Case { name: "running out of combat: Game_RunSpeed", running: true, combat: false, move_target: None, wanted: 6.0 },
        Case { name: "a move target out of combat, walking", running: false, combat: false, move_target: Some(MOVE_TARGET), wanted: 1.5 },
        Case { name: "a move target out of combat, running", running: true, combat: false, move_target: Some(MOVE_TARGET), wanted: 6.0 },
        Case { name: "walking in combat: Game_CbtSpeed", running: false, combat: true, move_target: None, wanted: 4.0 },
        Case { name: "running in combat: Game_CbtSpeed", running: true, combat: true, move_target: None, wanted: 4.0 },
        Case { name: "walking in combat with a move target: Game_CbtStrFSpeed", running: false, combat: true, move_target: Some(MOVE_TARGET), wanted: 2.5 },
        Case { name: "running in combat with a move target: Game_CbtStrFSpeed", running: true, combat: true, move_target: Some(MOVE_TARGET), wanted: 2.5 },
    ];
    let (w, c) = speed_creature();
    for case in cases {
        let mut controller = walker_in(if case.running { 2 } else { 1 });
        controller.move_target = case.move_target;
        let column = controller.speed_column(case.combat);
        assert_eq!(
            crate::ai::movement::get_speed(&w, &FOUR_SPEEDS, c, column),
            case.wanted,
            "{}",
            case.name
        );
    }
}

/// Where the creature's appearance row lacks the cell of the column its flags choose, the movement controller shall
/// immediately want 5 m/s, plus the follow's catch-up and times the movement rate effects' multiplier as a cell's speed
/// is. [GetSpeed 0x00A63120: 0x00A63121..0x00A6312A (the float 5.0 at 0x00AE7308 stored before the read), 0x00A6318A
/// (`CRules::GetFloat` 0x00A2CC80 answers false and writes nothing), 0x00A63195, 0x00A631A4]
#[test]
fn a_speed_whose_cell_is_absent_is_5() {
    /// Another row's speeds, which are not the creature's.
    const OTHER_ROW: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[
            (crate::tables::apr_base::ID, "Game_WalkSpeed", SPEED_ROW + 1, 1.5),
            (crate::tables::apr_base::ID, "Game_RunSpeed", SPEED_ROW + 1, 6.0),
            (crate::tables::apr_base::ID, "Game_CbtSpeed", SPEED_ROW + 1, 4.0),
            (crate::tables::apr_base::ID, "Game_CbtStrFSpeed", SPEED_ROW + 1, 2.5),
        ],
        ..crate::test_support::Tables::NONE
    };
    // (case, running, combat, move target)
    let flags = [
        ("walking", false, false, None),
        ("running", true, false, None),
        ("in combat", false, true, None),
        ("in combat with a move target", false, true, Some(MOVE_TARGET)),
    ];
    let (mut w, c) = speed_creature();
    for (case, running, combat, move_target) in flags {
        let mut controller = walker_in(if running { 2 } else { 1 });
        controller.move_target = move_target;
        let column = controller.speed_column(combat);
        let wanted =
            |w: &World, tables: &dyn crate::world::game::Data| crate::ai::movement::get_speed(w, tables, c, column);
        assert_eq!(wanted(&w, &crate::test_support::Tables::NONE), 5.0, "{case}: no table");
        assert_eq!(wanted(&w, &OTHER_ROW), 5.0, "{case}: only another row's cell");
        w.party_state_mut().catch_up.insert(c, 1.0);
        w.creature_mut(c).unwrap().speed_multiplier = Some(0.5);
        assert_eq!(
            wanted(&w, &OTHER_ROW),
            3.0,
            "{case}: (5 + the catch-up) times the multiplier"
        );
        w.party_state_mut().catch_up.remove(&c);
        w.creature_mut(c).unwrap().speed_multiplier = None;
    }
}
