//! Compare the engine-facing asset view against the fields of the installed game files.
//! The adapter uses paragon-formats and converts those fields for engine callers.
//! Skipped where there is no install (PARAGON_GAME names another).

use std::collections::BTreeSet;

use paragon_assets::Index;
use paragon_formats::walk_grid::{self, Grid};

fn install() -> Option<Index> {
    let game = paragon_assets::game_install();
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

/// The resources of an extension, each name once.
fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

fn bits(floats: &[f32]) -> Vec<u32> {
    floats.iter().map(|f| f.to_bits()).collect()
}

/// The layouts with a grid: 212 of the 213 the game takes (DAOLib #156), of the 158 in the core's folders all but one.
const GRIDS_AT_LEAST: usize = 150;
/// The patch files of core's archive: 524 by name, 522 read by DAOLib (#176).
const PATCH_FILES_AT_LEAST: usize = 500;

fn same_grid(theirs: &paragon_assets::Grid, ours: &Grid) -> Result<(), String> {
    let differs = |what: &str| Err(format!("the grid's {what} differs"));
    if (theirs.columns, theirs.rows) != (ours.columns, ours.rows) {
        return differs("size");
    }
    if theirs.cell_size.to_bits() != ours.cell_size.to_bits() || theirs.padding.to_bits() != ours.padding.to_bits() {
        return differs("cell size or padding");
    }
    // World::GetClearance (0x00A46830) uses the stored clearance only on grids with cells.
    let clearance = if ours.columns > 0 && ours.rows > 0 {
        ours.clearance
    } else {
        1.0
    };
    if theirs.clearance.to_bits() != clearance.to_bits() {
        return differs("clearance");
    }
    if bits(&theirs.base) != bits(&ours.base) {
        return differs("base");
    }
    // Grid::CellHeight (0x00A492D0) multiplies each stored height by 0.0625.
    if theirs.height_unit != 0.0625 {
        return differs("height unit");
    }
    if theirs.cells != ours.cells || theirs.heights != ours.heights || theirs.sounds != ours.sounds {
        return differs("cells, heights or sounds");
    }
    let subsets: Vec<u16> = if ours.light_subsets.is_empty() {
        ours.light_subsets16.clone()
    } else {
        ours.light_subsets.iter().map(|&s| u16::from(s)).collect()
    };
    if theirs.light_subsets != subsets {
        return differs("light subsets");
    }
    if theirs.collision != ours.collision {
        return differs("collision");
    }
    if theirs.levels.len() != ours.levels.len() {
        return Err(format!(
            "{} coarse levels against {}",
            theirs.levels.len(),
            ours.levels.len()
        ));
    }
    for (l, (t, o)) in theirs.levels.iter().zip(&ours.levels).enumerate() {
        if (t.block_cells, t.columns, t.rows) != (o.block_cells, o.columns, o.rows) || t.blocks.len() != o.blocks.len()
        {
            return Err(format!("coarse level {l}'s cut differs"));
        }
        for (b, (tb, ob)) in t.blocks.iter().zip(&o.blocks).enumerate() {
            let mine: Vec<(i32, i32, Vec<(u32, u8)>, i32)> = ob
                .iter()
                .map(|e| {
                    let edges = e.edges.iter().map(|edge| (edge.block, edge.entrance)).collect();
                    (e.column, e.row, edges, e.parent.map_or(-1, i32::from))
                })
                .collect();
            let adapter: Vec<(i32, i32, Vec<(u32, u8)>, i32)> = tb
                .iter()
                .map(|e| (e.column, e.row, e.edges.clone(), e.parent))
                .collect();
            if mine != adapter {
                return Err(format!("coarse level {l}'s block {b} differs"));
            }
        }
    }
    Ok(())
}

/// Every level layout's walk grid shall read through paragon-formats as through the asset adapter: the same layouts without one,
/// and in each grid its size, cells, heights, sounds, light subsets, collision and coarse levels the same.
#[test]
fn installed_walk_grids_retain_their_authored_fields() {
    let Some(index) = install() else { return };
    let (mut read, mut without) = (0usize, 0usize);
    let mut wrong = Vec::new();
    for name in names(&index, "arl") {
        let Ok(bytes) = index.read(&name) else { continue };
        let result = match (paragon_assets::Grid::parse(&bytes), walk_grid::read(&bytes)) {
            (Ok(theirs), Ok(ours)) => {
                read += 1;
                same_grid(&theirs, &ours)
            }
            (Err(_), Err(_)) => {
                without += 1;
                Ok(())
            }
            (Ok(_), Err(e)) => Err(format!("paragon-assets reads it, paragon-formats refuses it: {e}")),
            (Err(e), Ok(_)) => Err(format!("paragon-formats reads it, paragon-assets refuses it: {e}")),
        };
        if let Err(what) = result {
            wrong.push(format!("{name}: {what}"));
        }
    }
    println!("{read} walk grids compared, {without} layouts without one");
    assert!(
        wrong.is_empty(),
        "{} layouts differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(read >= GRIDS_AT_LEAST, "only {read} grids read");
}

/// Every placeable's patch file shall read through paragon-formats as through the asset adapter: the same states, each patch's
/// size, cell, base, padding and cells the same.
#[test]
fn installed_walk_patches_retain_their_authored_fields() {
    let Some(index) = install() else { return };
    let (mut files, mut states) = (0usize, 0usize);
    let mut wrong = Vec::new();
    for name in names(&index, "pwk") {
        let Ok(bytes) = index.read(&name) else { continue };
        let result = match (paragon_assets::walk_patches(&bytes), walk_grid::patches(&bytes)) {
            (Ok(theirs), Ok(ours)) => {
                files += 1;
                states += ours.len();
                if theirs.len() == ours.len() {
                    theirs
                        .iter()
                        .zip(&ours)
                        .position(|(t, o)| {
                            (t.columns, t.rows) != (o.columns, o.rows)
                                || t.cell.to_bits() != o.cell_size.to_bits()
                                || bits(&t.base) != bits(&o.base[..2])
                                || t.padding.to_bits() != o.padding.to_bits()
                                || t.cells != o.cells
                        })
                        .map_or(Ok(()), |state| Err(format!("state {state}'s patch differs")))
                } else {
                    Err(format!("{} states against {}", theirs.len(), ours.len()))
                }
            }
            (Err(_), Err(_)) => Ok(()),
            (Ok(_), Err(e)) => Err(format!("paragon-assets reads it, paragon-formats refuses it: {e}")),
            (Err(e), Ok(_)) => Err(format!("paragon-formats reads it, paragon-assets refuses it: {e}")),
        };
        if let Err(what) = result {
            wrong.push(format!("{name}: {what}"));
        }
    }
    println!("{files} patch files, {states} states compared");
    assert!(
        wrong.is_empty(),
        "{} files differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(10)]
    );
    assert!(files >= PATCH_FILES_AT_LEAST, "only {files} patch files read");
}
