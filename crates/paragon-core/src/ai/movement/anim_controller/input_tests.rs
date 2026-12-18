use super::*;
use crate::ai::movement::Motion;
use crate::math::Vec3;

/// The tree's weights go to their targets at 4 a second, not at once (`SetNodeWeight` with blend 4.0: `SetLinear`
/// 0x00815130 takes it as units a second), stepped by the frame's delta (`UpdateWeights` 0x00814340).
#[test]
fn the_movement_weights_go_at_four_a_second() {
    /// Fixture: a 60 Hz frame, a step of 1/15 of a unit.
    const FRAME: f32 = 1.0 / 60.0;
    let mut w = MoveTweens::at(MoveWeights {
        run: 1.0,
        straight: 1.0,
        left: 0.0,
        right: 0.0,
    });
    w.set(0.0, Some(0.5), Some((0.5, 0.0)));
    let now = w.update(FRAME);
    assert!((now.run - (1.0 - WEIGHT_RATE * FRAME)).abs() < 1e-6, "{}", now.run);
    assert!((now.straight - (1.0 - WEIGHT_RATE * FRAME)).abs() < 1e-6);
    assert!((now.left - WEIGHT_RATE * FRAME).abs() < 1e-6);
    assert_eq!(now.right, 0.0);
    // A quarter of a second takes a full unit; none passes its target.
    for _ in 0..15 {
        w.set(0.0, Some(0.5), Some((0.5, 0.0)));
        w.update(FRAME);
    }
    let now = w.weights();
    assert_eq!((now.run, now.straight, now.left), (0.0, 0.5, 0.5));
}

/// The tree steps its tweens every frame whether or not the controller set them (`UpdateWeights` 0x00814340 runs
/// from the animation's update, the controller's `SetNodeWeight`s from the creature's): a weight set once goes on
/// to its target on the frames after, and one the controller leaves unset (`runf` on a move not forward, the lean
/// in combat) goes on to the target it last had, not held where it stood.
#[test]
fn the_movement_weights_go_on_between_the_controllers_sets() {
    /// Fixture: a tenth of a second, four tenths of a unit.
    const TENTH: f32 = 0.1;
    let mut w = MoveTweens::at(MoveWeights {
        run: 0.0,
        straight: 1.0,
        left: 0.0,
        right: 0.0,
    });
    w.set(1.0, Some(0.0), Some((1.0, 0.0)));
    w.update(TENTH);
    // The controller sets only the run from here (a move not forward, in combat).
    w.set(1.0, None, None);
    let now = w.update(TENTH);
    assert!(
        (now.straight - 0.2).abs() < 1e-6,
        "runf goes on toward its 0: {}",
        now.straight
    );
    assert!(
        (now.left - 0.8).abs() < 1e-6,
        "the lean goes on toward its 1: {}",
        now.left
    );
    // No set at all (a throttled frame, a stop): the tree's step alone ends the fades.
    let now = w.update(TENTH);
    assert_eq!((now.run, now.straight, now.left), (1.0, 0.0, 1.0));
    // A frame of no time (the game paused) moves nothing.
    w.set(0.0, Some(1.0), Some((0.0, 1.0)));
    assert_eq!(w.update(0.0), w.weights());
    assert_eq!(w.weights().run, 1.0);
}

/// The run group's children can total more than one mid-turn. The walk remains a
/// quarter of the pose, and a lone combat run gets all of its parent's share.
#[test]
fn the_cycles_shares_are_made_of_the_tree_weights() {
    let w = MoveWeights {
        run: 0.75,
        straight: 0.5,
        left: 0.25,
        right: 0.5,
    };
    assert_eq!(MoveShare::Walk { blended: true }.of(w), 0.25);
    assert_eq!(MoveShare::Walk { blended: false }.of(w), 1.0);
    assert_eq!(MoveShare::Run.of(w), 0.30);
    assert_eq!(MoveShare::LeanLeft.of(w), 0.15);
    assert_eq!(MoveShare::LeanRight.of(w), 0.30);
    assert_eq!(
        MoveShare::Run.of(MoveWeights {
            left: 0.0,
            right: 0.0,
            ..w
        }),
        0.75
    );
}

