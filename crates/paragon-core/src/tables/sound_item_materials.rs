//! sound_item_materials (m2da_base 153): the sound material names.

use super::table;

table! { sound_item_materials = 153 {
    /// `CCPlaceable::PlayImpactSound` 0x0074C110 skips a missing label. Creature impacts use Unknown.
    label: Text "Label" 0xB49CA166 via file, absent by reader;
} }
