//! Placeable state controllers and use points.

use super::{RowSlots, row_slot};
use crate::tables;
use paragon_assets::{GdaTables, Index};
use paragon_core::math::Vec3;
use paragon_formats::gda;
use std::sync::{Arc, LazyLock};

#[derive(Default)]
struct StateControllers(RowSlots<Option<Arc<gda::Table>>>);

/// Each model read, by its name (lower case): its use points and its bounding box.
#[derive(Default)]
struct ModelCache(std::sync::Mutex<std::collections::HashMap<String, Arc<std::sync::OnceLock<ModelOf>>>>);

/// A placeable model's use points, placed by core's rule, and its bounding box.
type ModelOf = (Vec<Vec3>, Option<[Vec3; 2]>);

/// `BlockVis` column hash (`PlaceableStateTable::PlaceableStateTable` 0x00A3BBB0: `FindColumn(0x86A27132)`).
const BLOCK_VIS_HASH: u32 = 0x86A2_7132;

/// Reads a single cell at `(row, col)` as an integer using its field's exact GFF4 storage width.
fn cell_int(table: &gda::Table, row: usize, col: usize) -> Option<i32> {
    match table.cell(row, col)? {
        gda::Cell::Int(v) => Some(v as i32),
        gda::Cell::Float(v) => Some(v as i32),
        gda::Cell::Text(_) => None,
    }
}

/// A placeable state controller's row (`PlaceableStateTable::PlaceableStateTable` 0x00A3BBB0,
/// `PlaceableStateTable::GetBlockVis` 0x00A3BAC0; acquired via `PlaceableStateTableCache::Acquire` 0x00A3BE40):
/// placeable_types' StateController names the table (`statecnt_door`, ...), indexed by row index `0..row_count` and
/// positional columns (`base = state_count + 2`, `action_count = ((block_vis_col - base) / 3).min(2)`), defaulting
/// absent action slots to `(0, -1, -1)` (`PlaceableStateTable::Row::Row` 0x00A3B9F0) and absent `BlockVis` to `0`.
///
/// Perception asks this of every door in each sight test. Keep the controller table by appearance and read only the
/// cells the rule consumes.
pub(super) fn placeable_state(install: &Index, tables: &GdaTables, appearance: i32, state: i32) -> Option<[i32; 7]> {
    static CONTROLLER: LazyLock<u32> = LazyLock::new(|| gda::hash("StateController"));
    let controllers = install.kept(StateControllers::default);
    let slot = row_slot(&controllers.0, appearance);
    let table = slot.get_or_init(|| {
        let mut name = tables::worksheet_cell_in(tables, install, 93, appearance, *CONTROLLER)?.into_text()?;
        name.make_ascii_lowercase();
        tables.file(install, &format!("{name}.gda"))
    });
    let table = table.as_ref()?;
    let state_count = table.row_count();
    let row = usize::try_from(state).ok().filter(|&s| s < state_count)?;
    let block_vis_col = table.find_column(BLOCK_VIS_HASH);
    let base = state_count + 2;
    let action_count = block_vis_col
        .and_then(|col| col.checked_sub(base))
        .map_or(0, |span| (span / 3).min(2));
    let mut out = [0, -1, -1, 0, -1, -1, 0];
    for a in 0..action_count {
        for b in 0..3 {
            if let Some(val) = cell_int(table, row, base + a * 3 + b) {
                out[a * 3 + b] = val;
            }
        }
    }
    if let Some(col) = block_vis_col
        && let Some(val) = cell_int(table, row, col)
    {
        out[6] = i32::from(val != 0);
    }
    Some(out)
}

