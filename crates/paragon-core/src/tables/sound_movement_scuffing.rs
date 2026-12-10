//! sound_movement_scuffing: the scuff events for each surface.

use super::table;

table! { sound_movement_scuffing = 149 {
    /// A scuff clip plays no event when the surface has no scuff sound.
    scuffing_sound: Text "ScuffingSound" via file, absent by reader;
} }
