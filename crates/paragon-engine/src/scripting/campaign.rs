//! Initialize the single-player campaign, its hero template, and starting profile state.

use super::{SINGLE_PLAYER_MODULE, install_data::InstallData, plots};
use bevy::log::{info, warn};
use paragon_core::gui::Interface;
use paragon_core::world::World;
use paragon_data::tables::Tables;

/// The hero's template's script, variables, sound set and looks (`CCPlayer::CreateHero` 0x0069D910 loads
/// `default_player`, or the resref of the record it is given, through `LoadCreatureFromTemplate` 0x0069D790, whose
/// `CCCreature::Load` reads the whole template), as a new game's hero has them, creation's reset makes them again and
/// an import lays them under the saved hero. False where the template cannot be read.
///
/// A world with no creation and no save (a level or an area started directly) keeps the hero this makes: with its
/// template's appearance it is drawn as itself, with its trees and the pause its commands are carried out from (#276:
/// with none, it was drawn as a bare model with no performer, and its commands never began).
pub fn hero_template_script(world: &mut World, install: &paragon_assets::Index, hero: u32, template: &str) -> bool {
    let Some(t) = paragon_data::templates::template_script(install, &format!("{template}.utc")) else {
        return false;
    };
    let Some(s) = world.script_state_mut(hero) else {
        return false;
    };
    s.script = t.script;
    s.locals = t.locals;
    let Some(_) = world.get(hero) else {
        return false;
    };
    // CCObject's part of the template's read (`CCObject::ReadFields` 0x0069AAD0, the first call of
    // `CCCreature::ReadFields` 0x006C06F0): GroupId, TeamId, Plot, Immortal, IsDestroyable and the name
    // (default_player's LocName), which character creation's SetName and a save's name replace.
    paragon_data::fields::with_template_fields(install, &format!("{template}.utc"), &mut |s| {
        paragon_core::world::state::object::saved::read_fields(world, hero, s);
    });
    // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9), and its
    // perception range (`CCCreatureStats::LoadFromTemplate` 0x0071F520): default_player's class 12.
    if let Some(c) = world.creature_mut(hero) {
        c.morph_name = paragon_core::animation::character::set_morph_name(&t.head_morph).to_owned();
        if let Some(range) = t.perception_range {
            c.perception.set_range(range);
        }
    }
    // The template load's sound set (0x006C06F0): the template's, until character creation's SetSoundSet.
    paragon_core::world::creature::set_sound_set::load_sound_set(world, hero, &t.sound_set);
    lay_template_looks(world, install, hero, template);
    // `CCCreature::Load`'s last step (`OnCreated` 0x006C2010, called through slot 0x1D8 at 0x006AC060), with its model
    // loaded: its melee rings built (#589: a hero with none could never be struck in melee). A save's or an import's
    // record laid over the hero after this ends its load again (world_restore.rs, `restore_hero`).
    crate::scripting::install_data::with_install_data(world, install, |f| {
        paragon_core::world::creature::model_loaded::on_created(&mut f.game, hero);
    });
    true
}

/// A creature template's looks laid over a creature, as `CCCreature::Load` reads them from the template that
/// `CCPlayer::LoadCreatureFromTemplate` (0x0069D790) opens: its `Appearance Data`'s appearance and gender, and its
/// race. A save's record laid over after replaces them; creation's choices change them through the scripts.
pub fn lay_template_looks(world: &mut World, install: &paragon_assets::Index, creature: u32, template: &str) {
    let Ok(bytes) = install.read(&format!("{template}.utc")) else {
        return;
    };
    let resolved = paragon_assets::Resolved::resolve(install, &bytes).ok();
    let race = paragon_formats::template::Template::parse(&bytes)
        .ok()
        .and_then(|g| g.creature().race());
    if let Some(r) = &resolved
        && let Some(m) = world.model_state_mut(creature)
    {
        m.appearance = r.appearance;
    }
    let Some(c) = world.creature_mut(creature) else {
        return;
    };
    if let Some(r) = resolved {
        c.identity.gender = r.gender;
    }
    if let Some(race) = race {
        c.identity.race = race;
    }
    // The appearance sized with the template's gender (`CAppearance::ReadFromGff3` 0x00748AE0: `SetGender`, then
    // `SizeFromAprBase` 0x00748A40).
    paragon_core::world::creature::appearance::size_from_apr_base(world, &InstallData::new(install, None), creature);
}