/// The transition animation [from][to] of a placeable's state controller (`GetTransitionAnimation`, asked by
/// `ForScript_SetPlaceableState` 0x0074F9D0) and whether its clip loops by the node's flag in the placeable's own
/// blend tree (`~flags & 1`; a clip it has no node for, `Some(None)`); core's `animation::is_animation_looping`
/// decides from it. The animation is the state table's whatever the type's blend tree (`GetTransitionAnimation`
/// 0x00A3BA80 asks only the table); a type that names no blend tree has no tree to hold the clip, so `Some(None)`,
/// and the table's Type bit decides (`AnimBase::IsAnimationLooping` 0x00A5E940, `FindTreeNameForClip` 0x00A5E730
/// finding none).
pub(super) fn placeable_transition(
    install: &paragon_assets::Index,
    appearance: i32,
    from: i32,
    to: i32,
) -> Option<paragon_core::world::game::PlaceableTransition> {
    let controller = crate::placeable_types::state_controller_of(install, appearance)?;
    let animation = crate::placeable_types::animation_of(install, &controller, from, to)?;
    let tree_loops = match crate::placeable_types::blend_tree_of(install, appearance) {
        Some(tree) => {
            let tree = if tree.ends_with(".anb") {
                tree
            } else {
                format!("{tree}.anb")
            };
            install
                .anim_clip_flags_in_tree(&tree, animation)
                .map(paragon_core::animation::trees::is_looping)
        }
        None => Some(None),
    };
    Some(paragon_core::world::game::PlaceableTransition { animation, tree_loops })
}

