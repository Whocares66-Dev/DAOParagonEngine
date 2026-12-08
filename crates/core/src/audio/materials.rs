//! What a creature's sounds are made of, and the event each of its clips' sound events names in the sound tables
//! (DAOLib dev/AUDIO.md, section 8): the materials `CCCreature::SetSoundMaterials` (0x006A0910) keeps, the labels the
//! hit tables are read by, and the table, row and column of each event `CCCreature::PlayAnimationEventSound`
//! (0x006B6290) plays. The host reads the cells ([`Data`]) and plays what these name.

use crate::world::game::Data;

mod appearance;
mod clip_sounds;
mod impacts;

pub use appearance::{Materials, set_sound_materials};
pub use clip_sounds::{
    SCUFF_MARK, bodyfall, foley, footstep, placeable_sound, steps_take_new_instances, surface_of, vegetation,
    vegetation_of, weapon_action,
};
pub use impacts::{EVENT_CAST, EVENT_IMPACT, hit, impact_armour_label, play_impact_sound, wall_impact};

/// The table number [`Data`]'s reads take for a table named by its file (`GetM2DA*`'s -1).
const BY_FILE: i32 = -1;

/// The label `PlayImpactSound` uses for an empty or "INVALID" one (the string at 0x006A0341).
const UNKNOWN_LABEL: &str = "Unknown";

/// A table's cell as text, trimmed; none when it is missing, not text, or empty.
pub fn cell_text(data: &dyn Data, table: &str, row: i32, column: &str) -> Option<String> {
    trim_owned(data.m2da_string(BY_FILE, column, row, table)?, char::is_whitespace)
}

/// Trim a table's owned string in place so the returned value can reuse its buffer.
fn trim_owned(mut text: String, matches: impl Fn(char) -> bool + Copy) -> Option<String> {
    let start = text.len() - text.trim_start_matches(matches).len();
    let end = text.trim_end_matches(matches).len();
    if start >= end {
        return None;
    }
    text.truncate(end);
    text.replace_range(..start, "");
    Some(text)
}

fn trim_label(text: String) -> Option<String> {
    trim_owned(text, |c| crate::SPACE_AND_TAB.contains(&c))
}

fn cell_int(data: &dyn Data, table: &str, row: i32, column: &str) -> Option<i32> {
    data.m2da_int(BY_FILE, column, row, table)
}

#[cfg(test)]
mod tests;
