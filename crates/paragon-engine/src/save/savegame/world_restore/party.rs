use paragon_core::world::World;
use paragon_data::save::savegame::world_restore::{CreatureLoad, restore_hero, restore_inventory, restore_plots};
use paragon_formats::save::SaveImport;

/// A saved hero put in creation's place (`CCPlayer::CreateHeroFromChargen` 0x0069DF10, core's
/// `create_hero_from_chargen`): its template (the record's resref, `CreateHero` 0x0069D910) and its record laid over a
/// new hero, and for the whole import the save's party (`CCParty::LoadFromSave` 0x0062F320: the plot manager, its
/// unread codex list with it, and the inventory). Answers whether the hero was put in place.
pub fn import_hero(
    world: &mut World,
    install: &paragon_assets::Index,
    talks: &crate::conversation::dialogue::talks::Talks,
    save: &SaveImport,
    appearance_only: bool,
) -> bool {
    // A save read has the hero's record (`paragon_data::savegame` refuses one without SavegamePlayerCharChar); its
    // party list (16003, `GetPartyListStruct` 0x00642F60) it may lack.
    let saved = paragon_core::game_modes::chargen::cc_player::SavedHero {
        has_hero: save.hero.is_some(),
        has_party: save.has_party,
    };
    let cache = world
        .ecs()
        .get_resource::<crate::scripting::ScriptCache>()
        .cloned()
        .unwrap_or_default();
    let load_hero = |w: &mut World, hero: u32| {
        let Some(hero_rec) = save.hero.as_ref() else {
            return false;
        };
        // The record's template (`CreateHero` 0x0069D910 with the record), empty included.
        let template =
            paragon_core::game::party::player::hero_template(Some(hero_rec.template.as_deref().unwrap_or("")));
        if !crate::scripting::install_data::with_install_data(w, install, |f| {
            paragon_data::save::campaign::read_hero_template(&mut f.game, install, hero, &template)
        }) {
            return false;
        }
        // Replace any prior chargen/imported head morph with the imported save's morph
        // (clearing `made_head` so a default chargen preset never bleeds onto the imported hero).
        w.ecs_mut()
            .get_resource_or_init::<crate::creature::character::HeroMorphs>()
            .embed_morph(hero_rec.morph.clone());
        crate::scripting::with_world_functions(w, install, &cache, Some(talks), |f| {
            restore_hero(f, hero, hero_rec, CreatureLoad::HeroImport);
        });
        true
    };
    let load_party = |w: &mut World| {
        let Some(party_rec) = &save.party else {
            return;
        };
        crate::scripting::install_data::with_install_data(w, install, |f| {
            restore_plots(f, party_rec);
        });
        crate::scripting::with_world_functions(w, install, &cache, Some(talks), |f| {
            let party = f.game.world.party();
            restore_inventory(f, party, party_rec);
        });
    };
    paragon_core::game_modes::chargen::cc_player::create_hero_from_chargen(
        world,
        saved,
        appearance_only,
        load_hero,
        load_party,
    )
}
