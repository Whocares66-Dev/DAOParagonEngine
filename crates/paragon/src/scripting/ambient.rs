//! The engine's `EVENT_TYPE_AMBIENT_CONTINUE`: the clock and the check are each creature's update's
//! (`paragon_core::game::creature_update`'s `ambient`, at each creature's turn in the world pass); here only the hero's
//! place in a level shown with no creature walked, which the check measures from.

use super::ScriptWorld;
use crate::vector::ToCore;
use bevy::prelude::*;

/// With no creature walked, the hero stands where the camera is (Bevy's (x, y, z) is the game's (x, -z, y)), so the ambient
/// check's party member is there; with one, it is that creature (places_to_world).
pub(super) fn hero_at_camera(
    mut world: ResMut<ScriptWorld>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    player: Query<(), With<crate::world::level::Player>>,
) {
    if !player.is_empty() {
        return;
    }
    let Some(camera) = cameras.iter().next() else { return };
    let at = camera.translation();
    let place = Vec3::new(at.x, -at.z, at.y).core();
    let hero = world.0.hero();
    // Written only where the camera moved: a still camera leaves the world unchanged.
    if world.0.get(hero).is_some_and(|h| h.position != place)
        && let Some(h) = world.0.get_mut(hero)
    {
        h.position = place;
    }
}
