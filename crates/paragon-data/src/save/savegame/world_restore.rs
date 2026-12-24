//! The world made from a save: the hero, the plots, the inventory, the party's settings, the events.

mod campaign;
mod events;
mod party;
#[cfg(test)]
mod tests;

use crate::talk_tables::Talks;
use campaign::{prepare_module, read_counters, read_module_state};
use paragon_assets::Index;
use paragon_core::scripting::commands::Functions;
use paragon_core::world::{World, game::Data};
use paragon_formats::save::{Save, SavedCreature, SavedParty};
use party::{make_party, read_party, restore_map_settings};

pub use super::saved_objects::CreatureLoad;
#[cfg(test)]
pub(crate) use events::restore_events;
pub use events::saved_events;
pub use party::{restore_hero, restore_inventory, restore_party_settings, restore_plots};

/// The race table whose Appearance column supplies the original creature type.
pub(super) const RACES_TABLE: i32 = 5;

/// Restore the rules world in load order (`GameModeLoading::UpdateGameLoad` `0x006C76F0`, steps `0x5`..`0x10`).
/// The caller must already have unloaded the prior module (`CClientExoApp::UnloadModule`, `0x006C78CB`) and entered
/// `GameMode::Loading` (9) with live process-wide state (`g_ClientOptions`, `Randoms`, `Achievements`), so synchronous
/// load-time scripts (`0x8` `CCModule::Load`, `0xB` `EQUIP`, `0x10` `CCParty::Load`) observe the real running mode and
/// client options. Returns `Some(LoadFailure)` if step `0xB` called `World::fail_load(FAIL_CHARACTER)`.
pub fn restore_world(
    world: &mut World,
    install: &Index,
    talks: &Talks,
    save: &Save,
    clocks: (f64, Option<f64>),
    data: &dyn Data,
    mut run: impl FnMut(&mut World, &mut dyn FnMut(&mut Functions<'_>)),
) -> Option<paragon_core::gui::mode_effects::LoadFailure> {
    world.save_marks_mut().mark_loaded_from_save();
    prepare_module(world, save, clocks);
    read_counters(world, save);
    let default_hero = SavedCreature::default();
    let hero_rec = save.hero.as_ref().unwrap_or(&default_hero);
    let default_party = SavedParty::default();
    let party_rec = save.party.as_ref().unwrap_or(&default_party);
    // Step 8 sets the talk-table gender before CCModule::Load.
    talks.set_gender(hero_rec.appearance.gender == Some(paragon_core::gui::portrait::GENDER_FEMALE));
    // Step 8, `CCModule::Load` (0x00605430, CALL at 0x006C7B83): `LoadCampaignCif` (0x00604E30) runs `.cif` field
    // `17105` client scripts before MODULE_LOAD is queued, before the save's read (`ReadFromSave` 0x005FF8B0), and
    // before MODULE_GETCHARSTAGE runs at once (`RunEventScripts` 0x005FEB00 at 0x0060576E), then the stage's default
    // names.
    if world.module_lists().client_scripts().next().is_some() {
        run(world, &mut |f| paragon_core::world::area::run_client_scripts(f));
    }
    paragon_core::world::area::send_module_events(world, true, |world, module, stage| {
        read_module_state(world, data, save);
        run(world, &mut |f| f.run_event_script(module, stage.clone()));
    });
    make_party(world, save);
    // Step 0xB, `CCPlayer::LoadFromSavegame` (0x0069DBB0): the hero made under its saved id from its record's template
    // (`CreateHero` 0x0069D910: default_player only with no record), the record laid over it; a template that cannot be
    // read leaves no hero. The world's own hero, made for a game with no save, goes first. Its equipment can deliver
    // EQUIP before the party's plots are read.
    let template = paragon_core::game::party::player::hero_template(
        save.hero.as_ref().map(|h| h.template.as_deref().unwrap_or("")),
    );
    let old = world.hero();
    world.destroy(old);
    restore_map_settings(world.interface_mut(), save);
    let made = paragon_core::game::party::player::create_hero_as(world, hero_rec.id, |world, hero| {
        let mut game = paragon_core::game::Game::bare(world);
        game.tables = data;
        if !crate::save::campaign::read_hero_template(&mut game, install, hero, &template) {
            return false;
        }
        run(world, &mut |f| restore_hero(f, hero, hero_rec, CreatureLoad::SavedGame));
        true
    });
    // The rest of step 0xB (`CCPlayer::LoadFromSavegame` 0x0069DBB0): the hero's entry events, queued before the party
    // is read; a hero that is not the party's fails the load (`FailLoad(0x23)`).
    if made != Some(world.hero()) || !paragon_core::game::party::player::load_from_savegame(world) {
        return Some(world.fail_load(paragon_core::gui::mode_effects::FAIL_CHARACTER));
    }

    // Step 0x10: the party's pool, plots, backpack, lines seen and settings.
    run(world, &mut |f| read_party(f, save));
    // What the load's later steps apply, held until them: the saved events (step 0x12) and the selection (step 0x15).
    let selected = match party_rec.selected {
        0 => paragon_core::scripting::value::OBJECT_INVALID,
        id => id,
    };
    world.hold_for_game_load(saved_events(save), selected);
    None
}
