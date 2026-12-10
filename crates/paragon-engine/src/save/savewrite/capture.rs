use super::metadata::prepare;
use super::{Made, Target, make_new_hero_folder_name, write_slot};
use bevy::ecs::world::World;
use paragon_assets::save::find_save;
use paragon_core::gui::panels::saves::slot_folder_of;
use paragon_core::world::World as RulesWorld;

/// The hero folder name of the running game: set from the save it was loaded from, or by its first own save, as the
/// `SaveGame`'s wstring at +0x18 is (0x006460E0). A new game has none.
#[derive(bevy::prelude::Resource, Default)]
pub struct HeroFolder(pub Option<String>);

/// The game a save is laid over: the one it was loaded from where that is a save of the original's format (the
/// profile's, or one of Paragon's own written so), so that what the model does not hold rides along from it; else none,
/// and the blank.
fn loaded_base(world: &World) -> Option<&str> {
    loaded_name(world).filter(|n| find_save(n).is_some())
}

pub(super) fn loaded_name(world: &World) -> Option<&str> {
    world
        .get_resource::<crate::save::savegame::LoadedGame>()
        .map(|l| l.name.as_str())
}

/// The running game saved as Paragon's own `.das` save into [`paragon_assets::save::own_characters_dir`]: the
/// engine's slot folder for the stem `file` ([`slot_folder_of`]: `Slot_<n>`, `AutoSave_<n>`, `QuickSave_<n>`),
/// written over if it is there, with its `.das.met`. Laid over the `.das` the game was loaded from if present;
/// else over core's blank. `save_kind`: the proxy's kind of the save, whatever the mode (`capture_saving`).
pub fn save_own(world: &mut World, file: &str, name: &str, save_kind: i32) -> Result<Made, String> {
    let slot = slot_folder_of(file).ok_or_else(|| format!("{file}: not a slot's name"))?;
    save_own_slot(world, Some(&slot), name, save_kind, true)
}

/// The running game saved as Paragon's own `.das` save into [`paragon_assets::save::own_characters_dir`], into
/// `slot` (or the next free manual slot when `None`).
pub fn save_own_slot(
    world: &mut World,
    slot: Option<&str>,
    name: &str,
    save_kind: i32,
    replace: bool,
) -> Result<Made, String> {
    world.init_resource::<HeroFolder>();
    let (mut save, _) = crate::save::capture::save_slots::capture_saving(world, save_kind)?;
    let meta = prepare(world, &mut save);
    let root = paragon_assets::save::own_characters_dir();
    // CreateSlotFolder (0x006460E0) assigns a name before the write, and the game keeps it even if the write fails.
    if world.resource::<HeroFolder>().0.is_none() {
        let folder = loaded_name(world)
            .and_then(|name| {
                let name = name.strip_prefix("own:").unwrap_or(name);
                name.split_once(['/', '\\']).map(|(character, _)| character)
            })
            .map_or_else(|| make_new_hero_folder_name(&root, &meta.character), str::to_owned);
        world.resource_mut::<HeroFolder>().0 = Some(folder);
    }
    let script = RulesWorld::from_ecs(world);
    let deactivating = |id: u32| script.activity(id).is_some_and(|o| o.deactivating);
    let target = Target {
        characters: Some(&root),
        replace,
        hero_folder: world.resource::<HeroFolder>().0.as_deref(),
        objects: Some(script),
    };
    let made = write_slot(save, loaded_base(world), slot, name, &deactivating, meta, &target)?;
    crate::save::capture::save_slots::remember_played(&format!("own:{}/{}", made.character, made.slot));
    Ok(made)
}