/// The script world of a new game: its module takes the campaign's script and variables (the single player campaign's
/// `modules/single player/singleplayer.cif`, read by paragon-formats' `campaign`, and the enabled add-ins' files that
/// extend it): sp_module, which MODULE_LOAD and MODULE_START go to.
pub fn world_of_campaign(game: &std::path::Path, install: &paragon_assets::Index) -> World {
    world_of_campaign_with_profile(game, install, &crate::save::profile::profile_file())
}

pub(crate) fn world_of_campaign_with_profile(
    game: &std::path::Path,
    install: &paragon_assets::Index,
    profile: &std::path::Path,
) -> World {
    let _phase = paragon_assets::profile::phase("world_of_campaign");
    let mut world = World::default();
    // The hero is the engine's player creature, default_player.utc's (its event script
    // player_core and its variables), which character creation then changes in place.
    let hero = world.hero();
    hero_template_script(&mut world, install, hero, "default_player");
    let file = single_player_cif(game);
    let campaign = std::fs::read(&file)
        .map_err(|e| e.to_string())
        .and_then(|b| paragon_formats::campaign::Campaign::parse(&b).map_err(|e| e.to_string()));
    match campaign {
        Ok(campaign) => {
            // The module's name (module +0x230, `CCModule::ForScript_GetName`): the constructor's argument (CCModule
            // 0x00604410 assigns it at 0x006046DA), the load request's module name (its one caller, 0x006C7AB6), which
            // the start menu's New Game gives as `LoadModule single player` (GuiFSCommand::LoadModule compares it with
            // u"single player", 0x0051B97D). That the request carries LoadModule's argument unchanged is inferred [I]:
            // character creation's backgrounds box, which vanilla shows, needs this name with its case (CharGen.as: `==
            // "single player"`). The list scripts' runner compares it without case (0x006FBC58 → 0x004C0350).
            world.module_lists_mut().module_name = SINGLE_PLAYER_MODULE.into();
            let module = world.module();
            if let Some(m) = world.script_state_mut(module) {
                m.script = campaign.script.clone();
            }
            // The module's variables (`LoadCampaignCif` 0x00604E30): the enabled add-ins' files that extend the
            // campaign, then its own.
            let records = paragon_data::add_ins::records(install, game, |_| None).unwrap_or_default();
            let add_ins = paragon_data::campaign::add_in_variables(install, &records, SINGLE_PLAYER_MODULE);
            paragon_core::world::campaign::declare_module_variables(
                &mut world,
                &add_ins,
                &paragon_data::campaign::variables(&campaign),
            );
            // The area lists GetObjectByTag is bounded by (World::by_tag): each area's list, the
            // tree's top-level group (pre01al_kings_camp: pre100ar_kings_camp alone;
            // pre04al_kings_camp_night: the night camp and charge_betrayal_ostagar).
            let lists = campaign.areas.len();
            world.set_packages(campaign.packages.clone());
            // Each list's entries as `CSAreaList::ReadAreas` (0x006FBFF0) reads them from its file, in the file's
            // order, which the list's load builds its areas in, each with the Area_ID `CSAreaList::LoadAreas`
            // (0x006FABB0) makes the area under; an entry is named by the tag the tree gives its area. A list with no
            // file keeps the tree's areas of it.
            let tag_of = |resref: &str| {
                campaign
                    .areas
                    .iter()
                    .find(|a| a.resref.eq_ignore_ascii_case(resref))
                    .map(|a| {
                        if a.tag.is_empty() {
                            a.resref.clone()
                        } else {
                            a.tag.clone()
                        }
                    })
            };
            let mut lists_read: Vec<&str> = Vec::new();
            let mut entries = Vec::new();
            for a in &campaign.areas {
                if lists_read.contains(&a.list.as_str()) {
                    continue;
                }
                lists_read.push(&a.list);
                match area_list_elements(install, &a.list) {
                    Some(elements) => {
                        entries.extend(paragon_core::world::transition::read_areas(&a.list, &elements, tag_of));
                    }
                    None => entries.extend(campaign.areas.iter().filter(|b| b.list == a.list).map(|b| {
                        let name = if b.tag.is_empty() { &b.resref } else { &b.tag };
                        paragon_core::world::transition::ListEntry::read(name, &b.list, None)
                    })),
                }
            }
            world.module_lists_mut().list_order = paragon_core::world::transition::ListOrder(entries);
            world.set_area_lists(campaign.areas.into_iter().flat_map(|a| {
                [(a.resref, a.list.clone()), (a.tag, a.list)]
                    .into_iter()
                    .filter(|(name, _)| !name.is_empty())
            }));
            // The world's maps and their pins, objects of the module from the start (SetWorldMapPrimary is among the
            // first things sp_module_start does); they are made in the same order each time, so their ids are the same
            // in a saved game.
            match paragon_data::world_maps::read_world_maps(install) {
                Ok(files) => {
                    for (name, why) in &files.unreadable {
                        warn!("world map {name} unreadable: {why}");
                    }
                    world.add_world_maps(files.maps);
                }
                Err(why) => warn!("no world maps: {why}"),
            }
            info!(
                "campaign: module script {}, starts in {}, {lists} areas in lists",
                campaign.script, campaign.entry_area
            );
        }
        Err(e) => warn!("{}: {e}", file.display()),
    }
    seed_achievements(world.interface_mut(), install, profile);
    // The property definitions (CreatureProperties::LoadDefinitions 0x007964F0) are read when the engine starts.
    paragon_core::world::properties::read_property_tables(&mut world, &InstallData::new(install, None));
    // The module's journal and the party's plot manager (`CCModule::CCModule` 0x00604410, `CCParty::EnsurePlotManager`
    // 0x0062EBC0 -> `PlotManager::LoadPlotResources` 0x0075DB80): every plot entered, the codex and the quest headings.
    plots::enter_plots(&mut world, install);
    world
}

