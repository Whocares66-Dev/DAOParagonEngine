//! The saves made: a game captured and written to a slot, the autosave, the last played game remembered.

use crate::save::capture::audio_state::AudioNow;
use crate::save::capture::game_record::capture_of_kind;
use crate::save::capture::{save_file, saves_dir, write};
use crate::save::savegame;
use bevy::prelude::*;
use daolib_sys::save::{Save, SavedCreature};
use paragon_core::gui::panels::saves::{autosave_name, post_campaign_name};
use std::path::PathBuf;

/// The running game as a save (the model), with the save it was loaded from if there was one.
/// Whether a save may be taken is not asked here but where it is asked for (`saving::ask`, `screens::save_allowed`: the
/// handler 0x006D1C60 gates the message, and the write runs later in the loading mode, whose flag is off).
pub fn capture_game(world: &bevy::ecs::world::World) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    capture_any(world, paragon_core::game_modes::screens::SAVE_KIND_MANUAL)
}

/// The running game as a save of the proxy's kind `save_kind`, whatever the mode (the gate is `saving::ask`'s).
pub fn capture_any(
    world: &bevy::ecs::world::World,
    save_kind: i32,
) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    let script = world.resource::<crate::scripting::ScriptWorld>();
    let base = world.get_resource::<savegame::LoadedGame>().map(|l| l.save.clone());
    let fixtures = world
        .get_resource::<crate::world::area::Fixtures>()
        .cloned()
        .unwrap_or_default();
    let tree = world.get_resource::<savegame::SaveTree>().cloned().unwrap_or_default();
    let live = crate::scripting::commands::live_of(world);
    let install = world.get_resource::<crate::world::level::Install>();
    let data = install.map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    let mut save = capture_of_kind(
        &script.0,
        base.as_deref(),
        &tree,
        &fixtures,
        &live,
        save_kind,
        data.as_ref().map(|d| d as &dyn paragon_core::world::game::Data),
    )?;
    // The sound objects and audio regions, which the audio host holds (the shown area's; the others of the list in memory are
    // their loads', and those of other lists the tree's).
    if let Some(audio) = AudioNow::of(world) {
        save.areas.iter_mut().for_each(|a| audio.apply(a));
    }
    if let Some(kept) = world.get_resource::<crate::world::area::KeptAreas>() {
        let shown = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
        for (id, k) in kept.0.iter().filter(|(id, _)| Some(**id) != shown) {
            let audio = AudioNow::of_kept(world, k);
            for a in save.areas.iter_mut().filter(|a| a.id == *id) {
                audio.apply(a);
                // The rooms seen in it when it was last shown.
                if !k.rooms_viewed.is_empty() {
                    a.rooms_viewed.clone_from(&k.rooms_viewed);
                }
            }
        }
    }
    // The ambient dialogue manager's barks (list 16530), which live with the dialogue's entities.
    save.campaign.ambient_dialogs = crate::conversation::dialogue::barks::saved_barks(world);
    if let Some(install) = world.get_resource::<crate::world::level::Install>() {
        split_save_abilities(&mut save, &install.0);
    }
    Ok((save, base))
}

/// The running game as the loading mode's worker saves it (`GameModeLoading::Worker` 0x006C6520): [`capture_any`], with the
/// hero's record at the place and turn the worker's state 5 writes it with
/// (`paragon_core::world::transition::game_mode_loading_worker_hero_place`: a post-campaign save's are the table's). The state's
/// move of the hero there and back is made first: it leaves the world as it was but for the events it queues, which the
/// engine's later state 7 writes too, and what the states before it write (the module's entry, the areas, the party) is
/// of the hero where it stands, as it does again by then.
pub fn capture_saving(
    world: &mut bevy::ecs::world::World,
    save_kind: i32,
) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    let place = worker_hero_place(world, save_kind);
    let (mut save, base) = capture_any(world, save_kind)?;
    if let Some((position, orientation)) = place {
        save.hero.position = position;
        save.hero.orientation = orientation;
    }
    Ok((save, base))
}

/// The worker's state 5 over the app's script world, with the install's tables; none without an install (no table).
fn worker_hero_place(world: &mut bevy::ecs::world::World, save_kind: i32) -> Option<([f32; 3], [f32; 4])> {
    use crate::scripting::{ScriptCache, ScriptWorld};
    use bevy::prelude::Mut;
    if !world.contains_resource::<ScriptWorld>() || !world.contains_resource::<ScriptCache>() {
        return None;
    }
    world.resource_scope(|world, mut script: Mut<ScriptWorld>| {
        world.resource_scope(|world, mut cache: Mut<ScriptCache>| {
            let install = world.get_resource::<crate::world::level::Install>()?;
            crate::scripting::with_functions(&mut script, &install.0, &mut cache, None, |f| {
                paragon_core::world::transition::game_mode_loading_worker_hero_place(f, save_kind)
            })
        })
    })
}

