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
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::world::state::object_table::{ObjectId, Objects};

#[derive(SystemParam)]
pub struct StampFrame<'w, 's> {
    install: Option<Res<'w, Install>>,
    area: Option<Res<'w, ShownArea>>,
    grids: Option<ResMut<'w, AreaGrids>>,
    table: Option<Res<'w, Objects>>,
    ids: Query<'w, 's, &'static ObjectId>,
    bodies: Query<'w, 's, StampComponents>,
    drawings: Query<'w, 's, (&'static Draws, Option<&'static mut Walker>)>,
    sync: Local<'s, StampSync>,
    #[cfg(feature = "remote")]
    cost: Option<ResMut<'w, StampCost>>,
    #[cfg(feature = "remote")]
    commands: Commands<'w, 's>,
}

/// What `sync` has cost (nanoseconds over frames, the slowest frame, and the stamps it placed), for the remote's
/// debugging (`paragon/stamps`): the frame cost of the model.
#[cfg(any(feature = "remote", test))]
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
        install,
        area,
        grids,
        table,
        ids,
        bodies,
        mut drawings,
        mut sync,
        #[cfg(feature = "remote")]
        cost,
        #[cfg(feature = "remote")]
        mut commands,
    }: StampFrame,
) {
    let (Some(install), Some(mut grids), Some(table)) = (install, grids, table) else {
        return;
    };
    let area = area
        .and_then(|shown| shown.0)
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    let Some(grid) = grids.get(area) else {
        return;
    };
    #[cfg(feature = "remote")]
    let started = std::time::Instant::now();
    let has_work = !drawings.is_empty() || grid.stamped_creatures().next().is_some();
    let placed = if has_work {
        let mut staged: Vec<(u32, Entity, Option<Mut<'_, Walker>>)> = drawings
            .iter_mut()
            .filter_map(|(draws, walker)| {
                let id = ids.get(draws.0).ok()?.0;
                let body = table.entity(id)?;
                Some((id, body, walker))
            })
            .collect();
        if !staged.is_empty() || grid.stamped_creatures().next().is_some() {
            // Creature stamps do not move the grid revision used by the placeables' ground copy.
            let grid = grids
                .get_mut(area)
                .expect("the grid was found before staging its creatures");
            let data = InstallData::new(&install.0, None);
            sync_stamps(
                &mut sync,
                grid,
                &data,
                staged.iter_mut().filter_map(|(id, body, walker)| {
                    Some((
                        *id,
                        bodies.get(*body).ok()?,
                        walker.as_mut().map(|w| &mut w.bypass_change_detection().controller),
                    ))
                }),
            )
        } else {
            0
        }
    } else {
        0
    };
    #[cfg(not(feature = "remote"))]
    let _ = placed;
    #[cfg(feature = "remote")]
    {
        let elapsed = started.elapsed().as_nanos() as u64;
        if let Some(mut cost) = cost {
            cost.record(elapsed, placed);
        } else {
            let mut cost = StampCost::default();
            cost.record(elapsed, placed);
            commands.insert_resource(cost);
        }
    }
}

#[cfg(any(feature = "remote", test))]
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
