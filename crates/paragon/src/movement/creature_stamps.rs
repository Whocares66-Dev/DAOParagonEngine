//! The creatures' stamps on the walk grid (issue #130), once a frame after the world's pass: the rule, which creature has a
//! stamp, where and how, is core's ([`paragon_core::ai::movement::creature_stamps`]); this hands it the creatures drawn in
//! the area shown, each with its movement controller (the [`Walker`]), and keeps what the sync costs for the remote.

use crate::scripting::install_data::InstallData;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::hero::Walker;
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
/// handed over without marking them changed: the stop it takes is the host's own bookkeeping.
pub fn sync(
    mut world: ResMut<ScriptWorld>,
    shown: Option<Res<crate::world::level::ShownArea>>,
    install: Res<crate::world::level::Install>,
    mut creatures: Query<(&ScriptObject, Option<&mut Walker>)>,
    mut stamps: Local<StampSync>,
) {
    let area = shown
        .and_then(|s| s.0)
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    if world.0.walk_grid(area).is_none() {
        return;
    }
    let started = std::time::Instant::now();
    let data = InstallData::new(&install.0, None);
    let mut drawn: Vec<_> = creatures
        .iter_mut()
        .map(|(object, walker)| (object.0, walker))
        .collect();
    // A creature's stamp moves no revision (`walk::keep_current`'s copy is of the level's and the placeables' ground, which
    // IsFree reads; it ignores the creatures').
    let placed_now = stamps.sync(
        &mut world.bypass_change_detection().0,
        area,
        &data,
        drawn.iter_mut().map(|(id, walker)| {
            (
                *id,
                walker.as_mut().map(|w| &mut w.bypass_change_detection().controller),
            )
        }),
    );
    if let Ok(mut c) = COST.lock() {
        let ns = started.elapsed().as_nanos() as u64;
        c[0] += 1;
        c[1] += ns;
        c[2] = c[2].max(ns);
        c[3] += placed_now;
    }
}
