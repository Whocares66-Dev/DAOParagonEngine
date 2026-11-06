//! The engine's `EVENT_TYPE_AMBIENT_CONTINUE`, each creature's clock and the check that sends it (CCCreature::Update).

use super::{ScriptObject, ScriptWorld};
use bevy::prelude::*;

/// Each creature's accumulator for the engine's `EVENT_TYPE_AMBIENT_CONTINUE` check, in
/// milliseconds (CCCreature +0xC84).
#[derive(Component, Default)]
pub struct AmbientClock(f32);

/// The engine's `EVENT_TYPE_AMBIENT_CONTINUE`, as lib-agent-2 read it (CCCreature::Update, the
/// event at 0x006BE68E): each creature not a follower adds the frame's milliseconds to its own
/// clock and, past 3000, starts it again and checks: its AMBIENT_SYSTEM_STATE has ENABLED (0x01)
/// and not RUNNING (0x40), and a party member is within 50 m in x and y (0x00630120, the first
/// in the party's order). Then its script runs with the event, creator and target itself, object
/// 0 that member (delivered at once in the engine; queued for now, which this frame's dispatch
/// delivers). The party is the hero, who stands where the camera is until the player is placed.
/// The clock and the check are `paragon_core::ambient_clock_due` and `paragon_core::ambient_continue`.
pub(super) fn ambient_continue(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    mut creatures: Query<(&ScriptObject, &mut AmbientClock)>,
    player: Query<(), With<crate::world::level::Player>>,
) {
    let hero = world.0.hero();
    // With no creature walked, the hero stands where the camera is (Bevy's (x, y, z) is the
    // game's (x, -z, y)); with one, it is that creature (places_to_world).
    if player.is_empty()
        && let Some(camera) = cameras.iter().next()
    {
        let at = camera.translation();
        if let Some(h) = world.0.get_mut(hero) {
            h.position = [at.x, -at.z, at.y];
        }
    }
    let Some(party) = world.0.get(hero).map(|h| h.position) else {
        return;
    };
    // The check is CCCreature::Update's, which a held world does not run (a cutscene: World::update_held).
    if world.0.world_held() {
        return;
    }
    let dt = time.delta_secs() * 1000.0;
    for (object, mut clock) in &mut creatures {
        // The check is in the creature's update: its turn in the time slice, with the time since its last update.
        if world.0.update_skipped(object.0) {
            continue;
        }
        let _timed = world.0.slice.time(object.0);
        let dt = world.0.update_ms(object.0, dt);
        if paragon_core::ambient_clock_due(&mut clock.0, dt) {
            paragon_core::ambient_continue(&mut world.0, object.0, hero, party);
        }
    }
}
