//! The creatures' stamps on the walk grid (issue #130), once a frame after the world's pass: the rule, which creature has a
//! stamp, where and how, is core's ([`paragon_core::ai::movement::creature_stamps`]); this hands it the creatures drawn in
//! the area shown, each with its movement controller (the [`Walker`]), and keeps what the sync costs for the remote.

use crate::scripting::install_data::InstallData;
use crate::scripting::{ScriptObject, rules};
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use paragon_core::ai::movement::creature_stamps::StampSync;

/// What `sync` has cost (nanoseconds over frames, the slowest frame, and the stamps it placed), for the remote's debugging
/// (`paragon/stamps`): the frame cost of the model.
static COST: std::sync::Mutex<[u64; 4]> = std::sync::Mutex::new([0; 4]);

/// `{ frames, mean_us, max_us, placed }` of `sync`'s frames so far.
#[cfg(feature = "remote")]
pub fn cost() -> serde_json::Value {
    let c = COST.lock().map_or([0; 4], |c| *c);
    serde_json::json!({ "frames": c[0], "mean_us": c[1] as f64 / c[0].max(1) as f64 / 1000.0, "max_us": c[2] as f64 / 1000.0, "placed": c[3] })
}

/// Sets each drawn creature's stamp on the walk grid of the area shown to what its life leaves it: core's
/// [`StampSync::sync`] over the creatures drawn, each with its movement controller where it has one. The controllers are
/// handed over without marking them changed: the stop it takes is the host's own bookkeeping. Exclusive: the stamps are a
/// rule over the whole world, the walkers held out of it for the call ([`rules::bodies_scope`]).
pub fn sync(
    world: &mut World,
    creatures: &mut SystemState<Query<(Entity, &ScriptObject)>>,
    mut stamps: Local<StampSync>,
) {
    if !rules::has_rules(world) {
        return;
    }
    let Some(install) = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone())
    else {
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
    let (ids, drawn): (Vec<u32>, Vec<Entity>) = creatures.iter().map(|(entity, object)| (object.0, entity)).unzip();
    // A creature's stamp moves no revision (`walk::keep_current`'s copy is of the level's and the placeables' ground, which
    // IsFree reads; it ignores the creatures').
    let placed_now = rules::bodies_scope::<Walker, _>(world, &drawn, |world, walkers| {
        rules::with_rules_unmarked(world, |rules| {
            stamps.sync(
                rules,
                area,
                &data,
                ids.iter()
                    .zip(walkers.iter_mut())
                    .map(|(&id, walker)| (id, walker.as_mut().map(|w| &mut w.controller))),
            )
        })
    });
    if let Ok(mut c) = COST.lock() {
        let ns = started.elapsed().as_nanos() as u64;
        c[0] += 1;
        c[1] += ns;
        c[2] = c[2].max(ns);
        c[3] += placed_now;
    }
}