/// [`split_abilities`] over every creature of a save, by the install's abi_base.
pub fn split_save_abilities(save: &mut Save, install: &daolib_sys::Index) {
    let areas = save.areas.iter_mut().flat_map(|a| a.creatures.iter_mut());
    let creatures = areas
        .chain(save.party.pool.iter_mut())
        .chain(std::iter::once(&mut save.hero));
    split_abilities(creatures, &|a| {
        install
            .worksheet_cell(1, a, "AbilityType")
            .ok()
            .and_then(|c| c.number())
            .map(|n| n as i32)
    });
}

/// Each creature's abilities into the three lists a save keeps, by abi_base's AbilityType: talents 16306, spells 16305 and
/// skills 16307 (the writer's lists, `CCCreatureStats::WriteToSave` 0x0071EDC0's mirror, SAVE_WRITER.md), each in the order
/// given (`AddAbility` 0x0071EAC0 appends to its type's vector). An item's ability (type 4) is not saved: the item gives
/// it again; one with no row is in none (`AddAbility` returns before the add).
fn split_abilities<'a>(creatures: impl Iterator<Item = &'a mut SavedCreature>, type_of: &dyn Fn(i32) -> Option<i32>) {
    use paragon_core::game::combat::abilities::{
        Abilities, SKILL as SKILL_ABILITY, SPELL as SPELL_ABILITY, TALENT as TALENT_ABILITY,
    };
    for c in creatures {
        let mut all = Abilities::default();
        all.extend(std::mem::take(&mut c.talents));
        c.talents = all.of_type(TALENT_ABILITY, type_of);
        c.spells = all.of_type(SPELL_ABILITY, type_of);
        c.skills = all.of_type(SKILL_ABILITY, type_of);
    }
}

/// The running game saved under `name` (a file of Paragon's saves folder); its path.
pub fn save_game(world: &mut bevy::ecs::world::World, name: &str) -> Result<PathBuf, String> {
    let (save, _) = capture_game(world)?;
    write_named(&save, name)
}

/// The running game saved under `name` as a save of the proxy's kind `save_kind`, whatever the mode ([`capture_any`]); its
/// path.
pub fn save_game_any(world: &mut bevy::ecs::world::World, name: &str, save_kind: i32) -> Result<PathBuf, String> {
    let (save, _) = capture_saving(world, save_kind)?;
    write_named(&save, name)
}

fn write_named(save: &Save, name: &str) -> Result<PathBuf, String> {
    let path = save_file(name);
    write(save, &path)?;
    remember_played(&format!("paragon:{name}"));
    Ok(path)
}

/// SaveGamePostCampaign's request (script command 832, kind 3), answered as the proxy does (`HandleMessage_SaveGameMessage`
/// 0x006D1C60, whose BeginSave call is 0x006D1E0C): the save at slot 1, no name
/// ([`autosave`] is the kind 1's). The save itself is the loading mode's, under the Saving scene (saving.rs).
pub fn post_campaign_save(world: &mut bevy::ecs::world::World) {
    let asked = world
        .get_resource_mut::<crate::scripting::ScriptWorld>()
        .is_some_and(|mut w| paragon_core::gui::interface_queues::take_post_campaign_save(&mut w.0));
    if !asked {
        return;
    }
    let character = {
        let w = &world.resource::<crate::scripting::ScriptWorld>().0;
        w.get(w.hero())
            .map(|h| h.strings.get("name").cloned().unwrap_or_else(|| h.tag.clone()))
            .unwrap_or_default()
    };
    if world.get_resource::<crate::save::saving::Saving>().is_some() {
        // SaveGameMessage slot -1, kind 3 (`case 3` of 0x006D1C60); the proxy's +0x9C as its listing leaves it, the one slot.
        crate::save::saving::ask(
            world,
            paragon_core::game_modes::screens::SAVE_KIND_POST_CAMPAIGN,
            -1,
            paragon_core::game_modes::screens::SINGLE_SAVE_SLOT,
            |_| post_campaign_name(&character),
            String::new(),
        );
    }
}

/// The slot a character's next autosave takes, as the proxy computes it (0x006D1C60 → 0x006D15D0 → 0x006D1160 →
/// 0x006D0A50, into +0x7C): the first free slot of 1 to 4, else the oldest autosave's (the list at +0x134 sorted newest
/// first by the `.das` time; here the file's). `file` names a save's file ([`save_file`]).
pub fn autosave_slot(character: &str, file: impl Fn(&str) -> PathBuf) -> u32 {
    paragon_core::gui::panels::saves::autosave_slot_of(|n| {
        std::fs::metadata(file(&autosave_name(character, n)))
            .and_then(|m| m.modified())
            .ok()
    })
}

