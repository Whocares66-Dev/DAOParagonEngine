//! Live area resources and arrival preparation.
use bevy::ecs::{entity_disabling::Disabled, query::Allow};
use bevy::prelude::*;
use paragon_core::gui::Interface;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

pub use paragon_data::save::area::*;

/// The areas of the list in memory (`CSAreaList`, module +0x2CC), by area object: each as its load read it (its file,
/// with what the save tree kept laid over) and the outlines of its script triggers by their objects (the rooms seen in
/// it are the area's own, core's `World::rooms_ever_seen`). Every area of the list is built at the list's load
/// (`CSAreaList::LoadAreas` 0x006FABB0) and kept until the list is dropped (`CSAreaList::~CSAreaList` 0x006FBEE0), so
/// an area entered again within the list is shown from its objects as they are, not built again.
#[derive(Resource, Default)]
pub struct KeptAreas(pub std::collections::HashMap<u32, KeptArea>);

/// Resolve an arrival from the areas in memory, the saved area, or its templates, in that order.
pub(super) fn prepare_arrival(
    In(mut area): In<Area>,
    interface: Res<Interface>,
    table: Res<Objects>,
    objects: Query<&Object, Allow<Disabled>>,
    kept: Res<KeptAreas>,
    saves: Res<crate::save::savegame::SaveTree>,
) -> Area {
    // The object table walks in id order, so the first matching area has the lowest id.
    let existing = table.iter().find(|&(_, entity)| {
        objects
            .get(entity)
            .is_ok_and(|object| object.kind == ObjectType::Area && object.tag.eq_ignore_ascii_case(&area.tag))
    });
    if let Some(kept) = existing.and_then(|(id, _)| kept.0.get(&id)) {
        info!("area {} entered as the list in memory keeps it", kept.area.tag);
        return kept.area.clone();
    }
    let detail = interface.graphics_detail_level;
    if let Some(saved) = saves.area(&area.tag) {
        crate::save::savegame::area_overlay::overlay_area(&mut area, &saved, detail);
        area.saved_file = saves.raw_file().cloned();
        info!("area {} built from the save tree", area.tag);
    } else {
        area.select_creatures(detail);
    }
    area
}

/// One area of the list in memory ([`KeptAreas`]).
pub struct KeptArea {
    pub area: Area,
    /// Its script triggers' outlines, by their objects: the regions a creature is sought in (`World::trigger_outline`)
    /// while it is shown.
    pub outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>,
    /// The objects its load made of its own sound list (`area.sounds`), in the list's order: what the scripts' sound
    /// commands change and a save writes Active and the id from (`CCArea::ReadSoundList` 0x0067DA40).
    pub sounds: Vec<u32>,
}