fn move_input(m: Vec3, d: Vec3, f: Vec3, speed: f32, strafing: bool) -> MoveInput {
    MoveInput {
        move_direction: m,
        desired_facing: d,
        facing: f,
        speed,
        strafing,
        ..MoveInput::default()
    }
}

const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

/// 0x00A6A0BD..0x00A6A127: a desired facing off the facing (their dot under 1.0) sets bit 4 for a z of facing x
/// desired above 0, else bit 8; at the facing, or a NaN, neither; whatever the speed.
#[test]
fn the_turn_bits_read_the_side_of_the_desired_facing_whatever_the_speed() {
    for speed in [3.5, 0.0] {
        let left = compute_move_flags(&move_input(UP, Vec3::new(-1.0, 0.0, 0.0), UP, speed, false));
        assert!(left.turn_left && !left.turn_right && left.turning());
        let right = compute_move_flags(&move_input(UP, Vec3::new(1.0, 0.0, 0.0), UP, speed, false));
        assert!(right.turn_right && !right.turn_left);
    }
    // Straight behind: the z is 0, not above it: bit 8.
    let behind = compute_move_flags(&move_input(UP, Vec3::new(0.0, -1.0, 0.0), UP, 1.0, false));
    assert!(behind.turn_right && !behind.turn_left);
    let faced = compute_move_flags(&move_input(UP, UP, UP, 1.0, false));
    assert!(!faced.turning());
    let nan = compute_move_flags(&move_input(UP, Vec3::new(f32::NAN, 0.0, 0.0), UP, 1.0, false));
    assert!(!nan.turning());
}

/// `MovementAnimController::Update` 0x00A6BF00: no flags while the controller stands or stops (0x00A6BF22), even
/// with a speed and a desired facing off the facing; `ComputeMoveFlags`'s while it moves or turns.
#[test]
fn update_0x00a6bf00_gives_no_flags_standing_or_stopping() {
    let input = move_input(UP, Vec3::new(-1.0, 0.0, 0.0), UP, 3.0, false);
    for motion in [Motion::Idle, Motion::Stopping] {
        assert_eq!(anim_move_flags(motion, &input), MoveFlags::NONE, "{motion:?}");
    }
    for motion in [Motion::Moving, Motion::Turning] {
        assert_eq!(
            anim_move_flags(motion, &input),
            compute_move_flags(&input),
            "{motion:?}"
        );
    }
}

/// 0x00A6BF29: bits 1, 2, 0x10 and 0x20 are motion (`UpdateMotion`); the turn bits and the height bit alone are not
/// (`UpdateNoMotion`).
#[test]
fn update_0x00a6bf00_moves_on_the_way_and_strafe_bits_alone() {
    let none = MoveFlags::NONE;
    assert!(!none.moves());
    let mut motions = [none; 4];
    motions[0].forward = true;
    motions[1].backward = true;
    motions[2].strafe_left = true;
    motions[3].strafe_right = true;
    for motion in motions {
        assert!(motion.moves(), "{motion:?}");
    }
    let mut stills = [none; 3];
    stills[0].turn_left = true;
    stills[1].turn_right = true;
    stills[2].height_changed = true;
    for still in stills {
        assert!(!still.moves(), "{still:?}");
    }
}

/// 0x00A6A12E: the strafe's weight is 1 unless the strafe sets it, a call with no speed included.
#[test]
fn the_strafe_weight_is_one_unless_the_strafe_sets_it() {
    assert_eq!(
        compute_move_flags(&move_input(UP, UP, UP, 3.0, false)).strafe_weight,
        1.0
    );
    assert_eq!(
        compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 0.0, true)).strafe_weight,
        1.0
    );
    assert_eq!(
        compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 3.0, true)).strafe_weight,
        0.0
    );
}

