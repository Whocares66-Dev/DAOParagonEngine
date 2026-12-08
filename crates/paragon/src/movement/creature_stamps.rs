//! The creatures' stamps on the walk grid (issue #130), once a frame after the world's pass: the rule, which creature
//! has a stamp, where and how, is core's ([`paragon_core::ai::movement::creature_stamps`]); this hands it the creatures
//! drawn in the area shown, each with its movement controller (the [`Walker`]), and keeps what the sync costs for the
//! remote.

use crate::scripting::install_data::InstallData;
use crate::scripting::{Draws, rules};
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use paragon_core::ai::movement::creature_stamps::StampSync;

/// What `sync` has cost (nanoseconds over frames, the slowest frame, and the stamps it placed), for the remote's
/// debugging (`paragon/stamps`): the frame cost of the model.
#[derive(Resource, Default)]
pub struct StampCost([u64; 4]);

/// `{ frames, mean_us, max_us, placed }` of `sync`'s frames so far.
#[cfg(feature = "remote")]
pub fn cost(world: &World) -> serde_json::Value {
    let c = world.get_resource::<StampCost>().map_or([0; 4], |c| c.0);
    serde_json::json!({ "frames": c[0], "mean_us": c[1] as f64 / c[0].max(1) as f64 / 1000.0, "max_us": c[2] as f64 / 1000.0, "placed": c[3] })
}

/// Sets each drawn creature's stamp on the walk grid of the area shown to what its life leaves it: core's
/// [`StampSync::sync`] over the creatures drawn, each with its movement controller where it has one. The controllers
/// are handed over without marking them changed: the stop it takes is the host's own bookkeeping. Exclusive: the stamps
/// are a rule over the whole world, the walkers held out of it for the call ([`rules::bodies_scope`]).
pub fn sync(world: &mut World, creatures: &mut SystemState<Query<(Entity, &Draws)>>, mut stamps: Local<StampSync>) {
    if !rules::has_rules(world) {
        return;
    }
    let Some(install) = crate::world::level::Install::of(world) else {
        return;
    };
    let area = world
        .get_resource::<crate::world::level::ShownArea>()
        .and_then(|s| s.0)
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    if rules::rules(world).walk_grid(area).is_none() {
        return;
    }
    let Ok(creatures) = creatures.get(world) else {
        return;
    };
    let started = std::time::Instant::now();
    let data = InstallData::new(&install, None);
    let (ids, drawn): (Vec<u32>, Vec<Entity>) = creatures
        .iter()
        .filter_map(|(entity, object)| Some((object.id(world)?, entity)))
        .unzip();
    // A creature's stamp moves no revision (`walk::keep_current`'s copy is of the level's and the placeables' ground,
    // which IsFree reads; it ignores the creatures').
    let placed_now = rules::bodies_scope::<Walker, _>(world, &drawn, |world, walkers| {
        stamps.sync(
            rules::rules_mut(world),
            area,
            &data,
            ids.iter()
                .zip(walkers.iter_mut())
                .map(|(&id, walker)| (id, walker.as_mut().map(|w| &mut w.controller))),
        )
    });
    world
        .get_resource_or_init::<StampCost>()
        .record(started.elapsed().as_nanos() as u64, placed_now);
}

impl StampCost {
    fn record(&mut self, ns: u64, placed: u64) {
        let c = &mut self.0;
        c[0] += 1;
        c[1] += ns;
        c[2] = c[2].max(ns);
        c[3] += placed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_cost_belongs_to_each_app() {
        let mut first = App::new();
        let mut second = App::new();
        first.init_resource::<StampCost>();
        second.init_resource::<StampCost>();
        first.world_mut().resource_mut::<StampCost>().record(1000, 2);
        first.world_mut().resource_mut::<StampCost>().record(3000, 1);
        assert_eq!(first.world().resource::<StampCost>().0, [2, 4000, 3000, 3]);
        assert_eq!(second.world().resource::<StampCost>().0, [0; 4]);
        drop(first);
        let mut fresh = App::new();
        fresh.init_resource::<StampCost>();
        assert_eq!(fresh.world().resource::<StampCost>().0, [0; 4]);
    }
}
