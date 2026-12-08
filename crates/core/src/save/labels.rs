//! The labels of the save's struct templates, one constant each, named as DAOLib's dev/gff4_fields.csv names
//! them without their "Savegame" prefix: what a record's declaration names a saved field by.
//! Derived from tools/save_labels.py (DAOLib 30584339, 433 labels), partitioned by field-ID range into submodules.

mod area_and_objects;
mod character;
mod journal_and_runtime;
mod worldmap_and_story;

pub use area_and_objects::*;
pub use character::*;
pub use journal_and_runtime::*;
pub use worldmap_and_story::*;
