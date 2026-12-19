//! The saves made: a game captured, the autosave and post-campaign save triggers, and the last played game remembered.

use crate::save::capture::audio_state;
use crate::save::capture::game_record::capture_of_kind;
use crate::save::savegame;
use crate::scripting::install_data::{InstallData, as_data};
use bevy::prelude::*;
use paragon_core::gui::Interface;
use paragon_core::gui::panels::saves::{autosave_name, autosave_slot_of, post_campaign_name, slot_prefix};
use paragon_core::world::World as RulesWorld;
pub use paragon_data::save::capture::save_slots::{last_played_file, set_last_played_game};
use paragon_formats::save::Save;

/// The running game as a save (the model), with the save it was loaded from if there was one.
/// Whether a save may be taken is not asked here but where it is asked for (`saving::ask`, core's
/// `save::ask::ask_for_save`: the handler 0x006D1C60 gates the message, and the write runs later in the loading mode,
/// whose flag is off).
pub fn capture_game(world: &World) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    capture_any(world, paragon_core::save::ask::SaveKind::Manual.number())
}

/// The running game as a save of the proxy's kind `save_kind`, whatever the mode (the gate is `saving::ask`'s).
pub fn capture_any(world: &World, save_kind: i32) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    let base = world.get_resource::<savegame::LoadedGame>().map(|l| &l.save);
    let empty_fixtures = crate::world::area::Fixtures::default();
    let fixtures = world
        .get_resource::<crate::world::area::Fixtures>()
        .unwrap_or(&empty_fixtures);
    let empty_tree = savegame::SaveTree::default();
    let tree = world.get_resource::<savegame::SaveTree>().unwrap_or(&empty_tree);
    let live = crate::scripting::commands::live_of(world);
    let install = world.get_resource::<crate::world::level::Install>();
    let data = InstallData::of(install.map(|i| &*i.0));
    let hero_morph = world
        .get_resource::<crate::creature::character::HeroMorphs>()
        .map_or(&[][..], |m| m.hero_morph_bytes());
    let mut save = capture_of_kind(
        RulesWorld::from_ecs(world),
        base.map(std::sync::Arc::as_ref),
        tree,
        fixtures,
        &live,
        save_kind,
        as_data(data.as_ref()),
        hero_morph,
    )?;
    // The sound objects and audio regions, which the audio host holds (the shown area's; the others of the list in
    // memory are their loads', and those of other lists the tree's).
    if let Some(audio) = audio_state::of(world) {
        save.areas.iter_mut().for_each(|a| audio.apply(a));
    }
    if let Some(kept) = world.get_resource::<crate::world::area::KeptAreas>() {
        let shown = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
        for (id, k) in kept.0.iter().filter(|(id, _)| Some(**id) != shown) {
            let audio = audio_state::of_kept(world, k);
            for a in save.areas.iter_mut().filter(|a| a.id == *id) {
                audio.apply(a);
            }
        }
    }
    // Each creature's looping animation, its body's next row, which lives with its drawing (#571).
    super::looping::snapshot(world).apply_save(&mut save);
    // The ambient dialogue manager's barks (list 16530), which live with the dialogue's entities.
    save.campaign.ambient_dialogs = crate::conversation::dialogue::barks::saved_barks(world);
    // Part of `AddInsManager::WriteToSave` (0x005F03D0): enabled, authorized add-ins and their localized titles
    // (`Some(Vec::new())` clears stale add-ins from a base save when every add-in is disabled).
    if let Some(install) = install {
        save.add_ins = Some(paragon_data::add_ins::saved_add_ins(&install.0));
    }
    Ok((save, base.cloned()))
}

/// The running game as the loading mode's worker saves it (`GameModeLoading::Worker` 0x006C6520): [`capture_any`], with
/// the hero's record at the place and turn the worker's state 5 writes it with
/// (`paragon_core::world::transition::game_mode_loading_worker_hero_place`: a post-campaign save's are the table's).
/// The state's move of the hero there and back is made first: it leaves the world as it was but for the events it
/// queues, which the engine's later state 7 writes too, and what the states before it write (the module's entry, the
/// areas, the party) is of the hero where it stands, as it does again by then.
pub fn capture_saving(world: &mut World, save_kind: i32) -> Result<(Save, Option<std::sync::Arc<Save>>), String> {
    let place = worker_hero_place(world, save_kind);
    let (mut save, base) = capture_any(world, save_kind)?;
    if let Some((position, orientation)) = place
        && let Some(hero) = save.hero.as_mut()
    {
        hero.position = Some(position);
        hero.orientation = Some(orientation);
    }
    Ok((save, base))
}

