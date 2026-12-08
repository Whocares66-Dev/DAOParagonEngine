use super::*;
use crate::fixture::Stage;

/// Fixture: a frame's seconds under the rig's substep, so one update is one substep.
const SHORT: f32 = 0.01;

/// A rig as made (at the origin, looking along +y, its right +x, 60 degrees) with no orbit record, whose eased
/// zoom, on the setting's -1 to 1, is `z` (`SetZoom` 0x006C2BF0 writes it at once where there is no orbit).
fn rig_zoomed(z: f32) -> CameraRig {
    let mut rig = CameraRig::default();
    rig.set_zoom((z + 1.0) / 2.0);
    rig
}

/// `UpdateCollisionMode` (0x0076F0B0) by the rig's eased zoom on the setting's scale, not by the setting or the
/// view flag: off -1, mode 1 from 0.5 up (0x0076F0F3) and mode 2 under it; at -1 (0x0076F0C9), mode 0 in a level of
/// rooms and mode 3 outside one. The level's kind counts only at -1.
#[test]
fn update_collision_mode_0x0076f0b0_is_by_the_eased_zoom_and_the_levels_kind() {
    for (zoom, rooms, mode) in [
        (0.5, false, CollisionMode::Close),
        (0.75, false, CollisionMode::Close),
        (1.0, false, CollisionMode::Close),
        (1.0, true, CollisionMode::Close),
        (0.49, false, CollisionMode::Band),
        (0.0, false, CollisionMode::Band),
        (0.0, true, CollisionMode::Band),
        (-0.5, false, CollisionMode::Band),
        (-0.999, false, CollisionMode::Band),
        (-1.0, true, CollisionMode::Off),
        (-1.0, false, CollisionMode::Tactical),
    ] {
        // The setting and the view flag say the other view.
        let controller = CameraController {
            room_level: rooms,
            setting: -zoom,
            tactical: zoom >= CLOSE_VIEW_ZOOM,
            ..CameraController::default()
        };
        let mut rig = rig_zoomed(zoom);
        controller.update_collision_mode(&mut rig);
        assert_eq!(rig.collision_mode(), mode, "zoom {zoom}, rooms {rooms}");
    }
}

/// `UpdateCollisionMode` (0x0076F0B0) calls `SetCollisionMode` (0x006C2890) without the clear: a pull the close
/// view left is kept across the change of mode, for the release to let out.
#[test]
fn update_collision_mode_0x0076f0b0_keeps_the_pull() {
    /// Fixture: the orbit's one radius, and a wall met halfway along it.
    const RADIUS: f32 = 10.0;
    const WALL: Vec3 = Vec3::new(5.0, 0.0, 0.0);
    let mut stage = Stage::with_scene();
    stage.scene_mut().sweep = Some(WALL);
    let mut rig = CameraRig::default();
    rig.start_orbit(NO_OBJECT, Vec3::ZERO, RADIUS, RADIUS, 1.0, Some(Vec3::ZERO));
    rig.set_collision_mode(CollisionMode::Close, false);
    rig.update_around(SHORT, &stage.around());
    let pull = rig.pull_in();
    assert!(pull > 0.0, "the close view pulled in");
    // The rig's zoom is 0, the tactical end.
    CameraController::default().update_collision_mode(&mut rig);
    assert_eq!((rig.collision_mode(), rig.pull_in()), (CollisionMode::Tactical, pull));
}

/// `GameModeExplore::UpdateCamera` (0x0070B6C0) and `CameraRig::FlagControllerBlocked` (0x006C2930): the rig's
/// tactical sphere test (`UpdateTacticalCollision` 0x006C3180) only raises the controller's byte (+0x26). A place
/// in the level raises it; a clear place does not lower one still up, which a script's zoom under way leaves up
/// through the controller's update (`ApplyZoomDelta` 0x007EDBD0, its one reader, is not called then).
#[test]
fn flag_controller_blocked_0x006c2930_only_raises_the_flag() {
    let tactical = || {
        (
            CameraController {
                setting: -1.0,
                tactical: true,
                ..CameraController::default()
            },
            rig_zoomed(-1.0),
        )
    };
    let mut solid = Stage::with_scene();
    solid.scene_mut().sphere_blocked_from = Some(0.0);
    let (mut controller, mut rig) = tactical();
    crate::update(&mut controller, &mut rig, &solid.frame(), SHORT);
    assert_eq!(rig.collision_mode(), CollisionMode::Tactical);
    assert!(controller.blocked, "a place in the level raises it");

    let clear = Stage::with_scene();
    let (mut controller, mut rig) = tactical();
    crate::update(&mut controller, &mut rig, &clear.frame(), SHORT);
    assert!(!controller.blocked, "a clear place leaves it down");

    let (mut controller, mut rig) = tactical();
    controller.blocked = true;
    controller.set_script_zoom(-1.0);
    crate::update(&mut controller, &mut rig, &clear.frame(), SHORT);
    assert!(controller.blocked, "a clear place does not lower it");
}

mod focus_and_pan;
mod zoom_and_view;