/// The use-point nodes and the bounding box of the model named `name` (a type's ModelName, or a body bag's corpse
/// model, as core names the model a placeable loads), read from its file once: its `.mmh`'s nodes in the file's
/// order, placed by core's rule, and its `MMHBoundingBoxMin`/`Max` divided by their w.
pub(super) fn model_of(install: &paragon_assets::Index, name: &str) -> ModelOf {
    let name = name.trim().to_ascii_lowercase();
    let cache = install.kept(ModelCache::default);
    let slot = cache
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .entry(name.clone())
        .or_default()
        .clone();
    slot.get_or_init(|| {
        let Some(model) = install
            .read(&format!("{name}.mmh"))
            .ok()
            .and_then(|bytes| paragon_assets::Model::parse(&bytes).ok())
        else {
            return (Vec::new(), None);
        };
        let nodes: Vec<paragon_core::world::objects::placeables::ModelNode> = model
            .nodes()
            .iter()
            .map(|node| paragon_core::world::objects::placeables::ModelNode {
                parent: node.parent,
                use_point: node.kind == paragon_assets::NodeKind::UsePoint,
                translation: Vec3::from_array(node.translation),
                rotation: paragon_core::math::Quat::from_array(node.rotation),
                scale: node.scale,
            })
            .collect();
        // `NormalizedW` (0x00568590): each corner divided by its w, unless that is 0.
        let corner = |[x, y, z, w]: [f32; 4]| {
            let w = if w == 0.0 { 1.0 } else { w };
            Vec3::new(x / w, y / w, z / w)
        };
        let [lo, hi] = model.bounding_box();
        (
            paragon_core::world::objects::placeables::use_points_of_model(&nodes),
            Some([corner(lo), corner(hi)]),
        )
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::placeable_state;
    use paragon_assets::{GdaTables, Index};
    use paragon_formats::gda::{Cell, hash};
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec, Writer};

    fn make_gda(cols: &[(&str, Type, u8)], rows: &[&[Cell]]) -> Vec<u8> {
        let mut table = Writer::new("G2DA", "V0.2");
        let column = table.add_template(
            "colm",
            &[FieldSpec::scalar(10001, Type::U32), FieldSpec::scalar(10999, Type::U8)],
        );
        let fields: Vec<_> = cols
            .iter()
            .enumerate()
            .map(|(i, (_, ty, _))| FieldSpec::scalar(10005 + i as u32, *ty))
            .collect();
        let row = table.add_template("rows", &fields);
        let root = table.root(
            "gtop",
            &[
                FieldSpec::of_struct(10002, column, LIST),
                FieldSpec::of_struct(10003, row, LIST),
            ],
        );
        for ((name, _, gda_kind), col) in cols.iter().zip(table.structs(root, 10002, cols.len())) {
            table.u32(col, 10001, hash(name));
            table.u8(col, 10999, *gda_kind);
        }
        for (at, cells) in table.structs(root, 10003, rows.len()).into_iter().zip(rows) {
            for ((field, (_, ty, _)), cell) in fields.iter().zip(cols).zip(*cells) {
                match (ty, cell) {
                    (Type::U8, Cell::Int(n)) => table.u8(at, field.label, *n as u8),
                    (Type::S32, Cell::Int(n)) => table.i32(at, field.label, *n as i32),
                    (Type::F32, Cell::Float(n)) => table.f32(at, field.label, *n as f32),
                    (Type::String, Cell::Text(s)) => table.string(at, field.label, s),
                    _ => unreachable!("unexpected test cell"),
                }
            }
        }
        table.save()
    }

    /// `PlaceableStateTable::PlaceableStateTable` (0x00A3BBB0) indexes rows by position `0..row_count`, reads
    /// transition animations from columns `to + 2`, computes `((block_vis_col - (state_count + 2)) / 3).min(2)`
    /// actions (defaulting missing second actions to `(0, -1, -1)`), and reads `BlockVis` by hash `0x86A27132`
    /// regardless of row IDs, state label strings, or action column names.
    #[test]
    fn placeable_state_table_reads_single_action_positional_columns_and_bool_block_vis() {
        let dir = std::env::temp_dir().join(format!("paragon-statecnt-{}", std::process::id()));
        let index = Index::build(&dir, None, None).unwrap();
        index.add_virtual_file(
            "base",
            "m2da_base.gda",
            make_gda(
                &[("ID", Type::S32, 1), ("Worksheet", Type::String, 0)],
                &[&[Cell::Int(93), Cell::Text("placeable_types".into())]],
            ),
        );
        index.add_virtual_file(
            "base",
            "placeable_types.gda",
            make_gda(
                &[("ID", Type::S32, 1), ("StateController", Type::String, 0)],
                &[&[Cell::Int(7), Cell::Text("statecnt_custom".into())]],
            ),
        );
        // 2 states with non-zero IDs (10, 20), non-matching column names, only 1 action triplet, and U8 BlockVis.
        index.add_virtual_file(
            "base",
            "statecnt_custom.gda",
            make_gda(
                &[
                    ("ID", Type::S32, 1),
                    ("Label", Type::String, 0),
                    ("ColState0", Type::S32, 1),
                    ("ColState1", Type::S32, 1),
                    ("CustomAct", Type::S32, 1),
                    ("CustomNext", Type::S32, 1),
                    ("CustomAlt", Type::S32, 1),
                    ("BlockVis", Type::U8, 3),
                ],
                &[
                    &[
                        Cell::Int(10),
                        Cell::Text("ClosedLabel".into()),
                        Cell::Int(101),
                        Cell::Int(102),
                        Cell::Int(5),
                        Cell::Int(1),
                        Cell::Int(1),
                        Cell::Int(1),
                    ],
                    &[
                        Cell::Int(20),
                        Cell::Text("OpenLabel".into()),
                        Cell::Int(201),
                        Cell::Int(202),
                        Cell::Int(6),
                        Cell::Int(0),
                        Cell::Int(-1),
                        Cell::Int(0),
                    ],
                ],
            ),
        );
        let tables = GdaTables::of(&index);
        assert_eq!(placeable_state(&index, &tables, 7, 0), Some([5, 1, 1, 0, -1, -1, 1]));
        assert_eq!(placeable_state(&index, &tables, 7, 1), Some([6, 0, -1, 0, -1, -1, 0]));
        assert_eq!(placeable_state(&index, &tables, 7, 2), None);
        assert_eq!(
            crate::placeable_types::animation_of(&index, "statecnt_custom", 0, 1),
            Some(102)
        );
        assert_eq!(
            crate::placeable_types::animation_of(&index, "statecnt_custom", 1, 0),
            Some(201)
        );
    }
}
