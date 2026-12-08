//! When a creature has its stats floaty (the name plate with its health bar): the test
//! `CCCreature::UpdateInteractionMarker` (0x006A52C0) makes each explore frame, with the slots it asks of the creature
//! (0x006A52EA, 0x006A5309, 0x006A5319, 0x006A5329, 0x006A5351). The app gathers what it reads; the rule is here.

mod plate;
mod presentation;
mod visibility;

pub use plate::{StatsFlagInputs, StatsNumbers, class_has_mana, stats_flags, stats_floaty_name, stats_floaty_numbers};
pub use presentation::{
    APPEARANCE_HEIGHT, ARROW_OTHER, ARROW_PARTY, arrow_kind_and_shows, creature_height, distance_scale, near_alpha,
    plot_icon,
};
pub use visibility::{StatsInputs, creature_stats_floaty, is_object_near_camera_focus, is_pickable};
