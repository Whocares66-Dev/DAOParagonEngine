//! The creatures' stamps on the walk grid (issue #130), once a frame after the world's pass: the rule, which creature
//! has a stamp, where and how, is core's ([`paragon_core::ai::movement::creature_stamps`]); this hands it the creatures
//! drawn in the area shown, each with its movement controller (the [`Walker`]), and keeps what the sync costs for the
//! remote.

use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::world::level::hero::Walker;
use bevy::prelude::*;
use paragon_core::ai::movement::creature_stamps::StampSync;
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::world::WorldState;
use paragon_core::world::state::object_table::ObjectId;

type StampController = MovementController<AnimationNodeIndex>;

/// Scratch space for the controllers lent to core's stamp sync, retained between frames.
#[derive(Default)]
pub struct StampFrame {
    stamps: StampSync,
    drawn: Vec<(Entity, u32, Option<StampController>)>,
}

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

/// Sets each drawn creature's stamp on the walk grid of the area shown. Core's stamp sync borrows the
/// world and the drawing's controllers together, so lend it the controllers without marking the walkers changed.
pub fn sync(world: &mut World, creatures: &mut QueryState<(Entity, &Draws)>, mut frame: Local<StampFrame>) {
    if !world.contains_resource::<WorldState>() {
        return;
    }
    let Some(install) = crate::world::level::Install::of(world) else {
        return;
    };
    let area = world
        .get_resource::<crate::world::level::ShownArea>()
        .and_then(|s| s.0)
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    if world
        .get_resource::<AreaGrids>()
        .and_then(|grids| grids.get(area))
        .is_none()
    {
        return;
    }
    let started = std::time::Instant::now();
    let data = InstallData::new(&install, None);
    let StampFrame { stamps, drawn } = &mut *frame;
    drawn.extend(
        creatures
            .iter(world)
            .filter_map(|(entity, object)| Some((entity, world.get::<ObjectId>(object.0)?.0, None))),
    );
    for (entity, _, controller) in &mut *drawn {
        *controller = world
            .get_mut::<Walker>(*entity)
            .map(|mut walker| std::mem::take(&mut walker.bypass_change_detection().controller));
    }
    // Creature stamps do not move the grid revision used by the placeables' ground copy.
    let placed = stamps.sync(
        paragon_core::world::World::from_ecs_mut(world),
        area,
        &data,
        drawn.iter_mut().map(|(_, id, controller)| (*id, controller.as_mut())),
    );
    for (entity, _, controller) in drawn.drain(..) {
        if let Some(controller) = controller
            && let Some(mut walker) = world.get_mut::<Walker>(entity)
        {
            walker.bypass_change_detection().controller = controller;
        }
    }
    world
        .get_resource_or_init::<StampCost>()
        .record(started.elapsed().as_nanos() as u64, placed);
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
