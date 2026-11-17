//! A placeable's type: its row of placeable_types.gda, which a placeable names by its Appearance. Read here are what the
//! rules ask of the row: the state controller table and blend tree it names, the animation that table gives for a change
//! from one state to another, the walk-grid patches of its model (`<model>_<appearance>.pwk`, one a state), and its
//! base type (1 a door).

use daolib_sys::Index;
use paragon_core::ai::pathfinding::placeable_patch::WalkPatch;
use paragon_core::math::Vec2;
use std::sync::Arc;

/// A placeable's type's state controller table and blend tree, by its appearance.
pub fn controller_of(install: &Index, appearance: i32) -> Option<(String, String)> {
    let text = |column: &str| {
        install
            .table_cell("placeable_types.gda", appearance, column)
            .ok()?
            .text()
            .map(str::to_ascii_lowercase)
            .filter(|t| !t.is_empty())
    };
    Some((text("StateController")?, text("BlendTree")?))
}

/// The animation of cell [from][to] of a state controller table, core's
/// [`paragon_core::world::doors::get_transition_animation`] (0x00A3BA80) over the table's rows: its state columns are named by
/// its rows' labels, in row order.
pub fn animation_of(install: &Index, controller: &str, from: i32, to: i32) -> Option<i32> {
    let table = format!("{controller}.gda");
    let count = i32::try_from(install.table_rows(&table).ok()?.len()).ok()?;
    paragon_core::world::doors::get_transition_animation(count, from, to, |from, to| {
        let column = install.table_cell(&table, to, "Label").ok()?.text()?.to_owned();
        Some(install.table_cell(&table, from, &column).ok()?.number()? as i32)
    })
}

/// A placeable's patches by its appearance (placeable_types' row), read once.
pub fn patches_of(install: &Index, appearance: i32) -> Option<Arc<Vec<WalkPatch>>> {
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
}

/// A placeable's walk-grid patches (a `.pwk`, DAOLib's `navigation::PatchesOf`), one a state, in the engine's order.
pub fn patches(pwk: &[u8]) -> daolib_sys::Result<Vec<WalkPatch>> {
    Ok(daolib_sys::walk_patches(pwk)?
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
