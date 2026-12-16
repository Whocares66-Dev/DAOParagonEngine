//! The area map as the movies read it (`MapView`), the minimap's rim (`ClampToMapRadius` 0x0060BDE0) and the creatures
//! the maps list (`CCParty::UpdateHostileIndicators` 0x00633E10). Moved from the app's ui/map.rs (#392).

mod area;
mod creatures;
mod pins;
mod view;

pub use area::{
    AreaMap, MMI_LOWER_LEFT, MMI_TEXTURE_COORDS, MMI_UPPER_RIGHT, MiniMapInfo, area_load_minimap, layout_bounds,
};
pub use creatures::{
    Built, MAP_ON_SHOW_DT, SharedMapBatches, camera_orientation, clamp_to_map_radius, map_creatures,
    shared_map_batch_due, update_map_icon_position, update_shared_map_creatures,
};
pub use pins::{destination_tip, pins, plot_pin_area, rebuild_plot_destinations, update_map_note_list};
pub use view::{
    DestinationView, MapCreatureInfo, MapObject, MapView, NoteView, PendingTarget, PendingTargetKind, message_with,
    show_all_labels,
};

#[cfg(test)]
mod framing_tests;
#[cfg(test)]
mod show_all_labels_tests;
