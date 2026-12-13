//! Collect live areas and carry forward areas held only in the save tree.

use super::retained::keep_area_poses;
use crate::save::capture::{area_record::area_of, audio_state::keep_audio};
use crate::save::{savecommand::Live, savegame::SaveTree};
use paragon_core::world::World;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use paragon_formats::save::SavedArea;

pub(super) fn capture_areas(
    world: &World,
    tree: &SaveTree,
    fixtures: &crate::save::area::Fixtures,
    live: Live<'_>,
    from_save: bool,
) -> Vec<SavedArea> {
    // The areas the script world has objects of: each as a saved struct, the list's in its order (`WriteNextAreaToSave`
    // 0x006FA5C0, the worker's step 3), any other by id; the base's others kept.
    let mut area_objects = paragon_core::world::transition::areas_in_list_order(world);
    let listed = area_objects.len();
    let ecs = world.ecs();
    for (id, entity) in ecs.resource::<Objects>().iter() {
        if ecs.get::<Object>(entity).is_some_and(|o| o.kind == ObjectType::Area)
            && !area_objects[..listed].contains(&id)
        {
            area_objects.push(id);
        }
    }
    let mut areas: Vec<SavedArea> = area_objects
        .into_iter()
        .filter_map(|id| {
            let mut a = area_of(world, id, fixtures, live)?;
            if (from_save || !a.whole)
                && let Some(before) = tree.area_ref(&a.tag)
            {
                if !a.whole {
                    keep_audio(&mut a, before);
                }
                if from_save {
                    keep_area_poses(&mut a, before);
                }
            }
            Some(a)
        })
        .collect();
    // The areas not loaded are the tree's: those left, and those of the save the game came from.
    for tag in tree.tags() {
        if !areas.iter().any(|a| a.tag.eq_ignore_ascii_case(&tag))
            && let Some(before) = tree.area_ref(&tag)
        {
            let mut area = before.clone();
            // Duplicate IDs still match the first record, even in an area carried forward from the tree.
            if from_save {
                keep_area_poses(&mut area, before);
            }
            areas.push(area);
        }
    }
    areas
}
