//! App entry points for campaign initialization.
use super::{install_data::InstallData, plots};
use paragon_core::world::World;

pub use paragon_data::save::campaign::module_file_opens;

pub fn hero_template_script(world: &mut World, install: &paragon_assets::Index, hero: u32, template: &str) -> bool {
    paragon_data::save::campaign::hero_template_script(world, install, hero, template, &InstallData::new(install, None))
}

pub(crate) use paragon_data::save::campaign::{normalize_index_campaign, normalize_module_name};

pub fn world_of_campaign(game: &std::path::Path, install: &paragon_assets::Index) -> World {
    world_of_campaign_with_profile(game, install, &crate::save::profile::profile_file())
}

pub(crate) fn world_of_campaign_with_profile(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    profile: &std::path::Path,
) -> World {
    world_of_module_with_profile(game, install, profile, super::SINGLE_PLAYER_MODULE)
}

pub(crate) fn world_of_module_with_profile(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    profile: &std::path::Path,
    module_name: &str,
) -> World {
    paragon_data::save::campaign::world_of_module(
        game,
        install,
        profile,
        module_name,
        &InstallData::new(install, None),
        |world| {
            plots::enter_plots(world, install);
        },
    )
}

#[cfg(test)]
mod hero_template_tests {
    use super::*;

    /// default_player.utc's `Appearance Data` (chargen.rim): `Appearance_Type` 15 and `Gender` 1; its `Race`, 3;
    /// and its `Equip_ItemList` chest item `gen_im_cth_com_a01` (common clothes, slot 4).
    const DEFAULT_PLAYER_APPEARANCE: i32 = 15;
    const DEFAULT_PLAYER_GENDER: i32 = 1;
    const DEFAULT_PLAYER_RACE: i32 = 3;
    const CHEST_SLOT: i32 = 4;
    const DEFAULT_PLAYER_CLOTHES: &str = "gen_im_cth_com_a01";

    /// `CCPlayer::CreateHero` (0x0069D910) lays default_player's whole template over the new hero
    /// (`LoadCreatureFromTemplate` 0x0069D790, `CCCreature::Load`, `LoadEquipItemList` 0x006BCC30, `RestoreState`
    /// 0x006A8AC0): with no creation and no save after it (a level or an area started directly) the hero has the
    /// template's looks and equipment, so it is drawn clothed as itself, with its trees and a performer for its
    /// commands (#276: its appearance was left 0, it was drawn as a bare model, and its commands never began).
    #[test]
    fn the_hero_made_has_default_players_looks() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = World::default();
        let hero = world.hero();
        assert!(hero_template_script(&mut world, &install, hero, "default_player"));
        assert_eq!(world.model_state(hero).unwrap().appearance, DEFAULT_PLAYER_APPEARANCE);
        assert_eq!(
            Some(world.creature(hero).unwrap().identity.gender),
            Some(DEFAULT_PLAYER_GENDER)
        );
        assert_eq!(
            Some(world.creature(hero).unwrap().identity.race),
            Some(DEFAULT_PLAYER_RACE)
        );
        let chest_id = world
            .holdings(hero)
            .and_then(|h| h.equipped.get(&CHEST_SLOT).copied())
            .expect("default_player.utc equips common clothes in the chest slot");
        assert_eq!(world.get(chest_id).unwrap().resref, DEFAULT_PLAYER_CLOTHES);
        assert!(
            world.item(chest_id).unwrap().droppable,
            "RestoreState marks the hero's template items droppable"
        );
        let look = crate::creature::character::hero_look(&world);
        let look = look.expect("the hero is drawn from its looks");
        assert_eq!(
            (look.appearance, look.gender),
            (DEFAULT_PLAYER_APPEARANCE, DEFAULT_PLAYER_GENDER)
        );
        assert!(
            look.equipment
                .iter()
                .any(|item| item.slot == CHEST_SLOT && item.template == DEFAULT_PLAYER_CLOTHES),
            "hero_look must carry default_player.utc's chest clothes: {:?}",
            look.equipment
        );
    }

    /// A new campaign's hero enters character creation wearing `default_player.utc`'s common clothes from
    /// `CCPlayer::CreateHero` (`world_of_campaign`) and stays clothed after `CHARGEN_START` (mode 0) runs
    /// `sys_chargen`'s `Chargen_InitializeCharacter`, without firing spurious party item-acquisition alerts.
    #[test]
    fn new_campaign_hero_stays_dressed_on_chargen_start() {
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = world_of_campaign(&game, &install);
        let hero = world.hero();
        assert!(paragon_core::game::party::membership::in_pool(&world, hero));
        assert!(
            world.told::<paragon_core::gui::ItemsReceived>().is_empty(),
            "loading default_player.utc before RestoreState joins the pool must not raise ItemsReceived"
        );
        let cache = crate::scripting::ScriptCache::default();
        crate::scripting::chargen::chargen_event(
            &mut world,
            &install,
            &cache,
            None,
            paragon_core::game_modes::chargen::CHARGEN_START,
            vec![0],
            Vec::new(),
        )
        .expect("CHARGEN_START");
        let look = crate::creature::character::hero_look(&world).expect("hero look after CHARGEN_START");
        assert!(
            look.equipment
                .iter()
                .any(|item| item.slot == CHEST_SLOT && item.template == DEFAULT_PLAYER_CLOTHES),
            "hero must stay dressed in default_player.utc clothes when character creation opens: {:?}",
            look.equipment
        );
    }
}
