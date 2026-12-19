use super::metadata::prepare;
use super::{Made, PreparedSlotWrite, Target, execute_slot_write, new_hero_folder, prepare_slot_write};
use bevy::ecs::world::World;
use paragon_core::gui::panels::saves::slot_folder_of;
use paragon_core::world::World as RulesWorld;
use std::path::PathBuf;
use std::sync::Arc;

/// The hero folder name of the running game: set from the save it was loaded from, or by its first own save, as the
/// `SaveGame`'s wstring at +0x18 is (0x006460E0). A new game has none.
#[derive(bevy::prelude::Resource, Default)]
pub struct HeroFolder(pub Option<String>);

/// The game a save is laid over: the one it was loaded from where that is a save of the original's format (the
/// profile's, or one of Paragon's own written so), so that what the model does not hold rides along from it; else none,
/// and the blank.
fn loaded_base(world: &World) -> Option<&str> {
    loaded_name(world).filter(|n| crate::save::savegame::save_path_in(world, n).is_some())
}

pub(super) fn loaded_name(world: &World) -> Option<&str> {
    world
        .get_resource::<crate::save::savegame::LoadedGame>()
        .map(|l| l.name.as_str())
}

pub(super) fn loaded_base_bytes(world: &World) -> Option<Arc<[u8]>> {
    world
        .get_resource::<crate::save::savegame::LoadedGame>()
        .and_then(|l| l.raw.as_ref().map(|r| Arc::clone(&r.bytes)))
}

/// Captured own-save payload ready to serialize and publish atomically on a background I/O thread.
pub struct PreparedOwnSave {
    write: PreparedSlotWrite,
    saves_dir: Option<PathBuf>,
}

/// Captures world state for an own save on the main thread and returns a [`PreparedOwnSave`] whose
/// `.das` serialization and disk writes can run off-thread via [`finish_prepared_own_save`].
/// New Save has no replacement target. The writer selects its manual slot at publication.
pub fn prepare_own_with_screenshot(
    world: &mut World,
    replace_file: Option<&str>,
    name: &str,
    save_kind: i32,
    screenshot: Option<&[u8]>,
) -> Result<PreparedOwnSave, String> {
    let slot = replace_file
        .map(|file| slot_folder_of(file).ok_or_else(|| format!("{file}: not a slot's name")))
        .transpose()?;
    prepare_own_slot_inner(world, slot.as_deref(), name, save_kind, slot.is_some(), screenshot)
}

/// Executes the off-thread GFF4 serialization, atomic slot publish, and `last_played` update for a
/// [`PreparedOwnSave`].
pub fn finish_prepared_own_save(prepared: PreparedOwnSave) -> Result<Made, String> {
    let made = execute_slot_write(prepared.write)?;
    let load_name = format!("own:{}/{}", made.character, made.slot);
    crate::save::capture::save_slots::remember_played_in(prepared.saves_dir.as_deref(), &load_name);
    Ok(made)
}

/// The running game's assigned hero folder name, if any: `HeroFolder` once assigned (by saving or hero import),
/// else derived from `LoadedGame.name`, else `None` for a new unsaved game.
pub fn current_hero_folder(world: &World) -> Option<String> {
    if let Some(folder) = world.get_resource::<HeroFolder>().and_then(|f| f.0.as_ref()) {
        return Some(folder.clone());
    }
    loaded_name(world).and_then(|name| {
        let name = name.strip_prefix("own:").unwrap_or(name);
        name.split_once(['/', '\\']).map(|(character, _)| character.to_owned())
    })
}

/// The running game saved as Paragon's own `.das` save into Paragon's own characters folder (`Settings::saves_dir`
/// when set, else [`paragon_assets::save::own_characters_dir`]), into `slot` (or the next free manual slot when
/// `None`, always with create-only publication).
#[cfg(feature = "remote")]
pub fn save_own_slot(
    world: &mut World,
    slot: Option<&str>,
    name: &str,
    save_kind: i32,
    replace: bool,
) -> Result<Made, String> {
    let prepared = prepare_own_slot_inner(world, slot, name, save_kind, replace, None)?;
    finish_prepared_own_save(prepared)
}

fn prepare_own_slot_inner(
    world: &mut World,
    slot: Option<&str>,
    name: &str,
    save_kind: i32,
    replace: bool,
    screenshot: Option<&[u8]>,
) -> Result<PreparedOwnSave, String> {
    world.init_resource::<HeroFolder>();
    let (mut save, _) = crate::save::capture::save_slots::capture_saving(world, save_kind)?;
    let meta = prepare(world, &mut save);
    let saves_dir = crate::settings::Settings::in_world(world).saves_dir.clone();
    let root = crate::save::capture::save_slots::own_characters_dir_from(saves_dir.as_deref());
    // CreateSlotFolder (0x006460E0) assigns a name before the write, and the game keeps it even if the write fails.
    if world.resource::<HeroFolder>().0.is_none() {
        let folder = current_hero_folder(world).unwrap_or_else(new_hero_folder(&root, &meta.character));
        world.resource_mut::<HeroFolder>().0 = Some(folder);
    }
    let cosave = crate::mods::cosave::encode_cosave(world);
    let script = RulesWorld::from_ecs(world);
    let deactivating = |id: u32| script.activity(id).is_some_and(|o| o.deactivating);
    let base_bytes = loaded_base_bytes(world);
    let target = Target {
        characters: Some(&root),
        replace,
        hero_folder: world.resource::<HeroFolder>().0.as_deref(),
        objects: Some(script),
        cosave: cosave.as_deref().map(str::as_bytes),
        screenshot,
        base_bytes,
    };
    let write = prepare_slot_write(save, loaded_base(world), slot, name, &deactivating, meta, &target)?;
    Ok(PreparedOwnSave { write, saves_dir })
}