/// An area list's file's Area_List (`<list>.lst`, GFF V3.2: the `CResLST` a `CSAreaList` is, 0x006FA260), its elements
/// in order, each its Area_Name and its Area_ID where it has them (`CSAreaList::ReadAreas` 0x006FBFF0 reads the two at
/// 0x006FC130 and 0x006FC0F8; `transition::read_areas` makes the entries). None for a list with no file.
fn area_list_elements(install: &paragon_assets::Index, list: &str) -> Option<Vec<(Option<String>, Option<u32>)>> {
    let bytes = install.read(&format!("{list}.lst")).ok()?;
    let root = paragon_formats::gff3::File::parse(&bytes).ok()?.root();
    // Every element the list counts, one that names no struct of the file as one of neither field.
    Some(
        (0..root.list_len("Area_List"))
            .map(|i| {
                let element = root.list_item("Area_List", i);
                let area = element.as_ref().and_then(|e| e.text("Area_Name"));
                let id = element
                    .as_ref()
                    .and_then(|e| e.int("Area_ID"))
                    .and_then(|id| u32::try_from(id).ok());
                (area, id)
            })
            .collect(),
    )
}

/// The single player campaign's file, `modules/single player/singleplayer.cif` (the module's own `.cif`, its name with
/// the space taken out).
fn single_player_cif(game: &std::path::Path) -> std::path::PathBuf {
    let folder = game.join("modules").join(SINGLE_PLAYER_MODULE);
    folder.join("singleplayer.cif")
}

