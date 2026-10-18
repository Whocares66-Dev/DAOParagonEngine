//! Placeables' walk-grid patches (issue #18): each placeable's patch for its state stamped into the
//! level's walk grid, and taken out and the new one stamped when its state changes, as the engine
//! does on SetPlaceableState (lib-agent-2's reading, DAOLib dev/PLACEABLES.md and #176): a closed
//! door blocks the way and an open one does not. A placeable's patches are its placeable_types row's
//! ModelName and the row's number, `<model>_<appearance>.pwk`, one a state; a state past them has
//! none. Not yet: the state's transition and idle animations.

use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::sync::Arc;

pub struct DoorsPlugin;

impl Plugin for DoorsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, placeable_patches);
    }
}

/// A placeable's patches by its appearance (placeable_types' row), read once.
fn patches_of(install: &daolib_sys::Index, appearance: i32) -> Option<Arc<Vec<daolib_sys::WalkPatch>>> {
    let model = install
        .table_cell("placeable_types.gda", appearance, "ModelName")
        .ok()?
        .text()?
        .to_ascii_lowercase();
    if model.is_empty() {
        return None;
    }
    let bytes = install.read(&format!("{model}_{appearance}.pwk")).ok()?;
    daolib_sys::walk_patches(&bytes).ok().map(Arc::new)
}

/// Each drawn placeable's patch for its state, stamped once and swapped as its state changes; all
/// again when the walk grid is new (an area entered).
#[allow(clippy::type_complexity)]
fn placeable_patches(
    install: Res<crate::level::Install>,
    world: Res<ScriptWorld>,
    grid: Option<ResMut<crate::walk::Grid>>,
    placeables: Query<&ScriptObject, With<crate::interact::Usable>>,
    mut stamped: Local<HashMap<u32, (i32, Vec2, Vec2)>>,
    mut files: Local<HashMap<i32, Option<Arc<Vec<daolib_sys::WalkPatch>>>>>,
) {
    let Some(mut grid) = grid else { return };
    if grid.is_added() {
        stamped.clear();
    }
    let mut changed = 0;
    let walkable_before = grid.0.walkable_count();
    for object in &placeables {
        let Some(o) = world.0.get(object.0) else { continue };
        if o.appearance <= 0 {
            continue;
        }
        let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
        let before = stamped.get(&object.0).copied();
        if before.is_some_and(|(s, _, _)| s == state) {
            continue;
        }
        let Some(patches) = files
            .entry(o.appearance)
            .or_insert_with(|| patches_of(&install.0, o.appearance))
            .clone()
        else {
            continue;
        };
        let at = Vec2::new(o.position[0], o.position[1]);
        // Its facing as a direction: GetFacing's degrees, 0 along +y turned as the models are.
        let turn = o.facing.to_radians();
        let facing = Vec2::new(-turn.sin(), turn.cos());
        if let Some((old, old_at, old_facing)) = before
            && let Some(patch) = usize::try_from(old).ok().and_then(|i| patches.get(i))
        {
            grid.0.unstamp(patch, old_at, old_facing);
        }
        if let Some(patch) = usize::try_from(state).ok().and_then(|i| patches.get(i)) {
            grid.0.stamp(patch, at, facing);
        }
        stamped.insert(object.0, (state, at, facing));
        changed += 1;
    }
    if changed > 0 {
        debug!(
            "{changed} placeables' walk-grid patches stamped: {} walkable cells, were {walkable_before}",
            grid.0.walkable_count()
        );
    }
}
