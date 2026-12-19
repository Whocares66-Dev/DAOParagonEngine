//! The tactical view (#336): the ground under a window point for the middle button's grab. The pan's rules (the arrows,
//! the screen's edge, the tests that hold the view still or bring it back to the party, the party's height) are
//! `paragon_core::camera`'s: `tactical_step` (`PlayerPan` 0x007703F0, `KeepInView` 0x00770BB0, `PullToParty`
//! 0x0076FDD0; #336), `edge_pan` and `party_height`.

use bevy::prelude::*;

/// The game's ground (x, y) under a window point, on the horizontal plane at the game's height `z` (Bevy's y).
pub(super) fn ground_under(camera: &Camera, eye: &GlobalTransform, at: Vec2, z: f32) -> Option<Vec2> {
    let ray = camera.viewport_to_world(eye, at).ok()?;
    let t = ray.intersect_plane(Vec3::new(0.0, z, 0.0), InfinitePlane3d::new(Vec3::Y))?;
    let p = ray.get_point(t);
    Some(crate::coords::to_game(p).xy())
}
