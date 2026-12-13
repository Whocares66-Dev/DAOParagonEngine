//! Capture the running game and write it to a save slot.
mod capture;
mod metadata;

use bevy::ecs::world::World;
use capture::{loaded_base_bytes, loaded_name};
use metadata::prepare;
use paragon_core::world::World as RulesWorld;

#[cfg(feature = "remote")]
pub use capture::save_own_slot;
pub use capture::{
    HeroFolder, PreparedOwnSave, current_hero_folder, finish_prepared_own_save, prepare_own_with_screenshot, save_own,
    save_own_with_screenshot,
};
pub use paragon_data::save::savewrite::{
    Made, PreparedSlotWrite, Target, execute_slot_write, make_new_hero_folder_name, prepare_slot_write, quirks,
    write_slot,
};

/// The running game written as a save of the original: over `base`, else (`base` none, and the game not loaded from a
/// save of the original, or `blank`) over core's blank save.
pub fn save_original(
    world: &World,
    base: Option<&str>,
    slot: Option<&str>,
    name: &str,
    blank: bool,
) -> Result<Made, String> {
    let (mut save, _) = crate::save::capture::save_slots::capture_game(world)?;
    let (base, base_bytes) = match base {
        Some(b) => (Some(b), None),
        None if blank => (None, None),
        // Keep the overlay from an own save, but never inherit its private destination for a profile write.
        None => (
            loaded_name(world).filter(|n| !n.starts_with("own:")),
            loaded_base_bytes(world),
        ),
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
            base_bytes,
            ..Target::default()
        },
    )
}
