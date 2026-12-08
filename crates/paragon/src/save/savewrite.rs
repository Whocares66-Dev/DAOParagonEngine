//! Paragon's game written as a saved game of the original (issue #20): capture.rs's model laid over the file of a save
//! of the original (`paragon_assets::save::Save::write_original`, DAOLib's core `savegame::Write`, #221), into a new slot
//! folder of the same character in the profile, with its metadata and picture, so the game loads it. Never over a
//! slot that exists: the slot is made new or the write is refused.
//!
//! The mapping from the model to core's fields is the shim's (native/save_write.inc); the engine's own write quirks
//! (DAOLib dev/SAVE_WRITER.md, section C) that depend on Paragon's state are here, in [`quirks`], in one place: a tag
//! equal to the template is saved as "" and an object is saved active only if it is not deactivating. Made ammunition
//! (ItemData.made) is not in the model capture.rs builds, so it is not written.
//!
//! What the typed writer does not carry is written over its bytes in Rust (paragon-data): the placeables' structs by
//! their class, the creatures' looping animations, and the story so far (16008), Paragon's own writer of a part of the
//! `.das` (paragon-formats' `save::story`), the first step of moving the save's writing off the shim.

mod capture;
mod metadata;
mod model;
mod slot;

#[cfg(test)]
mod tests;

use bevy::ecs::world::World;
use capture::loaded_name;
use metadata::prepare;
use paragon_core::world::World as RulesWorld;

pub use capture::{HeroFolder, save_own};
pub use model::quirks;
pub(crate) use model::with_areas;
pub use slot::{Made, Target, make_new_hero_folder_name, write_slot};

/// The running game written as a save of the original: over `base`, else (`base` none, and the game not loaded from a
/// save of the original, or `blank`) over core's blank save.
#[cfg_attr(not(feature = "remote"), expect(dead_code, reason = "entry point for remote saves"))]
pub fn save_original(
    world: &World,
    base: Option<&str>,
    slot: Option<&str>,
    name: &str,
    blank: bool,
) -> Result<Made, String> {
    let (mut save, _) = crate::save::capture::save_slots::capture_game(world)?;
    let base = match base {
        Some(b) => Some(b),
        None if blank => None,
        None => loaded_name(world),
    };
    let meta = prepare(world, &mut save);
    let script = RulesWorld::from_ecs(world);
    let deactivating = |id: u32| script.activity(id).is_some_and(|o| o.deactivating);
    write_slot(
        save,
        base,
        slot,
        name,
        &deactivating,
        meta,
        &Target {
            objects: Some(script),
            ..Target::default()
        },
    )
}
