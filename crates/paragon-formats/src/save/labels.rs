//! The numeric labels of a saved game's struct templates (`.das`, `SAVE`) and metadata (`.das.met`, `SVMT`), one
//! constant each, named as DAOLib's `dev/gff4_fields.csv` names them without their `"Savegame"` prefix.
//!
//! The `.das` save labels are written by `tools/save_labels.py`, partitioned by field-ID range into four submodules;
//! the `.das.met` (`SVMT`) metadata labels live in `meta`.

mod area_and_objects;
mod character;
mod journal_and_runtime;
mod meta;
mod worldmap_and_story;

pub use area_and_objects::*;
pub use character::*;
pub use journal_and_runtime::*;
pub use meta::*;
pub use worldmap_and_story::*;
