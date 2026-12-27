//! Initialize the campaign and the hero template before restoring a save.
use std::path::{Path, PathBuf};

use crate::add_ins::{ADD_INS_FOLDER, find_dir_ci, find_file_ci};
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
/// preserving the exact casing expected by `DAConstants` and `moduleoverrides*.gda` (`"single player"`,
/// `"DAO_PRC_EP_1"`, `"DAO_PRC_DRK"`, `"DAO_PRC_LEL"`, `"DAO_PRC_GIB"`, `"DAO_PRC_STR"`).
pub fn normalize_module_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if single_player(trimmed) {
        SINGLE_PLAYER_MODULE.to_owned()
    } else if trimmed.eq_ignore_ascii_case("DAO_PRC_EP_1") {
        "DAO_PRC_EP_1".to_owned()
    } else if trimmed.eq_ignore_ascii_case("DAO_PRC_DRK") {
        "DAO_PRC_DRK".to_owned()
    } else if trimmed.eq_ignore_ascii_case("DAO_PRC_LEL") {
        "DAO_PRC_LEL".to_owned()
    } else if trimmed.eq_ignore_ascii_case("DAO_PRC_GIB") {
        "DAO_PRC_GIB".to_owned()
    } else if trimmed.eq_ignore_ascii_case("DAO_PRC_STR") {
        "DAO_PRC_STR".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The hero's template's script, variables, sound set, looks, equipment and state (`CCPlayer::CreateHero` 0x0069D910
/// loads `default_player`, or the resref of the record it is given, through `LoadCreatureFromTemplate` 0x0069D790,
/// whose `CCCreature::Load` 0x006ABDC0 reads the whole template, including `LoadEquipItemList` 0x006BCC30 when not
/// loading from a save, followed by `OnCreated` and `RestoreState` 0x006A8AC0) for a new game or character creation
/// reset. Returns false when the template cannot be read.
///
/// A world with no creation and no save (a level or an area started directly) keeps the hero this makes: with its
/// template's appearance and equipment it is drawn as itself, with its trees and the pause its commands are carried out
/// from (#276: with none, it was drawn as a bare model with no performer, and its commands never began).
pub fn hero_template_script(
    world: &mut World,
    _install: &paragon_assets::Index,
    hero: u32,
    template: &str,
    data: &dyn paragon_core::world::game::Data,
) -> bool {
    let mut game = Game::bare(world);
    game.tables = data;
    if !read_hero_template_with(
        &mut game,
        hero,
        template,
        paragon_core::game::abilities::giving::Acquisition::Live,
    ) {
        return false;
    }
    // `CCCreature::ReadFields` (0x006C06F0) calls `LoadEquipItemList` (0x006BCC30) whenever `loading == 0`
    // (no save record), equipping `Equip_ItemList` (for `default_player.utc`, `gen_im_cth_com_a01`) and loading
    // `ItemList`.
    paragon_core::game::items::inventory::load_items_from_template(&mut game, hero, template, true);
    paragon_core::world::creature::model_loaded::on_created(&mut game, hero);
    // `CCPlayer::LoadCreatureFromTemplate` (0x0069D790) ends in `CCCreature::RestoreState` (0x006A8AC0).
    paragon_core::world::creature::restore_state::restore_state(game.world, game.tables, hero);
    for line in game.take_printed() {
        info!("script: {line}");
    }
    true
}

/// CCCreature::Load calls OnCreated once at 0x006AC060, after any saved locals and appearance
/// have replaced the template's. A saved or imported hero finishes in restore_hero.
pub fn read_hero_template(game: &mut Game<'_>, _install: &paragon_assets::Index, hero: u32, template: &str) -> bool {
    read_hero_template_with(
        game,
        hero,
        template,
        paragon_core::game::abilities::giving::Acquisition::FromSave,
    )
}

fn read_hero_template_with(
    game: &mut Game<'_>,
    hero: u32,
    template: &str,
    how: paragon_core::game::abilities::giving::Acquisition,
) -> bool {
    let file = paragon_core::world::area::creature_file(template);
    let Some(object) = game.world.get_mut(hero) else {
        return false;
    };
    let Some(t) = game.tables.object_template(&file) else {
        return false;
    };
    template.clone_into(&mut object.resref);
    // `CCObject::ReadFields` (0x0069AAD0) / `CCCreature::ReadFields` (0x006C06F0) applies the template's `Tag`
    // (`SetTag` 0x00696590): in campaigns that override `default_player.utc` (e.g. Leliana's Song `DAO_PRC_LEL`,
    // where `Tag = "player_leliana"`), cutscenes, dialogs, and plot scripts resolve the hero by that tag rather
    // than `"player"`.
    if !t.tag.is_empty() && object.tag != t.tag {
        game.world.retag(hero, &t.tag);
    }
    // `CCCreature::LoadTemplate` (0x006A27B0), core's one port of a creature's template read (appearance, gender,
    // race, height, head morph, sound set, dialog, abilities, hostility); its abilities quiet when restoring from
    // a save (`CCCreature::Load` 0x006ABDC0 holds its loading word over the template's lists).
    paragon_core::world::objects::create::load_creature_template(game, hero, &file, t, how);
    true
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
    // The property definitions (CreatureProperties::LoadDefinitions 0x007964F0) are read at engine startup,
    // before default_player.utc initializes the hero's template properties.
    paragon_core::world::properties::read_property_tables(&mut world, data);
    // The hero is the engine's player creature, default_player.utc's (its event script
    // player_core, variables, looks and equipment), which character creation then changes in place.
    // `CCPlayer::CreateHero` (0x0069D910) loads the template before `RestoreState` (0x006A8AC0) joins the hero to
    // the party pool, so template items load onto the creature without firing party acquisition notices.
    let hero = world.hero();
    paragon_core::game::party::membership::empty_for_load(&mut world);
    if !hero_template_script(&mut world, install, hero, "default_player", data) {
        paragon_core::game::party::membership::set_follower_state(
            &mut world,
            hero,
            paragon_core::game::party::membership::ACTIVE,
        );
    }
    let install_profile = install.add_in_context().1;
    let stripped: String = module_name.trim().chars().filter(|&c| c != ' ').collect();
    let named_cif = format!("{stripped}.cif");
    let campaign = read_campaign_cif(install, game, install_profile, module_name, &named_cif);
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
            lists_mut.client_script = campaign.client_script.clone();
            let module = world.module();
            if let Some(m) = world.script_state_mut(module) {
                m.script = campaign.script.clone();
            }
            // The module's variables (`LoadCampaignCif` 0x00604E30): the enabled add-ins' files that extend the
            // campaign, then its own.
            let records =
                crate::add_ins::records_with_profile(install_profile, install, game, |_| None).unwrap_or_default();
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
            for uid in install.module_cif_names(&records, module_name) {
                let Ok(bytes) = install.read(&format!("{uid}.cif")) else {
                    continue;
                };
                let Ok(add_in_cif) = paragon_formats::campaign::Campaign::parse(&bytes) else {
                    continue;
                };
                // `CCModule::ReadCifAreaLists` (0x006048B0) pushes every non-empty add-in `CampaignCIFEntryScript`
                // (17104) and `CampaignCIFEntryClientScript` (17105) without de-duplication, and
                // `CCModule::RunEventScripts` (0x005FEB00) / `LoadCampaignCif` (0x00604E30) runs each in order.
                let lists = world.module_lists_mut();
                if !add_in_cif.script.is_empty() {
                    lists.add_in_scripts.push(add_in_cif.script);
                }
                if !add_in_cif.client_script.is_empty() {
                    lists.add_in_client_scripts.push(add_in_cif.client_script);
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
    // The module's journal and the party's plot manager (`CCModule::CCModule` 0x00604410, `CCParty::EnsurePlotManager`
    // 0x0062EBC0 -> `PlotManager::LoadPlotResources` 0x0075DB80): every plot entered, the codex and the quest headings.
    enter_plots(&mut world);
    world
}

/// The resource `CCModule::OpenCampaignCif` (0x00603090) asks for where the module's own `.cif` is no resource.
const CAMPAIGN_CIF: &str = "campaign.cif";

/// The campaign's `.cif` as the module opens it (`CCModule::OpenCampaignCif` 0x00603090, among the resources the
/// module's load mounted, `ModuleResourceManager::LoadModuleResources` 0x005FCE80): the resource `named_cif` (the
/// module's name with its spaces out), else the resource [`CAMPAIGN_CIF`], each through `install` and so with its
/// overrides and patches. Paragon's own: where `install` has neither (an index built for another campaign has this
/// one's folders unmounted), the file `LoadModule` opens ([`module_cif_path`]) is read from disk.
fn read_campaign_cif(
    install: &paragon_assets::Index,
    game: &Path,
    profile: Option<&Path>,
    module_name: &str,
    named_cif: &str,
) -> Result<paragon_formats::campaign::Campaign, String> {
    for name in [named_cif, CAMPAIGN_CIF] {
        if let Ok(bytes) = install.read(name) {
            return paragon_formats::campaign::Campaign::parse(&bytes).map_err(|e| format!("{name}: {e}"));
        }
    }
    let path = module_cif_path(game, profile, module_name)
        .ok_or_else(|| format!("no campaign .cif found for module {module_name:?}"))?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    paragon_formats::campaign::Campaign::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))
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

/// The type of a standalone campaign add-in (`AddInRecord::addInType` 2; 1 is a content add-in).
pub const MODULE_ADD_IN: i32 = 2;

/// `AddInsManager::IsModuleAddInEnabled` (0x005EF0B0): whether `module` names an enabled standalone campaign add-in
/// (`Type == 2`), matched ASCII case-insensitively.
pub fn is_module_add_in_enabled(records: &[paragon_formats::addins::AddInRecord], module: &str) -> bool {
    records
        .iter()
        .any(|r| r.enabled && r.kind == MODULE_ADD_IN && r.uid.eq_ignore_ascii_case(module))
}

/// The modules' folder under the profile and under the install (`WRITE_MODULES` and `MODULES`).
const MODULES_FOLDER: &str = "modules";
/// An add-in campaign's own folder inside its add-in's (`BuildModulePath` appends `\Module`).
const ADD_IN_MODULE_FOLDER: &str = "Module";

/// The add-in manager's records as the settings have them now (`add_ins::records_of_settings`), for
/// [`is_module_add_in_enabled`]: neither a record's authorization nor its image decides that, so none is asked.
fn module_add_in_records(game: &Path, profile: Option<&Path>) -> Vec<paragon_formats::addins::AddInRecord> {
    crate::add_ins::records_of_settings(profile, game, |_| None, |_| false, |_| false).unwrap_or_default()
}

/// `CClientExoApp::BuildModulePath` (0x005D4550): the one folder `module`'s files are in, where it is there.
///
/// For the module of an enabled campaign add-in ([`is_module_add_in_enabled`]) it is the add-in's `Module` folder
/// under one of the two `AddIns\`, the one `AddInsManager::FindAddInFolder` (0x005F0A90) ends at: the install's
/// (`BUILD_ADDINS`) where the profile's folder of the add-in is missing or holds nothing and the install has one,
/// the profile's (`ADDINS`) otherwise. The other is never looked in, so a profile folder that holds anything hides
/// the install's whole. For any other module it is the module's folder under the profile's `modules\`
/// (`WRITE_MODULES`) with `for_write`, under the install's (`MODULES`) without. Folders are matched without case,
/// as Windows matches the exe's paths.
fn build_module_path(
    game: &Path,
    profile: Option<&Path>,
    records: &[paragon_formats::addins::AddInRecord],
    module: &str,
    for_write: bool,
) -> Option<PathBuf> {
    if !is_module_add_in_enabled(records, module) {
        let root = if for_write { profile? } else { game };
        return find_dir_ci(&find_dir_ci(root, MODULES_FOLDER)?, module);
    }
    // `FindAddInFolder` under one `AddIns\`: the add-in's folder there, and whether it holds anything.
    let found_under =
        |add_ins: Option<&PathBuf>| add_ins.map(|root| paragon_assets::find_add_in_folder(None, root, module));
    let profile_add_ins = profile.and_then(|profile| find_dir_ci(profile, ADD_INS_FOLDER));
    let install_add_ins = find_dir_ci(game, ADD_INS_FOLDER);
    let in_profile = found_under(profile_add_ins.as_ref()) == Some(paragon_assets::AddInFolder::HasFiles);
    let in_install = found_under(install_add_ins.as_ref()).is_some_and(|f| f != paragon_assets::AddInFolder::Missing);
    let add_ins = if !in_profile && in_install {
        install_add_ins
    } else {
        profile_add_ins
    };
    find_dir_ci(&find_dir_ci(&add_ins?, module)?, ADD_IN_MODULE_FOLDER)
}

/// The file `CClientExoApp::LoadModule` (0x005D95C0) opens before it loads `module`: `<module>.cif`, the module's
/// name with its spaces out (`"single player"` is `singleplayer.cif`), in the first of three folders that has it:
/// `BuildModulePath`'s (0x005D4550) for writing, its for reading, and last its for reading of the name
/// `campaign.cif`. The exe's third try assigns that string to the module's name before it builds the path, the
/// file's name staying the module's, so it looks for `modules\campaign.cif\<module>.cif`; no `campaign.cif` inside
/// the module's own folder is tried here (that is `OpenCampaignCif`'s, 0x00603090, among the resources). None where
/// no try opens a file: `LoadModule` then shows the missing module's box and loads nothing.
///
/// The add-in manager's records are read from the settings at each call: they are the list as the content manager
/// last wrote it, which an add-in's enabling changes while the game runs.
pub fn module_cif_path(game: &Path, profile: Option<&Path>, module: &str) -> Option<PathBuf> {
    let trimmed = module.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '\\']) || trimmed == "." || trimmed == ".." {
        return None;
    }
    let stripped: String = trimmed.chars().filter(|&c| c != ' ').collect();
    let named_cif = format!("{stripped}.cif");
    let records = module_add_in_records(game, profile);
    [(trimmed, true), (trimmed, false), (CAMPAIGN_CIF, false)]
        .into_iter()
        .find_map(|(name, for_write)| {
            let folder = build_module_path(game, profile, &records, name, for_write)?;
            find_file_ci(&folder, &named_cif)
        })
}

/// Whether `LoadModule` (0x005D95C0) opens a campaign `.cif` file for `module`, a save's campaign (matching
/// `CClientExoApp::BuildModulePath`, `0x005D4550`: checks enabled Type 2 standalone campaigns under `AddIns/`,
/// otherwise base modules under `modules/`).
pub fn module_file_opens(game: &Path, module: &str) -> bool {
    module_file_opens_with_profile(game, paragon_assets::profile_folder().as_deref(), module)
}

/// Like [`module_file_opens`], using an explicit Documents profile directory (or `None`).
pub fn module_file_opens_with_profile(game: &Path, profile: Option<&Path>, module: &str) -> bool {
    module_cif_path(game, profile, module).is_some()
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
    let Some(profile) = paragon_assets::player_profile::read_player() else {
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
    use super::{
        SINGLE_PLAYER_MODULE, is_module_add_in_enabled, module_cif_path, module_file_opens_with_profile,
        world_of_module,
    };

    fn write_add_ins_xml(profile: &std::path::Path, entries: &[(&str, i32, bool)]) {
        let settings = profile.join("Settings");
        std::fs::create_dir_all(&settings).unwrap();
        let mut xml = String::from("<AddInsList>\n");
        for &(uid, kind, enabled) in entries {
            let flag = i32::from(enabled);
            xml.push_str(&format!(
                "  <AddInItem UID=\"{uid}\" Name=\"{uid}\" Priority=\"100\" Enabled=\"{flag}\" Format=\"1\">\n\
                 \x20   <Type>{kind}</Type>\n\
                 \x20   <GameVersion>1.0</GameVersion>\n\
                 \x20 </AddInItem>\n"
            ));
        }
        xml.push_str("</AddInsList>\n");
        std::fs::write(settings.join("AddIns.xml"), xml).unwrap();
    }

    fn cif_with_scripts(script: &str, client_script: &str, entry_area: &str) -> Vec<u8> {
        use paragon_formats::gff4::Type;
        use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

        let mut w = Writer::new("CIF ", "V0.1");
        let root = w.root(
            "CMPN",
            &[
                F::scalar(17101, Type::String),
                F::scalar(17104, Type::String),
                F::scalar(17105, Type::String),
            ],
        );
        w.string(root, 17101, entry_area);
        w.string(root, 17104, script);
        w.string(root, 17105, client_script);
        w.save()
    }

    fn minimal_cif(script: &str, entry_area: &str) -> Vec<u8> {
        cif_with_scripts(script, "", entry_area)
    }

    /// `LoadModule` (0x005D95C0) / `BuildModulePath` (0x005D4550): finds campaign `.cif` files for both the base
    /// `modules/single player/` campaign and enabled Type 2 standalone add-in campaigns (`Addins/<uid>/module/`),
    /// rejecting disabled Type 2 campaigns, Type 1 content add-ins, and unregistered folders.
    #[test]
    fn a_saves_module_opens_only_where_its_campaign_file_is() {
        let root = std::env::temp_dir().join(format!("paragon-module-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");
        write_add_ins_xml(
            &profile,
            &[
                ("DAO_PRC_EP_1", 2, true),
                ("DAO_PRC_LEL", 2, true),
                ("DAO_PRC_DIS", 2, false),
                ("DAO_PRC_CONTENT", 1, true),
            ],
        );

        assert!(module_cif_path(&game, Some(&profile), SINGLE_PLAYER_MODULE).is_none());
        assert!(!module_file_opens_with_profile(
            &game,
            Some(&profile),
            SINGLE_PLAYER_MODULE
        ));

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
        assert!(module_file_opens_with_profile(&game, Some(&profile), "Single Player"));

        // Enabled add-in campaign whose folder/cif is absent -> None
        assert!(module_cif_path(&game, Some(&profile), "DAO_PRC_LEL").is_none());
        assert!(!module_file_opens_with_profile(&game, Some(&profile), "DAO_PRC_LEL"));

        // Enabled Type 2 campaigns under game/Addins/<lower>/module/
        let ep1_cif = game.join("Addins/dao_prc_ep_1/module/dao_prc_ep_1.cif");
        std::fs::create_dir_all(ep1_cif.parent().unwrap()).unwrap();
        std::fs::write(&ep1_cif, b"GFF ").unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "DAO_PRC_EP_1"),
            &ep1_cif
        ));
        assert!(module_file_opens_with_profile(&game, Some(&profile), "DAO_PRC_EP_1"));

        // A campaign.cif inside the add-in's module folder is not a file LoadModule tries.
        let lel_campaign = game.join("Addins/dao_prc_lel/module/campaign.cif");
        std::fs::create_dir_all(lel_campaign.parent().unwrap()).unwrap();
        std::fs::write(&lel_campaign, b"GFF ").unwrap();
        assert!(module_cif_path(&game, Some(&profile), "DAO_PRC_LEL").is_none());
        let lel_cif = game.join("Addins/dao_prc_lel/module/dao_prc_lel.cif");
        std::fs::write(&lel_cif, b"GFF ").unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "DAO_PRC_LEL"),
            &lel_cif
        ));

        // The profile's folder of the add-in, once it holds anything, is the one folder looked in (FindAddInFolder
        // 0x005F0A90): with no .cif in it the module does not open, though the install's folder has one.
        let prof_lel = profile.join("AddIns/DAO_PRC_LEL/module");
        std::fs::create_dir_all(&prof_lel).unwrap();
        assert!(module_cif_path(&game, Some(&profile), "DAO_PRC_LEL").is_none());
        let prof_lel_cif = prof_lel.join("dao_prc_lel.cif");
        std::fs::write(&prof_lel_cif, b"GFF ").unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "DAO_PRC_LEL"),
            &prof_lel_cif
        ));

        // A profile folder of the add-in that holds nothing leaves the install's the one looked in.
        std::fs::create_dir_all(profile.join("AddIns/DAO_PRC_EP_1")).unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "DAO_PRC_EP_1"),
            &ep1_cif
        ));

        // Disabled Type 2 campaign -> None even though .cif exists on disk
        let dis_cif = game.join("Addins/dao_prc_dis/module/dao_prc_dis.cif");
        std::fs::create_dir_all(dis_cif.parent().unwrap()).unwrap();
        std::fs::write(&dis_cif, b"GFF ").unwrap();
        assert!(module_cif_path(&game, Some(&profile), "DAO_PRC_DIS").is_none());
        assert!(!module_file_opens_with_profile(&game, Some(&profile), "DAO_PRC_DIS"));

        // Enabled Type 1 content add-in -> None even though .cif exists on disk
        let content_cif = game.join("Addins/dao_prc_content/module/dao_prc_content.cif");
        std::fs::create_dir_all(content_cif.parent().unwrap()).unwrap();
        std::fs::write(&content_cif, b"GFF ").unwrap();
        assert!(module_cif_path(&game, Some(&profile), "DAO_PRC_CONTENT").is_none());

        // Unregistered Addins folder -> None
        let unreg_cif = game.join("Addins/dao_prc_unreg/module/dao_prc_unreg.cif");
        std::fs::create_dir_all(unreg_cif.parent().unwrap()).unwrap();
        std::fs::write(&unreg_cif, b"GFF ").unwrap();
        assert!(module_cif_path(&game, Some(&profile), "DAO_PRC_UNREG").is_none());

        // A module of the profile's modules folder opens from there, before the install's.
        let own_cif = profile.join("modules/My Module/MyModule.cif");
        std::fs::create_dir_all(own_cif.parent().unwrap()).unwrap();
        std::fs::write(&own_cif, b"GFF ").unwrap();
        assert!(same_file(module_cif_path(&game, Some(&profile), "My Module"), &own_cif));

        // LoadModule's last try (0x005D95C0): the module's file under the install's modules folder named
        // campaign.cif.
        let last_try = game.join("modules/campaign.cif/dao_prc_unreg.cif");
        std::fs::create_dir_all(last_try.parent().unwrap()).unwrap();
        std::fs::write(&last_try, b"GFF ").unwrap();
        assert!(same_file(
            module_cif_path(&game, Some(&profile), "DAO_PRC_UNREG"),
            &last_try
        ));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn is_module_add_in_enabled_requires_enabled_type_two() {
        use paragon_formats::addins::AddInRecord;

        let make = |uid: &str, kind: i32, enabled: bool| AddInRecord {
            uid: uid.into(),
            kind,
            enabled,
            ..AddInRecord::default()
        };
        let records = [
            make("DAO_PRC_EP_1", 2, true),
            make("DAO_PRC_DIS", 2, false),
            make("DAO_PRC_CP_1", 1, true),
        ];
        assert!(is_module_add_in_enabled(&records, "dao_prc_ep_1"));
        assert!(!is_module_add_in_enabled(&records, "DAO_PRC_DIS"));
        assert!(!is_module_add_in_enabled(&records, "DAO_PRC_CP_1"));
        assert!(!is_module_add_in_enabled(&records, "single player"));
    }

    /// `world_of_module` reads `<stripped>.cif` through `install` (honoring overrides/patches/`ModOverlays`) and loads
    /// property tables before `hero_template_script` initializes the hero.
    #[test]
    fn world_of_module_reads_overridden_cif_and_loads_property_tables_before_hero_template() {
        struct OrderCheck {
            saw_tables_before_template: std::cell::Cell<bool>,
            tables_requested: std::cell::Cell<bool>,
        }
        impl paragon_core::world::game::Data for OrderCheck {
            fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
                if table == paragon_core::tables::TABLE_PROPERTIES {
                    self.tables_requested.set(true);
                }
                None
            }
            fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
                if resref.eq_ignore_ascii_case("default_player.utc") {
                    self.saw_tables_before_template.set(self.tables_requested.get());
                }
                None
            }
        }

        let root = std::env::temp_dir().join(format!("paragon-world-module-cif-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");
        let sp_cif = game.join("modules/single player/singleplayer.cif");
        std::fs::create_dir_all(sp_cif.parent().unwrap()).unwrap();
        std::fs::write(&sp_cif, minimal_cif("disk_module_script", "disk_entry")).unwrap();

        let index = paragon_assets::Index::build(&game, Some(&profile), None).unwrap();
        index.add_virtual_file(
            "mod_override",
            "singleplayer.cif",
            minimal_cif("override_module_script", "override_entry"),
        );

        let check = OrderCheck {
            saw_tables_before_template: std::cell::Cell::new(false),
            tables_requested: std::cell::Cell::new(false),
        };
        let world = world_of_module(&game, &index, &profile, SINGLE_PLAYER_MODULE, &check, |_| {});
        assert!(
            check.saw_tables_before_template.get(),
            "read_property_tables must run before hero_template_script"
        );
        assert_eq!(world.module_lists().entry_area, "override_entry");
        assert_eq!(
            world.script_state(world.module()).unwrap().script,
            "override_module_script"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// `CCModule::ReadCifAreaLists` (0x006048B0) and `CCModule::LoadCampaignCif` (0x00604E30): add-in module scripts
    /// (17104) are never de-duplicated against the campaign script or earlier add-ins, and both campaign and add-in
    /// client scripts (17105) are recorded in add-in order with empty names skipped.
    #[test]
    fn world_of_module_keeps_duplicate_add_in_scripts_and_collects_client_scripts() {
        let root = std::env::temp_dir().join(format!("paragon-addin-scripts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");

        let settings = profile.join("Settings");
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::write(
            settings.join("AddIns.xml"),
            "<AddInsList>\n\
             \x20 <AddInItem UID=\"dlc_one\" Name=\"One\" ExtendedModuleUID=\"Single Player\" Priority=\"100\" Enabled=\"1\" Format=\"1\"><Type>1</Type><GameVersion>1.0</GameVersion></AddInItem>\n\
             \x20 <AddInItem UID=\"dlc_two\" Name=\"Two\" ExtendedModuleUID=\"Single Player\" Priority=\"200\" Enabled=\"1\" Format=\"1\"><Type>1</Type><GameVersion>1.0</GameVersion></AddInItem>\n\
             \x20 <AddInItem UID=\"dlc_three\" Name=\"Three\" ExtendedModuleUID=\"Single Player\" Priority=\"300\" Enabled=\"1\" Format=\"1\"><Type>1</Type><GameVersion>1.0</GameVersion></AddInItem>\n\
             \x20 <AddInItem UID=\"dlc_empty\" Name=\"Empty\" ExtendedModuleUID=\"Single Player\" Priority=\"400\" Enabled=\"1\" Format=\"1\"><Type>1</Type><GameVersion>1.0</GameVersion></AddInItem>\n\
             </AddInsList>\n",
        )
        .unwrap();

        let sp_cif = game.join("modules/single player/singleplayer.cif");
        std::fs::create_dir_all(sp_cif.parent().unwrap()).unwrap();
        std::fs::write(&sp_cif, cif_with_scripts("sp_module", "sp_client", "start_area")).unwrap();

        for (uid, script, client) in [
            ("dlc_one", "SP_MODULE", "dlc_client_a"),
            ("dlc_two", "shared_ext", "dlc_client_a"),
            ("dlc_three", "SHARED_EXT", ""),
            ("dlc_empty", "", "dlc_client_b"),
        ] {
            let path = game.join(format!("AddIns/{uid}/module/{uid}.cif"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, cif_with_scripts(script, client, "")).unwrap();
        }

        let index = paragon_assets::Index::build(&game, Some(&profile), None).unwrap();
        let world = world_of_module(
            &game,
            &index,
            &profile,
            SINGLE_PLAYER_MODULE,
            &paragon_core::world::game::NoTables,
            |_| {},
        );
        let lists = world.module_lists();
        assert_eq!(lists.add_in_scripts, ["SP_MODULE", "shared_ext", "SHARED_EXT"]);
        assert_eq!(lists.client_script, "sp_client");
        assert_eq!(
            lists.add_in_client_scripts,
            ["dlc_client_a", "dlc_client_a", "dlc_client_b"]
        );
        let run_order: Vec<&str> = lists.client_scripts().collect();
        assert_eq!(run_order, ["sp_client", "dlc_client_a", "dlc_client_a", "dlc_client_b"]);

        let _ = std::fs::remove_dir_all(&root);
    }

    /// `CCModule::PreloadCifResources` (0x00602780) + `OfferManager::GetAddInUidsForModule` (0x0049F830):
    /// offer `.cif`s (such as `dao_prc_ocp_2.cif` -> `module_o_shl`) are appended after enabled add-in `.cif`s
    /// and ordered by ascending priority when collecting scripts and variables.
    #[test]
    fn world_of_module_appends_offer_cifs_after_add_ins_in_priority_order() {
        let root = std::env::temp_dir().join(format!("paragon-offer-cifs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");

        let settings = profile.join("Settings");
        std::fs::create_dir_all(&settings).unwrap();
        std::fs::write(
            settings.join("AddIns.xml"),
            "<AddInsList>\n\
             \x20 <AddInItem UID=\"dao_prc_cp_1\" Name=\"CP1\" ExtendedModuleUID=\"Single Player\" Priority=\"100\" Enabled=\"1\" Format=\"1\"><Type>1</Type><GameVersion>1.0</GameVersion></AddInItem>\n\
             </AddInsList>\n",
        )
        .unwrap();
        std::fs::write(
            settings.join("offers.xml"),
            "<OfferList>\n\
             \x20 <OfferItem UID=\"DAO_PRC_OCP_2\" ExtendedModuleUID=\"Single Player\" Priority=\"200\" Presentation=\"1\"><Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion></OfferItem>\n\
             \x20 <OfferItem UID=\"DAO_PRC_OCP_1\" ExtendedModuleUID=\"Single Player\" Priority=\"100\" Presentation=\"1\"><Price>0</Price><Type>1</Type><GameVersion>1.0</GameVersion></OfferItem>\n\
             \x20 <OfferItem UID=\"DAO_PRC_TYPE0\" ExtendedModuleUID=\"Single Player\" Priority=\"50\" Presentation=\"1\"><Price>0</Price><Type>0</Type><GameVersion>1.0</GameVersion></OfferItem>\n\
             </OfferList>\n",
        )
        .unwrap();

        let sp_cif = game.join("modules/single player/singleplayer.cif");
        std::fs::create_dir_all(sp_cif.parent().unwrap()).unwrap();
        std::fs::write(&sp_cif, cif_with_scripts("sp_module", "sp_client", "start_area")).unwrap();

        for (rel, script, client) in [
            (
                "AddIns/dao_prc_cp_1/module/dao_prc_cp_1.cif",
                "module_cp_1",
                "client_cp_1",
            ),
            (
                "Offers/dao_prc_ocp_1/module/dao_prc_ocp_1.cif",
                "module_o_kco",
                "client_o_kco",
            ),
            (
                "Offers/dao_prc_ocp_2/module/dao_prc_ocp_2.cif",
                "module_o_shl",
                "client_o_shl",
            ),
            ("Offers/dao_prc_type0/module/dao_prc_type0.cif", "ignored_type0", ""),
        ] {
            let path = game.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, cif_with_scripts(script, client, "")).unwrap();
        }

        let index = paragon_assets::Index::build(&game, Some(&profile), None).unwrap();
        let world = world_of_module(
            &game,
            &index,
            &profile,
            SINGLE_PLAYER_MODULE,
            &paragon_core::world::game::NoTables,
            |_| {},
        );
        let lists = world.module_lists();
        assert_eq!(lists.add_in_scripts, ["module_cp_1", "module_o_kco", "module_o_shl"]);
        assert_eq!(
            lists.add_in_client_scripts,
            ["client_cp_1", "client_o_kco", "client_o_shl"]
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// `CCPlayer::CreateHero` (`0x0069D910`) -> `CCObject::ReadFields` (`0x0069AAD0`) applies the
    /// `Tag` from `default_player.utc`, so campaigns overriding `default_player.utc` (e.g. Leliana's
    /// Song with `Tag = "player_leliana"`) register the hero under that tag for cutscenes, dialogs,
    /// and scripts instead of leaving it stuck at `"player"`.
    #[test]
    fn hero_template_script_applies_template_tag_and_reindexes_hero() {
        struct LelianaTemplate;

        impl paragon_core::world::game::Data for LelianaTemplate {
            fn object_template(&self, resref: &str) -> Option<paragon_core::world::game::ObjectTemplate> {
                resref
                    .eq_ignore_ascii_case("default_player.utc")
                    .then(|| paragon_core::world::game::ObjectTemplate {
                        tag: "player_leliana".to_owned(),
                        script: "player_core".to_owned(),
                        ..Default::default()
                    })
            }
        }

        let root = std::env::temp_dir().join(format!("paragon_hero_tag_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let index = paragon_assets::Index::build(&root, None, None).unwrap();

        let mut world = super::World::default();
        let hero = world.hero();
        assert_eq!(world.get(hero).unwrap().tag, "player");

        assert!(super::hero_template_script(
            &mut world,
            &index,
            hero,
            "default_player",
            &LelianaTemplate,
        ));
        assert_eq!(world.get(hero).unwrap().tag, "player_leliana");
        assert_eq!(world.by_tag("player_leliana", 0), Some(hero));
        assert_eq!(world.by_tag("player", 0), None);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn normalize_module_name_covers_all_official_campaigns() {
        for (raw, expected) in [
            ("Single Player", "single player"),
            ("dao_prc_ep_1", "DAO_PRC_EP_1"),
            ("dao_prc_drk", "DAO_PRC_DRK"),
            ("dao_prc_lel", "DAO_PRC_LEL"),
            ("dao_prc_gib", "DAO_PRC_GIB"),
            ("dao_prc_str", "DAO_PRC_STR"),
        ] {
            assert_eq!(super::normalize_module_name(raw), expected, "{raw}");
        }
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
        // The add-ins whose areas are asked for: enabled (the settings' answer) and read whole (the install's).
        let records = crate::add_ins::records_with_profile(docs.as_deref(), &install, &game, |_| None);
        let playable = |uid: &str| {
            install.whole(uid)
                && records
                    .iter()
                    .flatten()
                    .any(|record| record.enabled && record.uid.eq_ignore_ascii_case(uid))
        };
        if !playable("DAO_PRC_CP_2") || !playable("DAO_PRC_CP_1") {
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
