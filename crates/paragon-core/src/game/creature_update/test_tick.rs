use super::{check_roam_distance, heartbeat, refresh_party_byte};
use crate::world::World;

/// The statue block's head and the heartbeat for every creature, in the pass's order so far (or by id with no pass):
/// what a test of those two parts alone runs in place of the whole loop ([`crate::world_update`]).
pub(crate) fn raise_update_events(world: &mut World, ms: f32) {
    if world.slice().has_pass() {
        // These ticks only update creature state and queue events, so the pass's order stays fixed.
        for index in 0..world.slice().order().len() {
            let id = world.slice().order()[index];
            tick(world, id, ms);
        }
        return;
    }
    let ecs = world.ecs_mut();
    let mut query = ecs.query::<(
        &crate::world::state::object_table::ObjectId,
        &crate::game::combat::CreatureData,
    )>();
    let mut creatures: Vec<_> = query.iter(ecs).map(|(id, _)| id.0).collect();
    // The no-pass fallback visits creatures by ObjectId, independently of ECS storage order.
    creatures.sort_unstable();
    for id in creatures {
        tick(world, id, ms);
    }
}

fn tick(world: &mut World, id: u32, ms: f32) {
    let Some(turn) = crate::frame::turn_of(world, id) else {
        return;
    };
    if turn.statue_block {
        refresh_party_byte(world, id);
        let update_ms = world.update_ms(id, ms);
        check_roam_distance(world, id, update_ms);
    }
    heartbeat(world, id, ms);
}
