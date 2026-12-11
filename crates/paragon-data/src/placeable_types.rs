//! A placeable's type: its row of placeable_types.gda, which a placeable names by its Appearance. Read here are what
//! the rules ask of the row: the state controller table and blend tree it names, the animation that table gives for a
//! change from one state to another, the walk-grid patches of its model (`<model>_<appearance>.pwk`, one a state), and
//! its base type (1 a door).

use crate::tables::Tables;
use paragon_assets::Index;
use paragon_core::ai::pathfinding::placeable_patch::WalkPatch;
use paragon_core::math::Vec2;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

type CachedPatches = OnceLock<Option<Arc<Vec<WalkPatch>>>>;

#[derive(Default)]
struct PatchesCache(Mutex<HashMap<i32, Arc<CachedPatches>>>);

type CachedGroupsMask = OnceLock<Option<u32>>;

#[derive(Default)]
struct GroupsMaskCache(Mutex<HashMap<i32, Arc<CachedGroupsMask>>>);

/// A cell of a type's placeable_types row as text, lowercased; none where it is empty.
fn type_text(install: &Index, appearance: i32, column: &str) -> Option<String> {
    install
        .table_cell("placeable_types.gda", appearance, column)
        .ok()?
        .text()
        .map(str::to_ascii_lowercase)
        .filter(|t| !t.is_empty())
}

/// A placeable's type's state controller table, by its appearance: its state table as `CCPlaceable::ReadFields`
/// (0x00750370) acquires it, from the StateController cell alone (column hash 0x9A320A51, a non-empty name handed to
/// `PlaceableStateTableCache::Acquire` 0x00A3BE40). The blend tree plays no part: the area transitions' types name none
/// (`Area Transition, Tevinter, Double`, 224) and have their `StateCnt_AreaTransition` all the same (#586).
pub fn state_controller_of(install: &Index, appearance: i32) -> Option<String> {
    type_text(install, appearance, "StateController")
}

/// A placeable's type's blend tree, by its appearance, the tree its model's clips are played from: none for a type that
/// names none (in the GOG install's placeable_types, 381 of the 526 types with a state table, the area transitions'
/// among them), whose model has no tree to hold a clip.
pub fn blend_tree_of(install: &Index, appearance: i32) -> Option<String> {
    type_text(install, appearance, "BlendTree")
}

/// The animation of cell [from][to] of a state controller table, core's
/// [`paragon_core::world::doors::get_transition_animation`] (0x00A3BA80) over the table's rows: its state columns are
/// named by its rows' labels, in row order.
pub fn animation_of(install: &Index, controller: &str, from: i32, to: i32) -> Option<i32> {
    let table = format!("{controller}.gda");
    let count = i32::try_from(install.table_rows(&table).ok()?.len()).ok()?;
    paragon_core::world::doors::get_transition_animation(count, from, to, |from, to| {
        let column = install.table_cell(&table, to, "Label").ok()?.text()?.to_owned();
        Some(install.table_cell(&table, from, &column).ok()?.number()? as i32)
    })
}

/// A placeable's patches by its appearance (placeable_types' row), read once and kept on the install.
pub fn patches_of(install: &Index, appearance: i32) -> Option<Arc<Vec<WalkPatch>>> {
    let cache = install.kept(PatchesCache::default);
    let slot = {
        let mut entries = cache.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        entries.entry(appearance).or_default().clone()
    };
    slot.get_or_init(|| {
        let model = install
            .table_cell("placeable_types.gda", appearance, "ModelName")
            .ok()?
            .text()?
            .to_ascii_lowercase();
        if model.is_empty() {
            return None;
        }
        let bytes = install.read(&format!("{model}_{appearance}.pwk")).ok()?;
        patches(&bytes).ok().map(Arc::new)
    })
    .clone()
}

/// A placeable's walk-grid patches (a `.pwk`, DAOLib's `navigation::PatchesOf`), one a state, in the engine's order.
pub fn patches(pwk: &[u8]) -> paragon_assets::Result<Vec<WalkPatch>> {
    Ok(paragon_assets::walk_patches(pwk)?
        .into_iter()
        .map(|p| WalkPatch {
            columns: p.columns,
            rows: p.rows,
            cell: p.cell,
            base: Vec2::from_array(p.base),
            padding: p.padding,
            cells: p.cells,
        })
        .collect())
}

/// A placeable's `placeable_types.BaseType`, the byte the exe keeps at +0x638.
pub fn base_type(install: &Index, appearance: i32) -> Option<i32> {
    install
        .table_number("placeable_types.gda", appearance, "BaseType")
        .ok()
        .map(|b| i32::from(b as u8)) // the byte +0x638 keeps (`GetPlaceableBaseType` 0x0065EFC0)
}

/// The groups mask a placeable type's model's physics object answers as `CCPlaceable::AddToScene` (0x0074F7A0) takes it
/// for the collision mask (+0x6D8): `PhysicsObject::GetGroupsMask` (0x00839080) over the model's `.phy` and `.mmh`, the
/// first of its node actors' masks that is not 0. A model with no `.phy` has the empty physics object
/// `Object::AttachToPhysicsScene` (0x0054E880) makes for every model, whose mask is 0. None for a type with no model
/// (an empty ModelName: the holder answers null, 0x0074F80E) or whose row has no `EnableCollisionEvent` to read (the
/// lookup's answer tested at 0x0074F7D5).
pub fn groups_mask(install: &Index, appearance: i32) -> Option<u32> {
    let cache = install.kept(GroupsMaskCache::default);
    let slot = {
        let mut masks = cache.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        masks.entry(appearance).or_default().clone()
    };
    *slot.get_or_init(|| {
        install
            .table_cell("placeable_types.gda", appearance, "EnableCollisionEvent")
            .ok()?;
        let model = install
            .table_cell("placeable_types.gda", appearance, "ModelName")
            .ok()?
            .text()?
            .to_ascii_lowercase();
        if model.is_empty() {
            return None;
        }
        let Ok(phy) = install.read(&format!("{model}.phy")) else {
            return Some(0);
        };
        let mmh = install.read(&format!("{model}.mmh")).unwrap_or_default();
        Some(paragon_assets::physics_object_get_groups_mask(&phy, &mmh))
    })
}

/// `CCPlaceable::IsRemovedWhenDead` (0x0074D1B0): the type's `RemoveWhenDead` set.
pub fn removed_when_dead(install: &Index, appearance: i32) -> bool {
    install
        .table_number("placeable_types.gda", appearance, "RemoveWhenDead")
        .is_ok_and(|n| n != 0.0)
}

/// The install's placeable types as the walk grid's stamps ask them ([`paragon_core::world::objects::walk_patch`]),
/// each type's patches read once and kept on the install.
pub struct InstallPlaceableTypes {
    install: Arc<Index>,
}

impl InstallPlaceableTypes {
    pub fn new(install: Arc<Index>) -> Self {
        Self { install }
    }
}

impl paragon_core::world::objects::walk_patch::PlaceableTypes for InstallPlaceableTypes {
    fn walk_patches(&self, appearance: i32) -> Option<Arc<Vec<WalkPatch>>> {
        patches_of(&self.install, appearance)
    }

    fn removed_when_dead(&self, appearance: i32) -> bool {
        removed_when_dead(&self.install, appearance)
    }
}
