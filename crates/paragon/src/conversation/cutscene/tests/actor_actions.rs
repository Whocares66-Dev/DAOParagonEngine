use crate::conversation::cutscene::tests_support::{
    acting, blank_kind, cut_of, jump_to_camera, jump_to_place, play, stage_camera, stage_place, timed, wielded_world,
};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use bevy::prelude::*;
use paragon_core::conversation::cutscene::step;
use paragon_formats::cutscene::Actor;
use paragon_formats::stage::{Camera, Stage};

use super::super::*;
use paragon_core::math::Quat as CoreQuat;

/// `ActionDrawWeapon::AttachSlot` (0x007CFDB0) is handed the appearance slot (MOVZX EDX, BL at 0x007CFE56), not a
/// hand: slot 3's weapon follows the main hand's ask and slot 4's the off hand's.
#[test]
fn action_draw_weapon_attach_slot_0x007cfdb0_takes_the_ask_of_the_weapons_slot() {
    let (_, main) = wielded_world(crate::world::level::MAIN_HAND_SLOT, true);
    let (_, off) = wielded_world(4, true);
    for ask in [(true, false), (false, true), (true, true), (false, false)] {
        assert_eq!(main.of_hands(ask), ask.0, "{ask:?}");
        assert_eq!(off.of_hands(ask), ask.1, "{ask:?}");
    }
}

/// `step::jump_to_place_pose` over the shim's stage file and the app's vectors, for the tests of a jump with a
/// file.
fn jump_to_place_pose(
    file: Option<&Stage>,
    tag: &str,
    look_at: &str,
    s: Vec3,
    q: Quat,
    snap: impl Fn(Vec3) -> Vec3,
) -> (Vec3, Quat) {
    let place = |tag: &str| {
        let p = file?.place(tag)?;
        Some((
            paragon_core::math::Vec3::from_array(p.position),
            CoreQuat::from_array(p.orientation),
        ))
    };
    let (at, turn) = step::jump_to_place_pose(file.is_some(), place, tag, look_at, s.core(), q.core(), |p| {
        snap(p.glam()).core()
    });
    (at.glam(), turn.glam())
}

/// `ActionDrawWeapon::Update` (0x007D1210): the main-hand slot's weapon follows the first ask and the off hand's
/// the second (PUSH 0x3 at 0x007D1225, PUSH 0x4 at 0x007D1239), whatever hand its drawn node is in: a bow in slot 3
/// hangs from the left hand's node and is drawn with the main hand.
#[test]
fn action_draw_weapon_update_0x007d1210_asks_by_appearance_slot() {
    use crate::world::level::{MAIN_HAND_SLOT, Wielded};
    /// Fixture: the off hand's appearance slot, the second AttachSlot's (PUSH 0x4).
    const OFF_HAND_SLOT: i32 = 4;
    /// Fixture: a cut that draws the main hand only.
    const MAIN_ONLY: (bool, bool) = (true, false);
    let mut world = World::new();
    let node = world.spawn_empty().id();
    let held = |slot| Wielded {
        holder: node,
        slot,
        sheathed: (node, Transform::IDENTITY),
        drawn: None,
    };
    assert!(held(MAIN_HAND_SLOT).of_hands(MAIN_ONLY));
    assert!(!held(OFF_HAND_SLOT).of_hands(MAIN_ONLY));
}

/// `ActionJumpToPlace::Update` (0x007DC720): a look-at place's yaw comes from the stage-local offset (0x007DC7E6)
/// and is turned by the stage like the place's own orientation; a missing place stands at the stage's origin,
/// snapped (the jump at 0x007DC78A); with no stage file the constructor's origin and identity stand, the
/// orientation still turned.
#[test]
fn action_jump_to_place_0x007dc720_poses_from_the_stage() {
    /// Fixture: the place's stage-local position.
    const PLACE: [f32; 3] = [1.0, 0.0, 0.0];
    /// Fixture: the look-at place, straight ahead of the place along stage +y.
    const LOOK: [f32; 3] = [1.0, 2.0, 0.0];
    /// Fixture: the stage's position.
    const STAGE_AT: Vec3 = Vec3::new(10.0, 20.0, 0.0);
    /// Fixture: the stage's heading about z, in radians.
    const STAGE_YAW: f32 = 0.5;
    /// Fixture: the float error allowed in a comparison.
    const SLACK: f32 = 1e-5;
    let file = Stage {
        places: vec![stage_place("spot", PLACE, ""), stage_place("look", LOOK, "")],
        cameras: vec![],
    };
    let q = Quat::from_rotation_z(STAGE_YAW);
    let no_snap = |p: Vec3| p;
    let (at, turn) = jump_to_place_pose(Some(&file), "spot", "look", STAGE_AT, q, no_snap);
    assert!(at.abs_diff_eq(STAGE_AT + q * Vec3::from_array(PLACE), SLACK));
    // Ahead along stage +y is a yaw of 0 (ToAngle's atan2(-x, y)), so the actor faces the stage's own heading.
    assert!(turn.abs_diff_eq(q, SLACK));
    let (missing, missing_turn) = jump_to_place_pose(Some(&file), "nowhere", "", STAGE_AT, q, no_snap);
    assert_eq!((missing, missing_turn), (STAGE_AT, q));
    assert_eq!(
        jump_to_place_pose(None, "spot", "look", STAGE_AT, q, no_snap),
        (Vec3::ZERO, q)
    );
}

#[test]
fn a_stage_jump_that_has_stopped_leaves_its_actor_to_its_tracks() {
    // bhm400_irving line 191: a JumpToCamera for the first second, then the camera actor's own tracks (here the
    // base, the origin) for the rest of the line, as the game shows it. 122059's Irving: a JumpToPlace until 3.15
    // s, then his MoveSpline walks him (the place the stage file's `irving1`, as `ActionJumpToPlace::Update`
    // 0x007DC720 finds it).
    /// Fixture: where the stage's camera and place stand.
    const AT: [f32; 3] = [5.0, 0.0, 0.0];
    let camera = Stage {
        places: vec![],
        cameras: vec![Camera {
            position: AT,
            fov: 45.0,
            ..stage_camera("cam")
        }],
    };
    let place = Stage {
        places: vec![stage_place("irving1", AT, "")],
        cameras: vec![],
    };
    // The place's jump has its FinalPos there too, as Irving's has.
    for (jump, file, final_position) in [
        (jump_to_camera("cam"), camera, [0.0; 3]),
        (jump_to_place("irving1"), place, AT),
    ] {
        let actor = Actor {
            id: 1,
            final_position,
            ..acting(vec![timed(blank_kind(POSITION), 0.0, 9999.0), timed(jump, 0.0, 1.0)])
        };
        let mut playing = play(cut_of(0.0, vec![actor]));
        playing.stage_file = Some(file);
        playing.run_to(0.5);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::from_array(AT)));
        playing.run_to(2.0);
        assert_eq!(playing.actors[0].position.glam(), Some(Vec3::ZERO));
    }
}