/// The worker's state 5 over the app's rules' world, with the install's tables and no talk tables; none without an
/// install (no table).
fn worker_hero_place(world: &mut World, save_kind: i32) -> Option<([f32; 3], [f32; 4])> {
    if !world.contains_resource::<crate::scripting::ScriptCache>() || !crate::scripting::rules::has_rules(world) {
        return None;
    }
    let install = world.get_resource::<crate::world::level::Install>()?.0.clone();
    let tables = InstallData::new(&install, None);
    paragon_core::world::transition::game_mode_loading_worker_hero_place(
        RulesWorld::from_ecs_mut(world),
        &tables,
        save_kind,
    )
}

/// SaveGamePostCampaign's request (script command 832, kind 3), answered as the proxy does
/// (`HandleMessage_SaveGameMessage` 0x006D1C60, whose BeginSave call is 0x006D1E0C): the save at slot 1, no name
/// ([`autosave`] is the kind 1's). The save itself is the loading mode's, under the Saving scene (saving.rs).
pub fn post_campaign_save(world: &mut World) {
    let Some(mut ui) = world.get_resource_mut::<Interface>() else {
        return;
    };
    if !ui.post_campaign_save_asked {
        return;
    }
    ui.post_campaign_save_asked = false;
    if world.contains_resource::<crate::save::saving::Saving>() {
        let file = post_campaign_name(save_character(world));
        // SaveGameMessage slot -1, kind 3 (`case 3` of 0x006D1C60); the proxy's +0x9C as its listing leaves it, the one
        // slot.
        crate::save::saving::ask(
            world,
            paragon_core::save::ask::SaveKind::PostCampaign.number(),
            -1,
            paragon_core::save::ask::SINGLE_SAVE_SLOT,
            |_| file,
            String::new(),
        );
    }
}

/// DoAutoSave's request (script command 513, DAOLib dev/script_commands/players.md): with the options' `AutoSave` on,
/// the engine sends the save proxy a SaveGameMessage of slot -1 (the proxy chooses) and kind 1, an autosave with no
/// name. The mode controller's check (0x006CB740) is made as the script asks (`paragon_core::interface::may_autosave`:
/// refused only around loading), and the proxy's +0x5C (GM_DEAD's) does not gate it. The slot is the character's first
/// free of four, else its oldest (`autosave_slot_of`), chosen as the message is handled.
/// The option is read from the game's ini when asked for. The save itself is the loading mode's, under the Saving scene
/// (saving.rs), which writes `.das` + `.das.met` + `screen.dds` + co-save.
pub fn autosave(world: &mut World) {
    let Some(mut ui) = world.get_resource_mut::<Interface>() else {
        return;
    };
    if !ui.autosave_asked {
        return;
    }
    ui.autosave_asked = false;
    if !world.contains_resource::<crate::save::saving::Saving>()
        || crate::ui::options::load_from(crate::settings::Settings::in_world(world).options_file.as_deref())
            .number("GameOptions.AutoSave")
            == 0.0
    {
        return;
    }
    let character = crate::save::savewrite::current_hero_folder(world);
    // The proxy's +0x7C as its listing leaves it (0x006D0A50).
    let kind = paragon_core::save::ask::SaveKind::Auto.number();
    let prefix = slot_prefix(kind);
    let slot = autosave_slot_of(|slot| {
        let folder = character.as_deref()?;
        let file = paragon_assets::save::find_save(&format!("own:{folder}/{prefix}{slot}"))?;
        std::fs::metadata(file).and_then(|m| m.modified()).ok()
    });
    crate::save::saving::ask_with_file(
        world,
        kind,
        -1,
        slot as i32,
        |world, slot| autosave_name(save_character(world), slot as u32),
        String::new(),
    );
}

fn save_character(world: &World) -> &str {
    let rules = RulesWorld::from_ecs(world);
    rules
        .get(rules.hero())
        .map_or("", |hero| hero.name.text.as_deref().unwrap_or(&hero.tag))
}

/// A game saved or loaded becomes the last played (the save's and the load's own step, as the engine's):
/// [`set_last_played_game`] on Paragon's own file, a failure logged and the save or load carried on.
pub fn remember_played(load: &str) {
    if let Err(e) = set_last_played_game(&last_played_file(), load) {
        bevy::log::warn!("last played: {e}");
    }
}
