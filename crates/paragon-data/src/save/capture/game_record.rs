//! The whole game captured for a save: the poses, vectors, commands and events kept.

mod areas;
#[cfg(test)]
mod capture_tests;
#[cfg(test)]
mod event_tests;
mod events;
#[cfg(test)]
mod object_tests;
#[cfg(test)]
mod party_tests;
mod records;
mod retained;

pub(crate) use events::events_of;

use crate::save::capture::object_records::creature_of;
use crate::save::{savecommand::Live, savegame};
use paragon_assets::save::Save;
use paragon_core::game::party::PartyData;
use paragon_core::gui::Interface;
use paragon_core::world::World;

/// The tests' [`capture_of_kind`]: a manual save's, with no tables.
#[cfg(test)]
pub fn capture(
    world: &World,
    base: Option<&Save>,
    tree: &savegame::SaveTree,
    fixtures: &crate::save::area::Fixtures,
    live: Live<'_>,
) -> Result<Save, String> {
    capture_of_kind(
        world,
        base,
        tree,
        fixtures,
        live,
        paragon_core::save::ask::SaveKind::Manual.number(),
        None,
        base.map_or(&[], |save| save.hero.morph.as_slice()),
    )
}

/// The game as it is, written as a save: the area the party is in from the script world, every other area the
/// save tree holds (those left, those of the save loaded) as the tree has it. `base` is the save it was loaded
/// from. `save_kind` is the proxy's kind of the save and `data` the install's tables (a post-campaign save's entry is
/// the table's: `paragon_core::world::transition::module_write_to_save_entry`).
pub fn capture_of_kind(
    world: &World,
    base: Option<&Save>,
    tree: &savegame::SaveTree,
    fixtures: &crate::save::area::Fixtures,
    live: Live<'_>,
    save_kind: i32,
    data: Option<&dyn paragon_core::world::game::Data>,
    hero_morph: &[u8],
) -> Result<Save, String> {
    let hero = world.hero();
    let h = world.place(hero).ok_or("no hero")?;
    // `CCModule::WriteToSave` (0x005FEC00): the list, the area and the creature of the entry. None is not a save in
    // play (a world of no area list): the hero's area, the base's list and the place of the creature led, as before
    // this port.
    let entry = paragon_core::world::transition::module_write_to_save_entry(
        world,
        save_kind,
        data.unwrap_or(&paragon_core::game::NoTables),
    );
    let lead = entry
        .as_ref()
        .and_then(|e| world.place(e.creature))
        .or_else(|| {
            world.place(paragon_core::game::party::selection::controlled(
                world.ecs().resource::<PartyData>(),
            ))
        })
        .unwrap_or(h);
    let areas = areas::capture_areas(world, tree, fixtures, live, base.is_some());
    let campaign = records::campaign_of(world, base, entry, h, lead);
    let party = records::party_of(world, hero, live);
    // The hero's own save carries its record's state as any member's does (0x006B2470).
    let mut hero_saved = creature_of(world, hero, true, live).ok_or("no hero")?;
    hero_saved.morph = hero_morph.to_vec();
    let area_tags = areas.iter().map(|a| a.tag.clone()).collect();
    // The first id pool's cursor: the last object id the world handed out (`WorldDatabase::WriteToSave` 0x004D5AD0).
    let next = world.id_cursors()[0].max(base.map_or(0, |b| b.last_object_id));
    let mut save = Save::from_parts(
        campaign,
        hero_saved,
        party,
        areas,
        area_tags,
        world.play_time() as i32,
        next,
    );
    // The id pool list, all three pools (`WorldDatabase::WriteToSave` 0x004D5AD0): a load puts each back. The `.das`
    // writer (native `save_write.inc`) does not take it from the model: it keeps its original's list and raises pool
    // 0's last id.
    save.id_pools = world.world_database_write_to_save().to_vec();
    save.world_timer = world.world_timer();
    save.next_effect_id = paragon_core::game::effects::effect_counter(world);
    // The version struct's cheat byte (16007), which SetCheatUsedFlag (0x00643570) sets on the game's save.
    let interface = world.ecs().resource::<Interface>();
    save.cheat_used = interface.cheat_used;
    // The player's map settings, PLYR's 16295 and 16296.
    save.map_zoom = interface.map_zoom;
    save.map_legend = interface.legend_visible;
    save.story = Some(crate::savegame::story_for_file(&interface.story_so_far));
    save.events = events_of(world);
    if let Some(base) = base {
        events::keep_events(&mut save, base);
        retained::keep_game_records(&mut save, base);
    }
    Ok(save)
}