/// DoAutoSave's request (script command 513, DAOLib dev/script_commands/players.md): with the options' `AutoSave` on, the
/// engine sends the save proxy a SaveGameMessage of slot -1 (the proxy chooses) and kind 1, an autosave with no name. The
/// mode controller's check (0x006CB740) is made as the script asks (`paragon_core::interface::may_autosave`: refused
/// only around loading), and the proxy's +0x5C (GM_DEAD's) does not gate it. The slot is the character's first free of
/// four, else its oldest ([`autosave_slot`]), chosen as the message is handled, loaded with `paragon:<name>`. The option
/// is read from the game's ini when asked for. The save itself is the loading mode's, under the Saving scene (saving.rs);
/// beside it go the sidecar the load list reads (`gui_saves::write_meta`, with no name: the engine's autosave has none,
/// so the list shows `Auto-save (<n>) - <area>`) and the picture.
pub fn autosave(world: &mut bevy::ecs::world::World) {
    let asked = world
        .get_resource_mut::<crate::scripting::ScriptWorld>()
        .is_some_and(|mut w| paragon_core::gui::interface_queues::take_autosave(&mut w.0));
    if !asked || crate::ui::options::load().number("GameOptions.AutoSave") == 0.0 {
        return;
    }
    let character = {
        let w = &world.resource::<crate::scripting::ScriptWorld>().0;
        w.get(w.hero())
            .map(|h| h.strings.get("name").cloned().unwrap_or_else(|| h.tag.clone()))
            .unwrap_or_default()
    };
    // The slot's file by its stem, in the format saves are written in now (saving.rs).
    let file = |stem: &str| {
        if crate::save::saving::json_format() {
            save_file(stem)
        } else {
            paragon_core::gui::panels::saves::slot_folder_of(stem)
                .and_then(|slot| {
                    daolib_sys::save::find_save(&format!(
                        "own:{}/{slot}",
                        paragon_core::gui::panels::saves::hero_folder(&character)
                    ))
                })
                .unwrap_or_default()
        }
    };
    // The proxy's +0x7C as its listing leaves it (0x006D0A50).
    let slot = autosave_slot(&character, file) as i32;
    if world.get_resource::<crate::save::saving::Saving>().is_some() {
        crate::save::saving::ask(
            world,
            paragon_core::game_modes::screens::SAVE_KIND_AUTO,
            -1,
            slot,
            |slot| autosave_name(&character, slot as u32),
            String::new(),
        );
    }
}

/// Where the last game saved or loaded is kept: the engine's client option LastPlayedGame (DragonAge.ini's GameOptions, set on
/// every save and every load, 0x00646622, 0x00645799, through `SetLastPlayedGame` 0x006CB8D0; DAOLib SAVES.md:247), whatever asked for it (a screen, a script, the
/// remote control). The game's ini is never written, so Paragon's is a file of its own beside its saves (a test's
/// PARAGON_SAVES keeps its own), holding a load name (`<character>/<slot>`, or `paragon:<name>`).
pub fn last_played_file() -> PathBuf {
    saves_dir().join("last_played")
}

/// A game saved or loaded becomes the last played (the save's and the load's own step, as the engine's):
/// [`set_last_played_game`] on Paragon's own file, a failure logged and the save or load carried on.
pub fn remember_played(load: &str) {
    if let Err(e) = set_last_played_game(&last_played_file(), load) {
        bevy::log::warn!("last played: {e}");
    }
}

/// `CClientOptions::SetLastPlayedGame` (0x006CB8D0): `load` becomes the last played game kept in `file`
/// ([`last_played_file`]), whole and in place of the one before it (the option's own setter, slot +0x54 of the
/// `ClientOptions`' +0x1A0, the CALL at 0x006CB8EF), and is on disk as the call returns (`SaveToDragonAgeIni` 0x005E6280
/// at 0x006CB8F3): the file's folder is made where it is not there yet. An error where the file is not written.
///
/// Not followed: the value is Paragon's load name (`<character>/<slot>`, `own:` or `paragon:`), not the exe's
/// savegame.das path: its one reader, the resume lookup (`ui::saves::last_played`), takes the load name first and the
/// game's LastPlayedGame path after it.
///
/// Not ported:
/// - The skip where there are no client options (`g_ClientOptions` 0x00C32938 null, 0x006CB8D7): the callers are
///   `SaveGame::Read` (0x00645799) and `SaveGame::Write` (0x00646622), which run in play, after start-up has made them.
/// - The rest of `SaveToDragonAgeIni`: the whole DragonAge.ini rewritten, pending video choices applied first
///   (0x005E62B2). Paragon never writes the game's ini, and the video choices are pending only while the options screen
///   is open, where no save or load runs.
/// - `CopyToSaved(true)` (0x005E4880 at 0x006CB8FC), the live options copied into the saved set: outside the options
///   screen the two are already equal (`paragon_core::gui::panels::options::Options::commit`, `revert`), and the last played
///   is read from the file, not from the saved set.
pub fn set_last_played_game(file: &std::path::Path, load: &str) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(file, load)
}

