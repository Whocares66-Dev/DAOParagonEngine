//! The engine's `EVENT_TYPE_AMBIENT_CONTINUE`: the clock and the check are each creature's update's
//! (`paragon_core::game::creature_update`'s `ambient`, at each creature's turn in the world pass); here only the hero's
//! place in a level shown with no creature walked, which the check measures from.

use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::app::host_orders::HostOrders;

/// With no creature walked, the hero stands where the camera is (Bevy's (x, y, z) is the game's (x, -z, y)), so the ambient
/// check's party member is there: ordered to the rules (core's `HostOrders`), which place it at the frame's head, before the
/// pass that checks; with one, it is that creature, where its walk puts it.
pub(super) fn hero_at_camera(
    mut orders: ResMut<HostOrders>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    player: Query<(), With<crate::world::level::Player>>,
) {
    if !player.is_empty() {
        return;
    }
    let Some(camera) = cameras.iter().next() else { return };
    let at = camera.translation();
    orders.place_hero(Vec3::new(at.x, -at.z, at.y).core());
}
