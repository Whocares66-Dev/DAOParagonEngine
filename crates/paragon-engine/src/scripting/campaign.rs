//! App entry points for campaign initialization.
use super::{install_data::InstallData, plots};
use paragon_core::world::World;

pub use paragon_data::save::campaign::module_file_opens;

pub fn hero_template_script(world: &mut World, install: &paragon_assets::Index, hero: u32, template: &str) -> bool {
    paragon_data::save::campaign::hero_template_script(world, install, hero, template, &InstallData::new(install, None))
}

pub fn lay_template_looks(world: &mut World, install: &paragon_assets::Index, creature: u32, template: &str) {
    paragon_data::save::campaign::lay_template_looks(
        world,
        install,
        creature,
        template,
        &InstallData::new(install, None),
    );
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

    /// default_player.utc's `Appearance Data` (chargen.rim): `Appearance_Type` 15 and `Gender` 1; and its `Race`, 3.
    const DEFAULT_PLAYER_APPEARANCE: i32 = 15;
    const DEFAULT_PLAYER_GENDER: i32 = 1;
    const DEFAULT_PLAYER_RACE: i32 = 3;

    /// `CCPlayer::CreateHero` (0x0069D910) lays default_player's whole template over the new hero
    /// (`LoadCreatureFromTemplate` 0x0069D790, `CCCreature::Load`): with no creation and no save after it (a level or
    /// an area started directly) the hero has the template's looks, so it is drawn as itself, with its trees and a
    /// performer for its commands (#276: its appearance was left 0, it was drawn as a bare model, and its commands
    /// never began).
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
        let look = crate::creature::character::hero_look(&world);
        let look = look.expect("the hero is drawn from its looks");
        assert_eq!(
            (look.appearance, look.gender),
            (DEFAULT_PLAYER_APPEARANCE, DEFAULT_PLAYER_GENDER)
        );
    }
}
