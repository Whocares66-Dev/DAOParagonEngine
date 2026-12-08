//! The creatures' stamps on the walk grid (issue #130), once a frame after the world's pass: the rule, which creature
//! has a stamp, where and how, is core's ([`paragon_core::ai::movement::creature_stamps`]); this hands it the creatures
//! drawn in the area shown, each with its movement controller (the [`Walker`]), and keeps what the sync costs for the
//! remote.

use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::world::level::hero::Walker;
use crate::world::level::{Install, ShownArea};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::ai::movement::creature_stamps::{StampComponents, StampSync, sync_stamps};
use paragon_core::ai::movement::movement_controller::MovementController;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::world::WorldState;
use paragon_core::world::state::object_table::{ObjectId, Objects};

type StampController = MovementController<AnimationNodeIndex>;

#[derive(Default)]
struct StampScratch {
    sync: StampSync,
    drawn: Vec<(Entity, u32, Option<StampController>)>,
}

#[derive(SystemParam)]
pub struct StampFrame<'w, 's> {
    state: Option<Res<'w, WorldState>>,
    install: Option<Res<'w, Install>>,
    area: Option<Res<'w, ShownArea>>,
    grids: Option<ResMut<'w, AreaGrids>>,
    table: Option<Res<'w, Objects>>,
    ids: Query<'w, 's, &'static ObjectId>,
    bodies: Query<'w, 's, StampComponents>,
    drawings: Query<'w, 's, (Entity, &'static Draws)>,
    walkers: Query<'w, 's, &'static mut Walker>,
    scratch: Local<'s, StampScratch>,
    cost: Option<ResMut<'w, StampCost>>,
    commands: Commands<'w, 's>,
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

/// Sets each drawn creature's stamp on the walk grid of the area shown.
pub fn sync(
    StampFrame {
        state,
        install,
        area,
        grids,
        table,
        ids,
        bodies,
        drawings,
        mut walkers,
        mut scratch,
        cost,
        mut commands,
    }: StampFrame,
) {
    let (Some(_), Some(install), Some(mut grids), Some(table)) = (state, install, grids, table) else {
        return;
    };
    let area = area
        .and_then(|shown| shown.0)
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    if grids.get(area).is_none() {
        return;
    }
    let started = std::time::Instant::now();
    // Creature stamps do not move the grid revision used by the placeables' ground copy.
    let Some(grid) = grids.get_mut(area) else {
        return;
    };
    let data = InstallData::new(&install.0, None);
    let StampScratch { sync, drawn } = &mut *scratch;
    drawn.extend(drawings.iter().filter_map(|(entity, draws)| {
        let id = ids.get(draws.0).ok()?.0;
        let controller = walkers
            .get_mut(entity)
            .ok()
            .map(|mut walker| std::mem::take(&mut walker.bypass_change_detection().controller));
        Some((entity, id, controller))
    }));
    let placed = sync_stamps(
        sync,
        grid,
        &data,
        drawn.iter_mut().filter_map(|(_, id, controller)| {
            let body = bodies.get(table.entity(*id)?).ok()?;
            Some((*id, body, controller.as_mut()))
        }),
    );
    for (entity, _, controller) in drawn.drain(..) {
        if let Some(controller) = controller
            && let Ok(mut walker) = walkers.get_mut(entity)
        {
            walker.bypass_change_detection().controller = controller;
        }
    }
    let elapsed = started.elapsed().as_nanos() as u64;
    if let Some(mut cost) = cost {
        cost.record(elapsed, placed);
    } else {
        let mut cost = StampCost::default();
        cost.record(elapsed, placed);
        commands.insert_resource(cost);
    }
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
