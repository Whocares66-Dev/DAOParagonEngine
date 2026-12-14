//! The world made from a save: the hero, the plots, the inventory, the party's settings, the events.

mod campaign;
mod events;
mod party;
#[cfg(test)]
mod tests;

use crate::talk_tables::Talks;
use campaign::{prepare_module, read_counters, read_module_state};
use paragon_assets::Index;
use paragon_core::conversation::state::ConversationState;
use paragon_core::scripting::commands::Functions;
use paragon_core::world::{World, game::Data};
use paragon_formats::save::{Save, SavedCreature, SavedParty};
use party::{make_party, read_party, restore_map_settings};

#[cfg(test)]
pub(crate) use events::restore_events;
pub use events::saved_events;
pub use party::{restore_hero, restore_hero_inventory, restore_inventory, restore_party_settings, restore_plots};

/// The race table whose Appearance column supplies the original creature type.
pub(super) const RACES_TABLE: i32 = 5;

/// Restore the rules world in load order. The host supplies script execution and its data for the
/// hero and party steps, where equipment can deliver events synchronously.
pub fn restore_world(
    world: &mut World,
    install: &Index,
    talks: &Talks,
    save: &Save,
    clocks: (f64, Option<f64>),
    data: &dyn Data,
    mut run: impl FnMut(&mut World, &mut dyn FnMut(&mut Functions<'_>)),
) {
    prepare_module(world, save, clocks);
    read_counters(world, save);
    let default_hero = SavedCreature::default();
    let hero_rec = save.hero.as_ref().unwrap_or(&default_hero);
    let default_party = SavedParty::default();
    let party_rec = save.party.as_ref().unwrap_or(&default_party);
    // Step 8 sets the talk-table gender before CCModule::Load.
    talks.set_gender(hero_rec.appearance.gender == Some(paragon_core::gui::portrait::GENDER_FEMALE));
    read_module_state(world, data, save);
    make_party(world, save);
    // Step 0xB: restore the hero. Its equipment can deliver EQUIP before the party's plots are read.
    world.rekey(world.hero(), hero_rec.id.unwrap_or(0));
    let hero = world.hero();
    run(world, &mut |f| restore_hero(f, hero, hero_rec));
    restore_map_settings(world.interface_mut(), save);

    // Step 0x10: the party's lines seen, then the pool, plots, backpack, and settings.
    world
        .ecs_mut()
        .resource_mut::<ConversationState>()
        .lines_spoken
        .extend(party_rec.seen_lines.iter().copied());
    run(world, &mut |f| read_party(f, install, save));
    // What the load's later steps apply, held until them: the saved events (step 0x12) and the selection (step 0x15).
    let selected = match party_rec.selected {
        0 => paragon_core::scripting::value::OBJECT_INVALID,
        id => id,
    };
    world.hold_for_game_load(saved_events(save), selected);
}
