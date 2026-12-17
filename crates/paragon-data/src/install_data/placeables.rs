//! Placeable state controllers and use points.

use super::{RowSlots, row_slot};
use crate::tables::{self, File};
use paragon_assets::{GdaTables, Index};
use paragon_core::math::Vec3;
use paragon_formats::gda;
use std::sync::{Arc, LazyLock};

#[derive(Default)]
struct StateControllers(RowSlots<Option<Arc<File>>>);

/// Each model read, by its name (lower case): its use points and its bounding box.
#[derive(Default)]
struct ModelCache(std::sync::Mutex<std::collections::HashMap<String, Arc<std::sync::OnceLock<ModelOf>>>>);

/// A placeable model's use points, placed by core's rule, and its bounding box.
type ModelOf = (Vec<Vec3>, Option<[Vec3; 2]>);

/// A placeable state controller's row (`PlaceableStateTable::GetBlockVis` 0x00A3BAC0 is its BlockVis; the table by
/// name is `PlaceableStateTableCache::Acquire` 0x00A3BE40): placeable_types' StateController names the table
/// (statecnt_door, ...), read by its file as the exe reads it by name.
///
/// Perception asks this of every door in each sight test. Keep the controller file by appearance and read only the
/// columns the rule consumes.
pub(super) fn placeable_state(install: &Index, tables: &GdaTables, appearance: i32, state: i32) -> Option<[i32; 7]> {
    static CONTROLLER: LazyLock<u32> = LazyLock::new(|| gda::hash("StateController"));
    static COLUMNS: LazyLock<[u32; 7]> = LazyLock::new(|| {
        [
            "Action0",
            "Success0",
            "Success0a",
            "Action1",
            "Success1",
            "Success1a",
            "BlockVis",
        ]
        .map(gda::hash)
    });
    let controllers = install.kept(StateControllers::default);
    let slot = row_slot(&controllers.0, appearance);
    let file = slot.get_or_init(|| {
        let mut name = tables::worksheet_cell_in(tables, install, 93, appearance, *CONTROLLER)?.into_text()?;
        name.make_ascii_lowercase();
        File::gda(install, &name)
    });
    let cells = file.as_ref()?.row_cells(state, &COLUMNS)?;
    let [action0, success0, alternate0, action1, success1, alternate1, block_vis] =
        cells.map(|cell| cell?.number().map(|n| n as i32));
    Some([
        action0?,
        success0?,
        alternate0?,
        action1?,
        success1?,
        alternate1?,
        block_vis.unwrap_or(0),
    ])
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
