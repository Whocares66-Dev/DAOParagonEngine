//! Initialize the campaign and the hero template before restoring a save.
use std::path::{Path, PathBuf};

use crate::add_ins::{find_dir_ci, find_file_ci};
use crate::tables::Tables;
use paragon_core::game::Game;
use paragon_core::gui::Interface;
use paragon_core::world::World;
use tracing::{info, warn};

pub const SINGLE_PLAYER_MODULE: &str = "single player";

fn single_player(trimmed: &str) -> bool {
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE)
        || trimmed.eq_ignore_ascii_case("singleplayer")
}

/// Normalizes a campaign/module name for `paragon_assets::set_campaign` and `Index::build_for_campaign`
/// (mapping empty / `"single player"` / `"singleplayer"` to `"Single Player"`, preserving other campaign UIDs).
pub fn normalize_index_campaign(raw: &str) -> String {
    let trimmed = raw.trim();
    if single_player(trimmed) {
        "Single Player".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Normalizes a campaign/module name for `CCModule::ForScript_GetName` (`GetCurrentModuleName` in `chargen.gfx`),
/// preserving the exact casing expected by `DAConstants` (`"single player"`, `"DAO_PRC_EP_1"`, `"DAO_PRC_GIB"`,
/// `"DAO_PRC_STR"`).
pub fn normalize_module_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if single_player(trimmed) {
        SINGLE_PLAYER_MODULE.to_owned()
    } else if trimmed.eq_ignore_ascii_case("DAO_PRC_EP_1") {
        "DAO_PRC_EP_1".to_owned()
    } else if trimmed.eq_ignore_ascii_case("DAO_PRC_GIB") {
        "DAO_PRC_GIB".to_owned()
    } else if trimmed.eq_ignore_ascii_case("DAO_PRC_STR") {
        "DAO_PRC_STR".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The hero's template's script, variables, sound set and looks (`CCPlayer::CreateHero` 0x0069D910 loads
/// `default_player`, or the resref of the record it is given, through `LoadCreatureFromTemplate` 0x0069D790, whose
/// `CCCreature::Load` reads the whole template) for a new game or character creation reset.
/// Returns false when the template cannot be read.
///
/// A world with no creation and no save (a level or an area started directly) keeps the hero this makes: with its
/// template's appearance it is drawn as itself, with its trees and the pause its commands are carried out from (#276:
/// with none, it was drawn as a bare model with no performer, and its commands never began).
pub fn hero_template_script(
    world: &mut World,
    install: &paragon_assets::Index,
    hero: u32,
    template: &str,
    data: &dyn paragon_core::world::game::Data,
) -> bool {
    let mut game = Game::bare(world);
    game.tables = data;
    if !read_hero_template(&mut game, install, hero, template) {
        return false;
    }
    paragon_core::world::creature::model_loaded::on_created(&mut game, hero);
    for line in game.take_printed() {
        info!("script: {line}");
    }
    true
}

/// CCCreature::Load calls OnCreated once at 0x006AC060, after any saved locals and appearance
/// have replaced the template's. A saved or imported hero finishes in restore_hero.
pub fn read_hero_template(game: &mut Game<'_>, install: &paragon_assets::Index, hero: u32, template: &str) -> bool {
    let file = paragon_core::world::area::creature_file(template);
    let Some(object) = game.world.get_mut(hero) else {
        return false;
    };
    let Some(t) = game.tables.object_template(&file) else {
        return false;
    };
    template.clone_into(&mut object.resref);
    // `CCCreature::LoadTemplate` (0x006A27B0), core's one port of a creature's template read; its abilities quiet, as
    // `CCCreature::Load` (0x006ABDC0) holds its loading word over the template's lists.
    paragon_core::world::objects::create::load_creature_template(
        game,
        hero,
        &file,
        t,
        paragon_core::game::abilities::giving::Acquisition::FromSave,
    );
    lay_template_looks(game.world, install, hero, template, game.tables);
    true
}

/// A creature template's looks laid over a creature, as `CCCreature::Load` reads them from the template that
/// `CCPlayer::LoadCreatureFromTemplate` (0x0069D790) opens: its `Appearance Data`'s appearance and gender, and its
/// race. A save's record laid over after replaces them; creation's choices change them through the scripts.
pub fn lay_template_looks(
    world: &mut World,
    install: &paragon_assets::Index,
    creature: u32,
    template: &str,
    data: &dyn paragon_core::world::game::Data,
) {
    let Ok(bytes) = install.read(&paragon_core::world::area::creature_file(template)) else {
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
    paragon_core::world::creature::appearance::size_from_apr_base(world, data, creature);
}

/// The script world of a new single-player game: its module takes the campaign's script and variables
/// (`modules/single player/singleplayer.cif`, read by paragon-formats' `campaign`, and the enabled add-ins' files
/// that extend it): `sp_module`, which `MODULE_LOAD` and `MODULE_START` go to.
pub fn world_of_campaign(
    game: &Path,
    install: &paragon_assets::Index,
    profile: &Path,
    data: &dyn paragon_core::world::game::Data,
    enter_plots: impl FnOnce(&mut World),
) -> World {
    world_of_module(game, install, profile, SINGLE_PLAYER_MODULE, data, enter_plots)
}

/// The script world of any campaign module (e.g. `"single player"`, `"DAO_PRC_EP_1"`, `"DAO_PRC_LEL"`,
/// `"DAO_PRC_DRK"`, `"DAO_PRC_GIB"`, `"DAO_PRC_STR"`, `"PC_GAMER_TALE"`): locates its `.cif` via
/// [`module_cif_path`], mounts its script, variables, extending add-in variables, packages, area lists, world maps,
/// achievements, property tables, and plots.
pub fn world_of_module(
    game: &Path,
    install: &paragon_assets::Index,
    profile: &Path,
    module_name: &str,
    data: &dyn paragon_core::world::game::Data,
    enter_plots: impl FnOnce(&mut World),
) -> World {
    let _phase = paragon_assets::profile::phase("world_of_campaign");
    let mut world = World::default();
    // The hero is the engine's player creature, default_player.utc's (its event script
    // player_core and its variables), which character creation then changes in place.
    let hero = world.hero();
    hero_template_script(&mut world, install, hero, "default_player", data);
    let profile_dir = paragon_assets::profile_folder();
    let file = module_cif_path(game, profile_dir.as_deref(), module_name);
    let campaign = file
        .as_ref()
        .ok_or_else(|| format!("no campaign .cif found for module {module_name:?}"))
        .and_then(|path| {
            std::fs::read(path)
                .map_err(|e| format!("{}: {e}", path.display()))
                .and_then(|b| {
                    paragon_formats::campaign::Campaign::parse(&b).map_err(|e| format!("{}: {e}", path.display()))
                })
        });
    match campaign {
        Ok(campaign) => {
            // The module's name (module +0x230, `CCModule::ForScript_GetName`): the constructor's argument (CCModule
            // 0x00604410 assigns it at 0x006046DA), the load request's module name (its one caller, 0x006C7AB6), which
            // the start menu's New Game gives as `LoadModule single player` (GuiFSCommand::LoadModule compares it with
            // u"single player", 0x0051B97D). That the request carries LoadModule's argument unchanged is inferred [I]:
            // character creation's backgrounds box, which vanilla shows, needs this name with its case (CharGen.as: `==
            // "single player"`). The list scripts' runner compares it without case (0x006FBC58 → 0x004C0350).
            let lists_mut = world.module_lists_mut();
            lists_mut.module_name = module_name.into();
            lists_mut.entry_area = campaign.entry_area.clone();
            lists_mut.entry_position = campaign.entry_position;
            lists_mut.entry_orientation = campaign.entry_orientation;
            let module = world.module();
            if let Some(m) = world.script_state_mut(module) {
                m.script = campaign.script.clone();
            }
            // The module's variables (`LoadCampaignCif` 0x00604E30): the enabled add-ins' files that extend the
            // campaign, then its own.
            let records = crate::add_ins::records(install, game, |_| None).unwrap_or_default();
            let add_ins = crate::campaign::add_in_variables(install, &records, module_name);
            paragon_core::world::campaign::declare_module_variables(
                &mut world,
                &add_ins,
                &crate::campaign::variables(&campaign),
            );
            // The area lists GetObjectByTag is bounded by (World::by_tag): each area's list, the
            // tree's top-level group (pre01al_kings_camp: pre100ar_kings_camp alone;
            // pre04al_kings_camp_night: the night camp and charge_betrayal_ostagar).
            // Include the base campaign's `.cif`, enabled add-ins' `.cif` files that extend it,
            // and any remaining active `.lst` area lists from add-ins/offers (such as Sulcher's
            // Pass `shl000ar_offer.lst` and Bann Loren's Lands `kco000ar_offer.lst`) so
            // `DoAreaTransition` and `CSAreaList::LoadAreas` can load every installed DLC area.
            world.set_packages(campaign.packages.clone());
            let mut all_areas = campaign.areas;
            for uid in paragon_assets::collect_enabled_add_in_names(&records, module_name) {
                let Ok(bytes) = install.read(&format!("{uid}.cif")) else {
                    continue;
                };
                let Ok(add_in_cif) = paragon_formats::campaign::Campaign::parse(&bytes) else {
                    continue;
                };
                let script = add_in_cif.script;
                let extensions = &mut world.module_lists_mut().add_in_scripts;
                if !script.is_empty()
                    && !script.eq_ignore_ascii_case(&campaign.script)
                    && !extensions.iter().any(|name| name.eq_ignore_ascii_case(&script))
                {
                    extensions.push(script);
                }
                for area in add_in_cif.areas {
                    let already = all_areas.iter().any(|existing| {
                        existing.resref.eq_ignore_ascii_case(&area.resref)
                            && existing.list.eq_ignore_ascii_case(&area.list)
                    });
                    if !already {
                        all_areas.push(area);
                    }
                }
            }
            // Each list's entries as `CSAreaList::ReadAreas` (0x006FBFF0) reads them from its file, in the file's
            // order, which the list's load builds its areas in, each with the Area_ID `CSAreaList::LoadAreas`
            // (0x006FABB0) makes the area under; an entry is named by the tag the tree gives its area. A list with no
            // file keeps the tree's areas of it.
            let tag_of = |resref: &str| {
                all_areas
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
            let mut lists_read: Vec<String> = Vec::new();
            let mut entries = Vec::new();
            for a in &all_areas {
                if lists_read.iter().any(|l| l.eq_ignore_ascii_case(&a.list)) {
                    continue;
                }
                lists_read.push(a.list.clone());
                match area_list_elements(install, &a.list) {
                    Some(elements) => {
                        entries.extend(paragon_core::world::transition::read_areas(&a.list, &elements, tag_of));
                    }
                    None => entries.extend(all_areas.iter().filter(|b| b.list == a.list).map(|b| {
                        let name = if b.tag.is_empty() { &b.resref } else { &b.tag };
                        paragon_core::world::transition::ListEntry::read(name, &b.list, None)
                    })),
                }
            }
            let mut area_list_pairs: Vec<(String, String)> = all_areas
                .iter()
                .flat_map(|a| {
                    [(a.resref.clone(), a.list.clone()), (a.tag.clone(), a.list.clone())]
                        .into_iter()
                        .filter(|(name, _)| !name.is_empty())
                })
                .collect();
            // Active `.lst` resources not named in any `.cif` (e.g. offer areas `shl000ar_offer.lst`
            // and `kco000ar_offer.lst` whose world-map pins travel into them).
            if let Ok(lst_files) = install.listed_files(".lst") {
                for file in lst_files {
                    let list_name = file.strip_suffix(".lst").unwrap_or(&file);
                    if lists_read.iter().any(|l| l.eq_ignore_ascii_case(list_name)) {
                        continue;
                    }
                    let Some(elements) = area_list_elements(install, list_name) else {
                        continue;
                    };
                    if elements.is_empty() {
                        continue;
                    }
                    lists_read.push(list_name.to_owned());
                    entries.extend(paragon_core::world::transition::read_areas(
                        list_name, &elements, tag_of,
                    ));
                    for (resref, _) in elements {
                        let Some(resref) = resref.filter(|r| !r.is_empty()) else {
                            continue;
                        };
                        if let Some(tag) = tag_of(&resref)
                            && !tag.eq_ignore_ascii_case(&resref)
                        {
                            area_list_pairs.push((tag, list_name.to_owned()));
                        }
                        area_list_pairs.push((resref, list_name.to_owned()));
                    }
                }
            }
            let lists = entries.len();
            world.module_lists_mut().list_order = paragon_core::world::transition::ListOrder(entries);
            world.set_area_lists(area_list_pairs);
            // The world's maps and their pins, objects of the module from the start (SetWorldMapPrimary is among the
            // first things sp_module_start does). A load restores their ids by tag before the module script runs.
            match crate::world_maps::read_world_maps(install) {
                Ok(files) => {
                    for (name, why) in &files.unreadable {
                        warn!("world map {name} unreadable: {why}");
                    }
                    world.add_world_maps(files.maps);
                }
                Err(why) => warn!("no world maps: {why}"),
            }
            info!(
                "campaign ({module_name}): module script {}, starts in {}, {lists} areas in lists",
                campaign.script, campaign.entry_area
            );
        }
        Err(e) => warn!("{e}"),
    }
    seed_achievements(world.interface_mut(), install, profile);
    // The property definitions (CreatureProperties::LoadDefinitions 0x007964F0) are read when the engine starts.
    paragon_core::world::properties::read_property_tables(&mut world, data);
    // The module's journal and the party's plot manager (`CCModule::CCModule` 0x00604410, `CCParty::EnsurePlotManager`
    // 0x0062EBC0 -> `PlotManager::LoadPlotResources` 0x0075DB80): every plot entered, the codex and the quest headings.
    enter_plots(&mut world);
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

/// Finds the `.cif` file for `module` (matching `CClientExoApp::BuildModulePath`, `0x005D4550`):
/// 1. `<profile>/AddIns/<module>/module/{<stripped>.cif, campaign.cif}`
/// 2. `<game>/Addins/<module>/module/{<stripped>.cif, campaign.cif}`
/// 3. `<profile>/modules/<module>/{<stripped>.cif, campaign.cif}`
/// 4. `<game>/modules/<module>/{<stripped>.cif, campaign.cif}`
///
/// All directory and file lookups are ASCII case-insensitive, and `stripped` removes spaces
/// (e.g. `"single player"` -> `"singleplayer.cif"`).
pub fn module_cif_path(game: &Path, profile: Option<&Path>, module: &str) -> Option<PathBuf> {
    let trimmed = module.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '\\']) || trimmed == "." || trimmed == ".." {
        return None;
    }
    let stripped: String = trimmed.chars().filter(|&c| c != ' ').collect();
    let named_cif = format!("{stripped}.cif");
    let find_cif_in = |dir: &Path| find_file_ci(dir, &named_cif).or_else(|| find_file_ci(dir, "campaign.cif"));

    for root in profile.into_iter().chain([game]) {
        if let Some(addins) = find_dir_ci(root, "AddIns")
            && let Some(mod_dir) = find_dir_ci(&addins, trimmed)
            && let Some(sub) = find_dir_ci(&mod_dir, "module")
            && let Some(cif) = find_cif_in(&sub)
        {
            return Some(cif);
        }
    }
    for root in profile.into_iter().chain([game]) {
        if let Some(modules) = find_dir_ci(root, "modules")
            && let Some(mod_dir) = find_dir_ci(&modules, trimmed)
            && let Some(cif) = find_cif_in(&mod_dir)
        {
            return Some(cif);
        }
    }
    None
}

/// Whether `LoadModule` (0x005D95C0) opens a campaign `.cif` file for `module`, a save's campaign (matching
/// `CClientExoApp::BuildModulePath`, `0x005D4550`: checks both standalone add-in campaigns under `AddIns/` and
/// base modules under `modules/`).
pub fn module_file_opens(game: &Path, module: &str) -> bool {
    module_cif_path(game, paragon_assets::profile_folder().as_deref(), module).is_some()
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
    if let Some(profile) = super::profile::OwnProfile::read(own) {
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
            .and_then(crate::tables::Cell::text)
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

/// A script from the install: its instructions decoded and each taken as the machine's.
pub fn load_script(
    install: &paragon_assets::Index,
    name: &str,
) -> Result<paragon_core::scripting::machine::Script, String> {
    let ncs = install
        .read(&format!("{name}.ncs"))
        .and_then(|b| paragon_assets::Ncs::parse(&b))
        .map_err(|e| e.to_string())?;
    if !ncs.whole {
        return Err(format!("decoded only to {}", ncs.stopped));
    }
    let code = ncs
        .code
        .iter()
        .map(|i| {
            let fields = paragon_core::scripting::decode::Fields {
                opcode: i.opcode,
                kind: i.kind,
                value: i.value,
                second: i.second,
                third: i.third,
                real: i.real,
                text: &i.text,
            };
            paragon_core::scripting::decode::op_of(&fields)
                .map(|op| paragon_core::scripting::machine::Instruction { offset: i.offset, op })
                .map_err(|e| format!("at 0x{:x}: {e}", i.offset))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(paragon_core::scripting::machine::Script::new(name, code))
}

#[cfg(test)]
mod module_file_tests {
    use super::{SINGLE_PLAYER_MODULE, module_cif_path, module_file_opens};

    /// `LoadModule` (0x005D95C0) / `BuildModulePath` (0x005D4550): finds campaign `.cif` files for both the base
    /// `modules/single player/` campaign and standalone add-in campaigns (`Addins/<uid>/module/<uid>.cif` or
    /// `campaign.cif`), preferring profile over game and matching case-insensitively.
    #[test]
    fn a_saves_module_opens_only_where_its_campaign_file_is() {
        let root = std::env::temp_dir().join(format!("paragon-module-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");

        assert!(module_cif_path(&game, Some(&profile), SINGLE_PLAYER_MODULE).is_none());
        assert!(!module_file_opens(&game, SINGLE_PLAYER_MODULE));

        // Base single player campaign
        let same_file = |found: Option<std::path::PathBuf>, expected: &std::path::Path| {
            found
                .and_then(|p| std::fs::canonicalize(p).ok())
                .zip(std::fs::canonicalize(expected).ok())
                .is_some_and(|(a, b)| a == b)
        };
        let sp_cif = game.join("modules/single player/singleplayer.cif");
        std::fs::create_dir_all(sp_cif.parent().unwrap()).unwrap();
        std::fs::write(&sp_cif, b"GFF ").unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), SINGLE_PLAYER_MODULE),
            &sp_cif
        ));
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "Single Player"),
            &sp_cif
        ));
        assert!(module_file_opens(&game, "Single Player"));

        // Add-in campaign absent -> None
        assert!(module_cif_path(&game, Some(&profile), "DAO_PRC_LEL").is_none());
        assert!(!module_file_opens(&game, "DAO_PRC_LEL"));

        // Awakening + Leliana's Song under game/Addins/<lower>/module/<lower>.cif
        let ep1_cif = game.join("Addins/dao_prc_ep_1/module/dao_prc_ep_1.cif");
        std::fs::create_dir_all(ep1_cif.parent().unwrap()).unwrap();
        std::fs::write(&ep1_cif, b"GFF ").unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "DAO_PRC_EP_1"),
            &ep1_cif
        ));
        assert!(module_file_opens(&game, "DAO_PRC_EP_1"));

        let lel_cif = game.join("Addins/dao_prc_lel/module/campaign.cif");
        std::fs::create_dir_all(lel_cif.parent().unwrap()).unwrap();
        std::fs::write(&lel_cif, b"GFF ").unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "DAO_PRC_LEL"),
            &lel_cif
        ));

        // Profile AddIns takes precedence over game Addins
        let prof_lel_cif = profile.join("AddIns/DAO_PRC_LEL/module/dao_prc_lel.cif");
        std::fs::create_dir_all(prof_lel_cif.parent().unwrap()).unwrap();
        std::fs::write(&prof_lel_cif, b"GFF ").unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "DAO_PRC_LEL"),
            &prof_lel_cif
        ));

        let _ = std::fs::remove_dir_all(&root);
    }

    /// DLC add-in and offer areas (Sulcher's Pass `shl000ar_offer`, Bann Loren's Lands `kco000ar_offer`,
    /// Honnleath `shl100ar_honnleath`, Return to Ostagar `kcc100ar_ostagar`, Soldier's Peak `gwb200ar_soldiers_peak`)
    /// must be registered in the campaign's area lists so `DoAreaTransition` accepts travel to them.
    #[test]
    fn single_player_registers_dlc_and_offer_area_lists() {
        let Ok(game_env) = std::env::var("PARAGON_GAME") else {
            return;
        };
        let game = std::path::PathBuf::from(game_env);
        if !game.join("bin_ship").exists() {
            return;
        }
        let docs = paragon_assets::documents_folder().map(|d| d.join("BioWare").join("Dragon Age"));
        paragon_assets::set_campaign("Single Player");
        let install = paragon_assets::Index::build(&game, docs.as_deref(), None).expect("index");
        if !install.whole("DAO_PRC_CP_2") || !install.whole("DAO_PRC_CP_1") {
            return;
        }
        let profile = docs.as_deref().unwrap_or(&game);
        let world = super::world_of_campaign(&game, &install, profile, &paragon_core::world::game::NoTables, |_| {});
        for area in [
            "shl000ar_offer",
            "kco000ar_offer",
            "shl100ar_honnleath",
            "kcc100ar_ostagar",
            "gwb200ar_soldiers_peak",
        ] {
            assert!(
                world.module_has_area(area),
                "DLC/offer area {area} must be registered in AreaListIndex"
            );
        }
    }
}
