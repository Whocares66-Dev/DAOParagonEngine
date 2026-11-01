//! The engine's `EVENT_TYPE_AMBIENT_CONTINUE`, each creature's clock and the check that sends it (CCCreature::Update).

use super::{ScriptObject, ScriptWorld};
use bevy::prelude::*;

/// script events_h's `EVENT_TYPE_AMBIENT_CONTINUE`, and sys_ambient_h's state bits.
const AMBIENT_CONTINUE: i32 = 1026;
const AMBIENT_ENABLED: i32 = 0x01;
const AMBIENT_RUNNING: i32 = 0x40;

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
        clock.0 += dt;
        if clock.0 <= 3000.0 {
            continue;
        }
        clock.0 = 0.0;
        let Some(o) = world.0.get(object.0) else { continue };
        let state = o.locals.ints.get("AMBIENT_SYSTEM_STATE").copied().unwrap_or(0);
        let near = (o.position[0] - party[0]).powi(2) + (o.position[1] - party[1]).powi(2) < 2500.0;
        if state & AMBIENT_ENABLED == 0 || state & AMBIENT_RUNNING != 0 || !near {
            continue;
        }
        let mut event = paragon_script::EventData::new(AMBIENT_CONTINUE);
        event.target = object.0;
        event.creator = object.0;
        event.objects = vec![hero];
        let at = world.0.now;
        world.0.queue(paragon_script::Queued {
            at,
            event,
            script: None,
        });
    }
}