/// 0x00A6A131: with no speed above 0 (none, under 0, NaN) only the turn bits are read.
#[test]
fn without_a_speed_only_the_turn_bits_are_set() {
    for speed in [0.0, -1.0, f32::NAN] {
        for strafing in [false, true] {
            let mut input = move_input(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 0.0, 0.0), UP, speed, strafing);
            input.previous_z = 5.0;
            let f = compute_move_flags(&input);
            assert!(f.turn_right, "{speed} {strafing}");
            assert!(!f.forward && !f.backward && !f.strafe_left && !f.strafe_right && !f.height_changed);
            assert_eq!(f.strafe_weight, 1.0);
        }
    }
}

/// 0x00A6A22A..0x00A6A266: without the strafe, bit 1 where the move direction's dot with the desired facing is
/// above 0, else bit 2 (a dot of 0 or a NaN too).
#[test]
fn without_the_strafe_forward_and_backward_are_the_way_against_the_desired_facing() {
    let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, false));
    assert!(ahead.forward && !ahead.backward);
    let across = compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 1.0, false));
    assert!(across.backward && !across.forward, "a dot of 0 is backward");
    let back = compute_move_flags(&move_input(Vec3::new(0.0, -1.0, 0.0), UP, UP, 1.0, false));
    assert!(back.backward);
    let nan = compute_move_flags(&move_input(Vec3::new(f32::NAN, 0.0, 0.0), UP, UP, 1.0, false));
    assert!(nan.backward && !nan.forward);
}

/// 0x00A6A269..0x00A6A294: without the strafe, bit 0x40 where the height moved more than 1e-6 since
/// the last input; exactly that much does not.
#[test]
fn a_height_moved_past_the_tolerance_sets_bit_0x40() {
    let at = |previous_z: f32| {
        let mut input = move_input(UP, UP, UP, 1.0, false);
        input.previous_z = previous_z;
        compute_move_flags(&input).height_changed
    };
    assert!(at(2e-6));
    assert!(at(-0.5));
    assert!(!at(1e-6));
    assert!(!at(0.0));
}

/// ComputeMoveFlags (0x00A6A0B0) assigns a forward or backward leaf
/// outside the sideways band. Vector3::AngleBetween (0x004D4C90) converts
/// the diagonal directions using the game's degrees-per-radian constant.
#[test]
fn strafe_weights_follow_the_ground_direction() {
    for (way, forward, backward, weight) in [
        (UP, true, false, 1.0),
        (Vec3::new(1.0, 1.0, 0.0), true, false, 0.499_999_58),
        (Vec3::X, false, false, 0.0),
        (Vec3::new(1.0, -1.0, 0.0), false, true, 0.500_001_2),
        (-UP, false, true, 1.0),
    ] {
        let flags = compute_move_flags(&move_input(way, UP, UP, 1.0, true));
        assert_eq!(
            (flags.forward, flags.backward, flags.strafe_weight),
            (forward, backward, weight),
            "{way:?}"
        );
    }
}

/// 0x00A6A1D3..0x00A6A21C: strictly between 1 and 179 degrees the side is bit 0x10 for a z of way x facing under 0,
/// else bit 0x20 (a z of 0 or a NaN too); at the ends, past them, or for a NaN angle, none.
#[test]
fn the_strafe_side_is_the_cross_products_sign_inside_the_ends() {
    use crate::ai::strafe::{STRAFE_BACK_FULL, strafe};
    let right = compute_move_flags(&move_input(Vec3::new(1.0, 1.0, 0.0), UP, UP, 1.0, true));
    assert!(right.strafe_right && !right.strafe_left);
    let left = compute_move_flags(&move_input(Vec3::new(-1.0, 1.0, 0.0), UP, UP, 1.0, true));
    assert!(left.strafe_left && !left.strafe_right);
    let back_left = compute_move_flags(&move_input(Vec3::new(-1.0, -1.0, 0.0), UP, UP, 1.0, true));
    assert!(back_left.strafe_left && !back_left.strafe_right && back_left.backward);
    let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, true));
    assert!(!ahead.strafe_left && !ahead.strafe_right);
    let side = |angle: f32, z: f32| {
        let st = strafe(angle, z);
        (st.left, st.right)
    };
    assert_eq!(side(90.0, -0.1), (true, false));
    assert_eq!(side(90.0, 0.0), (false, true));
    assert_eq!(side(90.0, f32::NAN), (false, true));
    assert_eq!(side(1.0, -1.0), (false, false));
    assert_eq!(side(STRAFE_BACK_FULL, 1.0), (false, false));
    assert_eq!(side(179.5, 1.0), (false, false));
    assert_eq!(side(f32::NAN, 1.0), (false, false));
}

