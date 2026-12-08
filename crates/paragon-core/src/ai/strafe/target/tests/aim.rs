use super::{MOVE_TARGET_POINT, Vec3, aim_point, chest, closed, direction_to_target, fight, spaces};

fn near(a: Vec3, b: Vec3) -> bool {
    (a - b).length() < 1e-6
}

/// `DirectionToTarget` (0x00A63770) aims at the target's strike point (slot 29, 0x00A637BC): a creature's nearest
/// usable ring's centre, not its position. Ring 0 keeps 0.6 of its row's `MeleeRingOffset` (`CreateMeleeRings`
/// 0x006AC39E), so an offset of 0.5 puts the centre 0.3 m before the target along its facing, here toward the hero.
/// The aim only reads: the target and the creature are where they were, and asking again answers the same.
#[test]
fn the_direction_aims_at_the_rings_centre_0x00a637bc() {
    let data = spaces(Some(0.5));
    let (mut w, hero, foe) = fight(Vec3::new(4.0, 3.0, 0.0));
    w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&data);
    crate::game::combat::melee_ring::create_melee_rings(f.game.world, f.game.tables(), foe);
    let from = Vec3::new(0.7, 0.0, 0.0);
    let aim = aim_point(f.game.world, foe, from);
    assert!(near(aim, Vec3::new(3.7, 3.0, 0.0)), "{aim:?}");
    assert_eq!(aim_point(f.game.world, foe, from), aim);
    let half = 0.5_f32.sqrt();
    assert!(near(direction_to_target(from, aim), Vec3::new(half, half, 0.0)));
    drop(f);
    assert_eq!(w.place(foe).unwrap().position, Vec3::new(4.0, 3.0, 0.0));
    assert_eq!(w.place(foe).unwrap().orientation, Vec3::new(-1.0, 0.0, 0.0));
    assert_eq!(w.place(hero).unwrap().position, Vec3::ZERO);
    assert_eq!(w.creature_data(hero).combat.attack_target(), Some(foe));
}

/// A creature with no usable ring (a disabled arc of a whole turn, 0x007CC2B0) is aimed at its position
/// (`GetStrikePoint` 0x006A4EA0), whatever its ring offset.
#[test]
fn a_target_with_no_usable_ring_is_aimed_at_its_position_0x006a4ea0() {
    let data = closed(0.5);
    let (mut w, _, foe) = fight(Vec3::new(4.0, 0.0, 0.0));
    w.place_mut(foe).unwrap().orientation = Vec3::new(-1.0, 0.0, 0.0);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&data);
    assert_eq!(aim_point(f.game.world, foe, Vec3::ZERO), Vec3::new(4.0, 0.0, 0.0));
}

/// Slot 29 is the target's own class's (0x00A637B1..0x00A637BC): a placeable has no ring, so it is aimed at where
/// it stands (`CCPlaceable::GetStrikePoint` 0x0074D580, no crust hook node), whatever its appearance row's ring
/// offset.
#[test]
fn a_placeable_target_is_aimed_at_by_its_own_slot_29_0x00a637bc() {
    let data = spaces(Some(0.4));
    let (mut w, hero, _) = fight(Vec3::new(1.0, 0.0, 0.0));
    let chest = chest(&mut w, hero, Vec3::new(0.0, 4.0, 0.0));
    w.place_mut(chest).unwrap().orientation = Vec3::new(0.0, -1.0, 0.0);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&data);
    let aim = aim_point(f.game.world, chest, Vec3::ZERO);
    assert_eq!(aim, Vec3::new(0.0, 4.0, 0.0));
    assert_eq!(direction_to_target(Vec3::ZERO, aim), Vec3::new(0.0, 1.0, 0.0));
}

/// A move target whose object is gone (the input's +0x38 null, 0x00A637A6) is aimed at the controller's own point
/// ([`MOVE_TARGET_POINT`], +0xC0, zeroed by `SetMoveTarget`): the creature faces the world's origin.
#[test]
fn a_gone_move_target_aims_at_the_controllers_point_0x00a637a6() {
    let (mut w, _, foe) = fight(Vec3::new(4.0, 0.0, 0.0));
    let f = crate::scripting::delivery::functions(&mut w);
    let from = Vec3::new(3.0, 4.0, 0.0);
    let aim = aim_point(f.game.world, foe + 1000, from);
    assert_eq!(aim, MOVE_TARGET_POINT);
    assert!(near(direction_to_target(from, aim), Vec3::new(-0.6, -0.8, 0.0)));
}

/// GOG objdump 0x00A637D1..E2 normalizes the full 3D aim delta; 0x00A63B55 calls
/// DirectionToTarget in place of desired facing. 0x00A63B95 skips idle, and the turn
/// uses the frame's milliseconds (0x00A63C1D), clamping yaw to the remaining angle.
#[test]
fn steering_faces_the_strafe_target_and_clamps_the_turn_without_overshoot() {
    use crate::ai::movement::Motion;
    use crate::ai::movement::movement_controller::MovementController;
    let aim = direction_to_target(Vec3::new(2.0, 3.0, 4.0), Vec3::new(2.0, 6.0, 8.0));
    assert!(near(aim, Vec3::new(0.0, 0.6, 0.8)));
    assert_eq!(direction_to_target(Vec3::ZERO, Vec3::ZERO), Vec3::new(1.0, 0.0, 0.0));
    let mut controller = MovementController::<()> {
        motion: Motion::Moving,
        driven: true,
        orientation: Vec3::new(1.0, 0.0, 0.0),
        desired_facing: Vec3::new(-1.0, 0.0, 0.0),
        ..Default::default()
    };
    assert!(near(
        controller.frame_turn(Some(aim), 0).unwrap(),
        controller.orientation
    ));
    let step = controller.frame_turn(Some(aim), 10).unwrap();
    assert!(step.x > 0.0 && step.y > 0.0, "{step:?}");
    assert!(near(
        controller.frame_turn(Some(aim), 1000).unwrap(),
        Vec3::new(0.0, 1.0, 0.0)
    ));
    assert_eq!(
        controller.orientation,
        Vec3::new(1.0, 0.0, 0.0),
        "the frame owns the new facing"
    );
    controller.motion = Motion::Idle;
    assert_eq!(controller.frame_turn(Some(aim), 1000), None);
}
