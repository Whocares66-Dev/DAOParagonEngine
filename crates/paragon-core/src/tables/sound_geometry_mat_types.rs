//! sound_geometry_mat_types: the sound material names for surfaces.

use super::table;

table! { sound_geometry_mat_types = 156 {
    /// Projectile wall impacts skip a missing surface label (0x005BCAB0).
    label: Text "Label" via file, absent by reader;
} }