#[cfg(test)]
mod tests {

    use super::*;

    /// A folder of the test's own for a last-played file, not made yet.
    fn last_played_test_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("paragon-last-played-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// `CClientOptions::SetLastPlayedGame` (0x006CB8D0) hands the value to the option's setter as it is (0x006CB8EF): what
    /// is kept is the string given, whole.
    #[test]
    fn set_last_played_game_0x006cb8d0_keeps_the_value_given_whole() {
        let dir = last_played_test_dir("whole");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("last_played");
        let set = set_last_played_game(&file, "own:Hero Of Ferelden/Slot_4");
        let kept = std::fs::read_to_string(&file);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(set.is_ok());
        assert_eq!(kept.unwrap(), "own:Hero Of Ferelden/Slot_4");
    }

    /// The setter assigns (0x006CB8EF): a later game saved or loaded takes the place of the one before it, none of the
    /// earlier value left, a shorter one after a longer one too.
    #[test]
    fn set_last_played_game_0x006cb8d0_a_later_value_replaces_the_earlier() {
        let dir = last_played_test_dir("replace");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("last_played");
        set_last_played_game(&file, "own:Hero Of Ferelden/AutoSave_2").unwrap();
        set_last_played_game(&file, "paragon:a").unwrap();
        let kept = std::fs::read_to_string(&file);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(kept.unwrap(), "paragon:a");
    }

    /// The value is on disk as the call returns (`SaveToDragonAgeIni` at 0x006CB8F3): the store is made where it is not
    /// there yet, and a write that cannot be made is answered as an error.
    #[test]
    fn set_last_played_game_0x006cb8d0_is_on_disk_as_it_returns() {
        let dir = last_played_test_dir("disk");
        // The folder is not there yet: it is made with the file.
        let file = dir.join("saves").join("last_played");
        let set = set_last_played_game(&file, "Hero/Slot_1");
        let kept = std::fs::read_to_string(&file);
        // A file stands where the folder would be: nothing can be written under it.
        let blocked = set_last_played_game(&file.join("last_played"), "Hero/Slot_1");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(set.is_ok());
        assert_eq!(kept.unwrap(), "Hero/Slot_1");
        assert!(blocked.is_err());
    }

    /// The abilities in the order given become the talent, spell and skill lists, each in its order; an item's ability and
    /// one with no row are in none.
    #[test]
    fn abilities_split_into_the_three_lists() {
        let kind = |a: i32| match a {
            100 | 200 | 300 => Some(1),
            1000 | 2000 => Some(2),
            600 => Some(3),
            700 => Some(4),
            _ => None,
        };
        let mut c = SavedCreature {
            talents: vec![300, 1000, 100, 700, 600, 2000, 200, 9],
            ..Default::default()
        };
        split_abilities(std::iter::once(&mut c), &kind);
        assert_eq!(c.talents, [300, 100, 200]);
        assert_eq!(c.spells, [1000, 2000]);
        assert_eq!(c.skills, [600]);
    }

    /// A character's autosaves fill slots 1 to 4, then the oldest is taken (players.md "The slot and the gates"); another
    /// character's are its own.
    #[test]
    fn autosaves_fill_four_slots_then_take_the_oldest() {
        let dir = std::env::temp_dir().join(format!("paragon-autosave-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str| dir.join(format!("{name}.json"));
        let write = |n: u32, age: u64| {
            let f = std::fs::File::create(file(&autosave_name("Hero", n))).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age))
                .unwrap();
        };
        assert_eq!(autosave_slot("Hero", file), 1);
        write(1, 400);
        write(2, 300);
        assert_eq!(autosave_slot("Hero", file), 3);
        write(3, 200);
        write(4, 100);
        assert_eq!(autosave_slot("Hero", file), 1);
        write(1, 0);
        assert_eq!(autosave_slot("Hero", file), 2);
        assert_eq!(autosave_slot("Other", file), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