/// 0x00A6A146: the strafe reads neither the desired facing for forward and backward nor the height.
#[test]
fn the_strafe_reads_neither_the_desired_facing_nor_the_height() {
    let mut input = move_input(UP, Vec3::new(0.0, -1.0, 0.0), UP, 1.0, true);
    input.previous_z = 3.0;
    let f = compute_move_flags(&input);
    assert!(f.forward && !f.backward && !f.height_changed);
}

/// `Vector3::AngleBetween` (0x004D4C90) takes both vectors over the ground: a move direction with a z strafes by
/// its ground part alone, while the dots of the turn and of the unstrafed way take the z in (0x00A6A0DC,
/// 0x00A6A244).
#[test]
fn the_strafe_angle_is_over_the_ground_and_the_dots_take_the_height_in() {
    let climbing = compute_move_flags(&move_input(Vec3::new(0.0, 1.0, 5.0), UP, UP, 1.0, true));
    assert!(climbing.forward && !climbing.strafe_left && !climbing.strafe_right);
    assert_eq!(climbing.strafe_weight, 1.0);
    // The z products decide the dots: a turn dot brought to 1 by them is no turn, a way dot brought under 0 is
    // backward.
    let level = compute_move_flags(&move_input(
        UP,
        Vec3::new(0.0, 0.5, 1.0),
        Vec3::new(0.0, 0.0, 1.0),
        1.0,
        false,
    ));
    assert!(!level.turning());
    let sinking = compute_move_flags(&move_input(
        Vec3::new(0.0, 1.0, -2.0),
        Vec3::new(0.0, 1.0, 1.0),
        UP,
        1.0,
        false,
    ));
    assert!(sinking.backward && !sinking.forward);
}

/// `UpdateStrafeWeights` (0x00A6B9B0) takes the bits and the weight as they come: straight ahead all on `walkf`, a
/// pure sidestep to the right all on `walkfr`, a backward slant to the left shared by `walkb` and `walkbl`.
#[test]
fn the_strafe_leaves_take_the_flags_and_the_weight() {
    use crate::ai::strafe::weights;
    let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, true));
    assert_eq!(weights(ahead.strafe()), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let side = compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 1.0, true));
    assert_eq!(weights(side.strafe()), [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
    let slant = compute_move_flags(&move_input(Vec3::new(-1.0, -1.0, 0.0), UP, UP, 1.0, true));
    let s = slant.strafe_weight;
    assert_eq!(weights(slant.strafe()), [0.0, 0.0, 0.0, s, 1.0 - s, 0.0]);
}

/// The loops take up where the last event 26 said, once; loops already running are left alone (0x00A69AD0).
#[test]
fn the_loops_restart_at_the_phase_a_clip_left_once() {
    let mut p = LeafPhase::default();
    p.set_from_text(" 15 ");
    assert_eq!(p.restart(true, 1.0, 0.0), None);
    assert_eq!(p.restart(true, 0.0, 0.0), Some(0.5));
    assert_eq!(p.restart(false, 0.0, 0.0), Some(0.0));
}

/// The text is `wcstol` base 0 over 30 (seconds), and a new start zeroes what an earlier clip left.
#[test]
fn the_phase_is_frames_at_30_and_a_start_clears_it() {
    let mut p = LeafPhase::default();
    for (text, secs) in [
        ("34", 34.0 / 30.0),
        ("4", 4.0 / 30.0),
        ("0x1E", 1.0),
        ("012", 10.0 / 30.0),
        ("x", 0.0),
    ] {
        p.set_from_text(text);
        assert_eq!(p.restart(false, 0.0, 0.0), Some(secs as f32), "{text}");
    }
    p.set_from_text("21");
    p.clear();
    assert_eq!(p.restart(false, 0.0, 0.0), Some(0.0));
}