/// Whether `LoadModule` (0x005D95C0) opens a file for `module`, a save's campaign (the jumps to its missing module box
/// at 0x005D9A5F and 0x005D9A69 not taken): the module's file, found by `Resources::BuildModulePath` (replaced by the
/// install's index, as the ledger notes). Paragon's module load is the single player campaign's alone
/// ([`world_of_campaign`]), so that campaign's file is the one a module can open, and another module, an add-in's
/// campaign, has none. The name is compared without case, as a file's name is found on Windows.
pub fn module_file_opens(game: &std::path::Path, module: &str) -> bool {
    module.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE) && single_player_cif(game).is_file()
}

/// The Achievements table (m2da_base 268): `ID` is the row, `AchievementID` the name the profile keeps.
const TABLE_ACHIEVEMENTS: i32 = 268;

/// The achievements unlocked at the start, from the player's profile (`Settings\Profile.dap`, core's profile::Read,
/// DAOLib #310 and dev/SAVES.md "Achievements and the profile"), the one place the sets are filled from it: the names,
/// which `HasAchievement` (gui.rs) and the by-name commands answer from, and the ids of the Achievements table whose
/// `AchievementID` is among them, which `GetHasAchievementByID` (603, 0x00651CF0: a byte of the profile's record, false
/// for anything it lacks) answers from. No profile leaves both empty, as the engine's is. The original's profile is
/// only read; what is unlocked in play is written to Paragon's own (`save::profile`, the engine's `LoadOrCreateProfile`
/// 0x0048A030 at a save's last step and the end), and that file, when there is one, is what the world starts from: it
/// holds what the original gave and what play added since. Which account the engine asks for (`LoadProfile` 0x00481D30)
/// is inferred [I]: the one `lastUsed` names, else the first, as 0x00480440 falls back.
fn seed_achievements(ui: &mut Interface, install: &paragon_assets::Index, own: &std::path::Path) {
    if let Some(profile) = crate::save::profile::OwnProfile::read(own) {
        profile.apply(ui);
        info!(
            "profile: {}: {} achievements unlocked ({} by id)",
            own.display(),
            ui.achievement_names.len(),
            ui.achievements.len()
        );
        return;
    }
    let Some(profile) = paragon_assets::Profile::read_player() else {
        return;
    };
    ui.achievement_names.extend(profile.unlocked.iter().cloned());
    for id in install.worksheet_rows(TABLE_ACHIEVEMENTS).unwrap_or_default() {
        let name = install.worksheet_cell(TABLE_ACHIEVEMENTS, id, "AchievementID").ok();
        if name
            .as_ref()
            .and_then(paragon_data::tables::Cell::text)
            .is_some_and(|n| !n.is_empty() && profile.unlocked.iter().any(|u| u == n))
        {
            ui.achievements.insert(id);
        }
    }
    info!(
        "profile: {} achievements unlocked ({} by id)",
        ui.achievement_names.len(),
        ui.achievements.len()
    );
}

#[cfg(test)]
mod module_file_tests {
    use super::{SINGLE_PLAYER_MODULE, module_file_opens, single_player_cif};

    /// `LoadModule` (0x005D95C0, the jumps at 0x005D9A5F and 0x005D9A69): a save's module opens where its campaign file
    /// is there, the single player campaign's, its name in any case; without the file it does not, and an add-in's
    /// campaign (Leliana's Song's uid) never does, Paragon's module load being the single player campaign's alone.
    #[test]
    fn a_saves_module_opens_only_where_its_campaign_file_is() {
        let game = std::env::temp_dir().join(format!("paragon-module-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&game);
        let without = module_file_opens(&game, SINGLE_PLAYER_MODULE);
        let cif = single_player_cif(&game);
        std::fs::create_dir_all(cif.parent().unwrap()).unwrap();
        std::fs::write(&cif, b"GFF ").unwrap();
        let with = module_file_opens(&game, SINGLE_PLAYER_MODULE);
        let other_case = module_file_opens(&game, "Single Player");
        let add_in = module_file_opens(&game, "DAO_PRC_LEL");
        let _ = std::fs::remove_dir_all(&game);
        assert!(!without, "no campaign file: the module cannot be opened");
        assert!(with && other_case);
        assert!(!add_in, "an add-in's campaign is not one Paragon's module load opens");
    }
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
