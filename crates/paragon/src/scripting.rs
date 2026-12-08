//! The game's behaviour, Paragon's side (dev/plan.md, workstreams 4 to 6): the script world
//! (`paragon-core`'s `World`), the app's own Bevy world with its objects as entities, its events dispatched each
//! frame, and each creature's current command carried out on its entity: an animation played
//! from its clips for its length and loops, a wait waited. A command Paragon cannot carry out yet
//! ends at once as failed (`COMMAND_FAILED`), so a queue never stalls on it.
//!
//! The scripts are the install's, decoded by core (DAOLib #166); while the script functions they
//! call are being filled in (#11), the ambient stand-in (`creature/ambient.rs`) gives the commands the
//! ambient system would.

pub(crate) mod abilities;
pub(crate) mod ambient;
pub(crate) mod approach;
pub(crate) mod attack;
pub(crate) mod body_overlay;
pub(crate) mod chargen;
pub(crate) mod commands;
pub(crate) mod death;
pub(crate) mod install_data;
pub(crate) mod objects;
pub(crate) mod performer;
pub(crate) mod plots;
pub(crate) mod route;
pub(crate) mod rules;
pub(crate) mod scene_model;
pub(crate) mod world_pass;
// The remote control's paragon/use_item and paragon/levelup call these (the interface will too).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
pub mod spending;

pub use objects::{Draws, ObjectDrawings};

use abilities::abilities_frame;
use ambient::hero_at_camera;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use chargen::new_game;
use commands::{
    active_wanted, carry_out, clear_paths, hard_stops, setup_movement_paths, show_active, stance, test_move,
};
use death::{controller_off, corpse_fades, death_hooks, death_noticed, death_restarted, die, fade_corpses};
use install_data::InstallData;
use paragon_core::app::host_orders::HostOrders;
use paragon_core::scripting::delivery::InstalledScriptHost;
use paragon_core::world::World;
use paragon_core::world::resources::{ScriptDelivery, WorldNotes};
use paragon_data::tables::Tables;
use performer::effects::effect_poses;
use performer::{
    clips::fetch_clips, combat_moves::additive_animations, combat_moves::evade, level_of_detail::lod_bands,
    level_of_detail::scene_fades, mode_trees::appear_clips, mode_trees::apply_mode_trees, places::draw_places,
    places::mark_named_nodes, places::places_to_world, places::teleport_drawings, play_rows::PlayRow,
    play_rows::animation_requests, play_rows::freeze_statues, play_rows::give_kept_rows, play_rows::idle_twitch,
    play_rows::play_rows, play_rows::saved_animations, play_rows::start_rows, play_rows::statues,
    stepping::trace_clips, weapons::hang_weapons, weapons::move_weapons,
};
use std::sync::Arc;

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
    seed_achievements(&mut world, install);
    // The property definitions (CreatureProperties::LoadDefinitions 0x007964F0) are read when the engine starts.
    with_world_functions(&mut world, install, &ScriptCache::default(), None, |f| {
        paragon_core::world::properties::read_property_tables(f.game.world, f.game.tables());
    });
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

/// The single player campaign's module name: the one module Paragon's module load makes ([`world_of_campaign`]).
pub const SINGLE_PLAYER_MODULE: &str = "single player";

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
fn seed_achievements(world: &mut World, install: &paragon_assets::Index) {
    let own = crate::save::profile::profile_file();
    if let Some(profile) = crate::save::profile::OwnProfile::read(&own) {
        profile.apply(world.interface_mut());
        info!(
            "profile: {}: {} achievements unlocked ({} by id)",
            own.display(),
            world.interface().achievement_names.len(),
            world.interface().achievements.len()
        );
        return;
    }
    let Some(profile) = paragon_assets::Profile::read_player() else {
        return;
    };
    let ui = world.interface_mut();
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

/// The game's diagnostics noted since the last frame, written as warnings ([`paragon_core::world::World::take_notes`]).
fn log_notes(notes: Option<ResMut<WorldNotes>>) {
    let Some(mut notes) = notes else { return };
    if notes.0.is_empty() {
        return;
    }
    for line in notes.0.drain(..) {
        warn!("game: {line}");
    }
}

/// Whether this turn needs the idle twitch rules to roll a countdown or queue orders.
#[derive(Resource, Default)]
struct TwitchNeedsRules(bool);

fn twitch_needs_rules(frame: Res<TwitchNeedsRules>) -> bool {
    frame.0
}

/// Advance an existing idle countdown. Its first roll, command resets and expired countdowns go through the
/// core rule, which owns the random draws, weapons and order queue.
fn tick_idle_countdown(
    pass: Res<world_pass::PassCreature>,
    time: Option<Res<Time>>,
    install: Option<Res<crate::world::level::Install>>,
    slice: Res<paragon_core::ai::ai_slice::SliceState>,
    party: Res<paragon_core::game::party::PartyData>,
    mut needs_rules: ResMut<TwitchNeedsRules>,
    body: TwitchBody,
) {
    use paragon_core::animation::idle_twitch::{can_tick_countdown, tick_countdown};
    let TwitchBody {
        objects,
        drawings,
        ids,
        rows,
        parts,
        mut countdowns,
        resets,
    } = body;
    needs_rules.0 = false;
    let (Some(time), Some(_)) = (time, install) else { return };
    if objects.entity(pass.id).is_some_and(|e| resets.contains(e)) {
        needs_rules.0 = true;
        return;
    }
    let Some(entity) = pass.entity else { return };
    let (Ok(draws), Some(rows)) = (drawings.get(entity), rows.of(entity)) else {
        return;
    };
    let Ok(id) = ids.get(draws.0) else { return };
    let Some(object) = objects.entity(id.0) else { return };
    let Ok(mut countdown) = countdowns.get_mut(object) else {
        needs_rules.0 = true;
        return;
    };
    let Ok((_, place, activity, creature, orders)) = parts.get(object) else {
        return;
    };
    if !can_tick_countdown(creature, orders, Some(rows.current())) {
        return;
    }
    let Some(place) = place else { return };
    let nearby = || {
        party
            .membership
            .active()
            .iter()
            .filter_map(|&m| objects.entity(m))
            .any(|m| {
                parts.get(m).is_ok_and(|(object, place_of_member, ..)| {
                    use paragon_core::world::state::object::ObjectType;
                    object.kind == ObjectType::Creature
                        && place_of_member.is_some_and(|member| {
                            let delta = place.position - member.position;
                            delta.x * delta.x + delta.y * delta.y < 2500.0
                        })
                })
            })
    };
    if activity.is_none_or(|a| a.ai_level.level < 2) && !nearby() {
        return;
    }
    let elapsed = slice.update_ms(id.0, paragon_core::ai::ai_slice::ms_of(time.delta_secs())) as i32;
    let mut left = *countdown;
    if tick_countdown(&mut left, elapsed) {
        needs_rules.0 = true;
    } else if *countdown != left {
        *countdown = left;
    }
}

type TwitchParts = (
    &'static paragon_core::world::state::object::Object,
    Option<&'static paragon_core::world::state::object::place::Place>,
    Option<&'static paragon_core::world::state::activity::Activity>,
    Option<&'static paragon_core::game::combat::CreatureData>,
    Option<&'static paragon_core::game::commands::queue::Orders>,
);

#[derive(bevy::ecs::system::SystemParam)]
struct TwitchBody<'w, 's> {
    objects: Res<'w, paragon_core::world::state::object_table::Objects>,
    drawings: Query<'w, 's, &'static Draws, (With<performer::Performer>, With<crate::creature::clipset::ClipSet>)>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    rows: crate::creature::clipset::Rows<'w, 's>,
    parts: Query<'w, 's, TwitchParts>,
    countdowns: Query<'w, 's, &'static mut paragon_core::animation::idle_twitch::TwitchCountdown>,
    resets: Query<'w, 's, (), With<paragon_core::animation::idle_twitch::TwitchReset>>,
}

/// The client options the scripts read, ordered to the rules (core's `HostOrders`, made the world's at the frame's
/// head): the graphics detail (`GetGraphicsDetailLevel`, 0x00654CE0), AutoPauseCombat (+0xB8), ShowSpecialMoveFloaties
/// (+0xF8) and PlotAssist (+0xA8) of `ClientOptions` (0x00C32938), each read by its getter at the call, so as the
/// Options screen has them now and not as an OK last kept them (core's `Options::script_read`): given each frame from
/// the interface's options, which hold the screen's changes (a new world after a load has its own start values until
/// the next head); before those are loaded, the player's DragonAge.ini with Paragon's kept changes over it
/// (options.rs), read once.
#[cfg(feature = "gui")]
fn client_options(
    tree: Option<Res<crate::ui::gui::SharedTree>>,
    mut orders: ResMut<HostOrders>,
    mut start: Local<Option<paragon_core::gui::panels::options::ScriptRead>>,
) {
    let live = tree.and_then(|tree| {
        let t = tree.0.lock().unwrap();
        t.options.loaded().then(|| t.options.script_read())
    });
    let read = live.unwrap_or_else(|| *start.get_or_insert_with(|| crate::ui::options::load().script_read()));
    orders.set_client_options(read);
}

/// [`client_options`] without the interface: no screen changes an option, so the files' values, read once.
#[cfg(not(feature = "gui"))]
fn client_options(
    mut orders: ResMut<HostOrders>,
    mut start: Local<Option<paragon_core::gui::panels::options::ScriptRead>>,
) {
    let read = *start.get_or_insert_with(|| crate::ui::options::load().script_read());
    orders.set_client_options(read);
}

/// What the scripts did lately, numbered from 1: events delivered and commands begun and ended,
/// the last thousand kept (for the remote control's `paragon/trace`).
#[derive(Resource, Default)]
pub struct ScriptTrace {
    lines: std::collections::VecDeque<(u64, String)>,
    next: u64,
}

// Read by the remote control alone (remote.rs).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
impl ScriptTrace {
    pub fn push(&mut self, line: String) {
        self.next += 1;
        self.lines.push_back((self.next, line));
        if self.lines.len() > 1000 {
            self.lines.pop_front();
        }
    }

    /// The lines after the `after`th.
    pub fn since(&self, after: u64) -> impl Iterator<Item = (u64, &str)> {
        self.lines
            .iter()
            .filter(move |(n, _)| *n > after)
            .map(|(n, l)| (*n, l.as_str()))
    }

    pub fn last(&self) -> u64 {
        self.next
    }
}

/// The scripts read so far, by name, shared by the event dispatcher, the conversations and the machine installed in the
/// script world ([`InstallHost`]). Locked for one load at a time, never across a script's run: a run may raise an event
/// at once, whose handler loads in turn.
#[derive(Resource, Default, Clone)]
pub struct ScriptCache(Arc<std::sync::Mutex<HashMap<String, Option<Arc<paragon_core::scripting::machine::Script>>>>>);

#[cfg(test)]
impl ScriptCache {
    /// A cache holding `script` under its name, as a read from the install leaves one: for a test that gives a creature
    /// a script the install does not have.
    pub(crate) fn holding(script: paragon_core::scripting::machine::Script) -> Self {
        let cache = Self::default();
        cache
            .0
            .lock()
            .unwrap()
            .insert(script.name.to_ascii_lowercase(), Some(Arc::new(script)));
        cache
    }
}

/// The install's scripts and tables as the script world's own machine (`paragon_core::scripting::delivery::ScriptHost`,
/// the exe's one `CVirtualMachine`): what core runs an event with when it is raised at once inside a call that was
/// handed no scripts (`World::deliver_now`, `AIMaster::DeliverNow` 0x0064AD80).
pub(crate) struct InstallHost {
    install: Arc<paragon_assets::Index>,
    talks: Option<crate::conversation::dialogue::talks::Talks>,
    cache: ScriptCache,
}

impl paragon_core::scripting::delivery::ScriptHost for InstallHost {
    fn with(
        &self,
        run: &mut dyn FnMut(
            &mut dyn paragon_core::scripting::events::Scripts,
            Option<&dyn paragon_core::world::game::Data>,
        ),
    ) {
        let mut scripts = InstallScripts {
            install: &self.install,
            cache: &self.cache.0,
        };
        let data = InstallData::new(&self.install, self.talks.as_ref());
        run(&mut scripts, Some(&data));
    }
}

/// Installs the script world's machine where it has none, and again once the talk tables exist: before any system of
/// the frame calls into core.
fn ensure_script_host(
    install: Option<Res<crate::world::level::Install>>,
    cache: Option<Res<ScriptCache>>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    delivery: Option<ResMut<ScriptDelivery>>,
    mut with_talks: Local<bool>,
) {
    let (Some(install), Some(cache), Some(mut delivery)) = (install, cache, delivery) else {
        return;
    };
    if delivery.host.is_some() && *with_talks == talks.is_some() {
        return;
    }
    *with_talks = talks.is_some();
    let host = InstallHost {
        install: install.0.clone(),
        talks: talks.as_deref().cloned(),
        cache: (*cache).clone(),
    };
    delivery.host = Some(InstalledScriptHost(Arc::new(host)));
}

/// Runs a script at once for `caller` (`OBJECT_SELF`), as the engine's RunScript does for a conversation's condition or
/// action (0x00A31E70; through the core's rules: `Conversation::RunAction`'s call at 0x007EEE37 and
/// `RunLineConditionScript`'s at 0x007F04FA): the int it returns, if it returns one.
pub(crate) fn run_now_in(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    name: &str,
    caller: u32,
) -> Result<Option<i32>, String> {
    use paragon_core::scripting::events::Scripts as _;
    // `RunScript` (0x00A31E70) hands the name to `LoadScript` as it is (the call at 0x00A31EE7, which adds ".ncs"
    // itself), so a name given with its extension finds no script and the run answers 0.
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let script = scripts.load(name).ok_or_else(|| format!("no script {name}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::scripting::delivery::functions(world);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = Some(&data);
    let mut machine = paragon_core::scripting::machine::Machine::default();
    machine.caller = caller;
    let result = machine.run(&script, &mut functions);
    for line in functions.game.take_printed() {
        info!("script: {line}");
    }
    result.map_err(|e| e.to_string())?;
    // A run that left more than a returned value counts as not run (0x00A32075, `RunScript` answers 0).
    if !machine.left_balanced() {
        return Err(format!(
            "script {name} left {} cells on the stack",
            machine.stack().len()
        ));
    }
    Ok(machine.return_integer()) // GetReturnInteger 0x00A2D1B0
}

/// Runs an object's script on an event at once (not queued), as the engine does for the character
/// creation screen's events (CScriptEvent run on the module, DAOLib dev/CHARGEN.md): the log the
/// scripts wrote. Events they queue in turn are left for the dispatcher.
pub fn event_now(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    event: paragon_core::scripting::events::EventData,
) -> Result<Vec<String>, String> {
    // `RunEventScript` 0x00698960 (DeliverNow, 0x0064AD80).
    event_now_with(world, install, cache, talks, target, event, None)
}

/// [`event_now`] for an event with its own script (the wstring at the event's +0x2C, which the engine runs in place of
/// the object's own where the event has one: `RunEventScript` 0x00698960, DAOLib dev/script_commands/events.md; no row
/// of engineevents.gda names a script for the numbers the scripts' own events have). Over a bare world, as the aim's
/// target event is run through the seam (scripting/rules.rs).
pub fn event_now_with(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    event: paragon_core::scripting::events::EventData,
    own: Option<&str>,
) -> Result<Vec<String>, String> {
    use paragon_core::scripting::events::Scripts as _;
    let name = own
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| world.script_state(target).map(|o| o.script.clone()))
        .unwrap_or_default();
    if name.is_empty() {
        return Err(format!("object {target} has no script"));
    }
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let script = scripts.load(&name).ok_or_else(|| format!("no script {name}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::scripting::delivery::functions(world);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = Some(&data);
    let result = paragon_core::scripting::events::run_event(&mut functions, &script, target, event);
    let log = functions.game.take_printed();
    result.map_err(|e| e.to_string())?;
    Ok(log)
}

/// The player's order to use an ability queued as `QueuePlayerCommand` does (0x0073D060), with QueueCommand's modal
/// check run at once inside it (0x0073CEF3): a mode of the ability's condition group is switched off, its DEACTIVATE
/// event delivered, before this returns. What the scripts print is logged. The remote control's orders are its only
/// caller.
#[cfg(feature = "remote")]
pub(crate) fn queue_player_order(
    world: &mut World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    object: u32,
    command: paragon_core::game::commands::CommandData,
) -> bool {
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let data = InstallData::new(install, talks);
    let (queued, log) =
        paragon_core::game::combat::modal::queue_player_command_now(world, &mut scripts, &data, object, command);
    for line in log {
        info!("script: {line}");
    }
    queued
}

/// The script functions over the world with the install's scripts and data, for one call; what the scripts print,
/// logged. The seam's `with_game` and `with_scripts` (scripting/rules.rs) call it, and a save's load, which runs the
/// scripts before the app holds the world. It is the one way the player's orders reach the core (`Orders::Attack`,
/// `Talk`, `UseObject`, `OrderReceived`, the move click): their events run at once on the scripts, as
/// `CCObject::RunEventScript` (0x00698960) runs them, and commands.gda's add behaviours are read.
pub(crate) fn with_world_functions<T>(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> T {
    let mut scripts = InstallScripts {
        install,
        cache: &cache.0,
    };
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::scripting::delivery::functions(world);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = Some(&data);
    let answer = call(&mut functions);
    for line in functions.game.take_printed() {
        info!("script: {line}");
    }
    answer
}

/// The creatures' own clock, in seconds: the world's (`WorldClock::now`), which stands while the world is held (a
/// script's cutscene). A command's sub-actions advance by the creature's Update dt, its `ObjectTimer` (+0x2B8)
/// refreshed once per Update (0x006FA1D0 at 0x006BE58D): the world-clock milliseconds since that creature's last Update
/// (DAOLib dev/TURN_BASED.md, "How often a creature's command runs"). In a cut the world timer holds and no creature is
/// updated (0x005D5540(1); the AIMaster pass 0x0064B010 not run: dev/CUTSCENES.md, "What 0x005D5540 does and what a cut
/// holds"), so a command's waits, its clip ends, the approach's timeout and the stall counter stand, and go on after
/// the cut from where they stood. Every Performer timer is on this one clock; the animation players play on the
/// frame's.
pub(crate) fn creature_clock(world: &World) -> f32 {
    world.clock().now as f32
}

/// [`show_active`] with the reading of the rules it is piped from (`active_wanted`): a piped system is named by a set,
/// as a system with an input or an output is no set of its own.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ShowActiveSet;

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        // The rules' world is the app's own: its object table and state installed here, its module, party and hero made
        // (a world moved in before, a test's, is kept).
        if !rules::has_rules(app.world()) {
            World::install(app.world_mut());
        }
        app.add_observer(objects::mark_gone)
            .add_observer(death_noticed)
            .add_observer(death_restarted)
            .init_resource::<ScriptCache>()
            .init_resource::<ScriptTrace>()
            .init_resource::<HostOrders>()
            .init_resource::<crate::frame::ClockHolds>()
            .init_resource::<performer::play_rows::LoopingRows>()
            .add_systems(PreStartup, ensure_script_host)
            .add_systems(First, ensure_script_host)
            .add_systems(First, crate::frame::follow_pause.before(bevy::time::TimeSystems))
            .add_message::<crate::audio::creature_sound::ProjectileSound>()
            .add_message::<crate::audio::creature_sound::StopAllSounds>()
            .add_message::<PlayRow>()
            .add_message::<performer::play_rows::PlayRowNow>()
            .add_message::<performer::play_rows::ReplayRow>()
            // The rows the rules tell the bodies to play at once, which `play_rows` reads with the app's own, the
            // appear clips and what a sync effect's removal left the body to do.
            .add_message::<paragon_core::animation::play::PausePlay>()
            .add_message::<paragon_core::animation::play::IdlePlay>()
            .add_message::<paragon_core::game::effects::suspend::EffectAnimationReplay>()
            .add_message::<paragon_core::animation::clip_events::ClipEventPlay>()
            .add_message::<paragon_core::animation::play::AppearClip>()
            .add_message::<paragon_core::game::effects::sync_pair::Released>()
            // What the rules ask of a creature's walker, carried out after the deaths (`clear_paths`, `hard_stops`,
            // `setup_movement_paths`).
            .add_message::<paragon_core::world::state::movement_controller::PathCleared>()
            .add_message::<paragon_core::world::state::movement_controller::HardStopped>()
            .add_message::<paragon_core::world::state::movement_controller::MovementPathSetUp>()
            // The objects a script placed, whose drawings are put there as a teleport, their emitters told
            // (`teleport_drawings`).
            .add_message::<paragon_core::world::state::movement_controller::Placed>()
            .add_message::<crate::render::vfx::PlaceTeleport>()
            // A statue's change, a script's additive animation and a release from a scene, each read where it was
            // taken.
            .add_message::<paragon_core::world::creature::setters::StatueChange>()
            .add_message::<paragon_core::animation::play::AdditivePlay>()
            .add_message::<paragon_core::conversation::scene_objects::ReleasePlay>()
            // The band pass asked at once, read by the pass at `LodManager::Update`'s point every frame.
            .add_message::<paragon_core::game::performing::BandPassAsked>()
            .add_systems(
                Update,
                (
                    client_options,
                    hero_at_camera,
                    // The world's frame: core's walk, the app's parts at their places (world_pass.rs).
                    world_pass::world_frame,
                    log_notes,
                    evade,
                    effect_poses,
                    appear_clips,
                    play_rows,
                    die,
                    // The drawings put where the world's frame left their objects, those a script placed as a teleport,
                    // before the poses are read from them.
                    teleport_drawings,
                    draw_places,
                    places_to_world,
                    crate::movement::creature_stamps::sync,
                    crate::save::capture::save_slots::autosave,
                    crate::save::capture::save_slots::post_campaign_save,
                )
                    .chain()
                    .in_set(crate::frame::WorldPassSet),
            )
            .add_systems(
                Update,
                chargen::auto_level_party
                    .after(world_pass::world_frame)
                    .run_if(resource_exists::<crate::world::level::Install>)
                    .run_if(chargen::auto_level_requested),
            )
            .add_systems(Update, mark_named_nodes.before(places_to_world))
            .add_systems(Update, start_rows.before(play_rows).after(appear_clips))
            // A restored creature's saved looping row is its load's, before the world's frame resumes its commands; a
            // row kept while a creature was not drawn is given to its drawing first.
            .add_systems(Update, give_kept_rows.before(saved_animations))
            .add_systems(
                Update,
                saved_animations
                    .before(world_pass::world_frame)
                    .run_if(resource_exists::<crate::world::level::Install>),
            )
            .add_systems(
                Update,
                (
                    statues.after(world_pass::world_frame).before(play_rows),
                    freeze_statues.after(play_rows),
                ),
            )
            // What the script world asked of the host: the modes' blend trees, a simulated death's hooks and the
            // physics let go.
            .add_systems(
                Update,
                (
                    apply_mode_trees.after(world_pass::world_frame).before(play_rows),
                    death_hooks.after(die),
                ),
            )
            .add_systems(
                Update,
                (controller_off, clear_paths, hard_stops, setup_movement_paths).after(die),
            )
            // The combat trees switch where the combat state changes (`SetCombatState`'s enter calls `SetCombatTrees`
            // 0x006A7F30 at once, 0x006ABA40), before this frame's commands begin: a move that begins in the frame the
            // state turns would otherwise start under the exploring trees, with a start clip that sets the speed at
            // once (a hurlock's approach, #375). A creature's turn: the twitch at its place (the ambient branch's or
            // the statue block's), the host's part of the statue block (the party's update, movement/follow.rs), and
            // its command step, each acting on the creature whose turn it is. Its combat trees switch before its step
            // begins (`SetCombatState`'s enter calls `SetCombatTrees` 0x006A7F30 at once, 0x006ABA40): a move that
            // begins in the frame the state turns would otherwise start under the exploring trees, with a start clip
            // that sets the speed at once (a hurlock's approach, #375).
            // The client pass's parts the app holds (`ClientAIMaster::Update` 0x0064A2D0): each object's `UpdateFade`
            // before its slot 0x160 (0x0064A44C), so the list the gate reads is this frame's; and last the projectiles'
            // flight (`CProjectileManager::Update` 0x00679D20). The blocked tick, the head of slot 0x160's
            // `UpdateMovement` (`carry_out_frame`), is the walk plugin's, chained before the walk (movement/walk.rs).
            .add_systems(
                world_pass::ClientPass,
                scene_fades.before(crate::creature::update_gate::UpdateGateSet),
            )
            .init_resource::<abilities::ProjectileShapes>()
            .add_systems(
                world_pass::ClientProjectiles,
                (
                    abilities::clear_failed_uses.run_if(abilities::failed_uses_waiting),
                    abilities::read_projectile_shapes,
                    abilities_frame,
                )
                    .chain(),
            )
            .add_schedule(world_pass::schedule(world_pass::CreatureTwitch))
            .add_schedule(world_pass::schedule(world_pass::CreatureStatue))
            .add_schedule(world_pass::schedule(world_pass::CreatureStep))
            .init_resource::<TwitchNeedsRules>()
            .add_systems(
                world_pass::CreatureTwitch,
                (tick_idle_countdown, idle_twitch.run_if(twitch_needs_rules)).chain(),
            )
            .add_systems(world_pass::CreatureStatue, abilities::tick_approach)
            .add_systems(
                world_pass::CreatureStep,
                (
                    stance,
                    // The creature's drawing put where its place is before its step (a script's place, #417); the step
                    // itself reads the rules' place.
                    draw_places,
                    fetch_clips,
                    carry_out,
                    performer::effects::begin_effect_command,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    test_move,
                    new_game.run_if(chargen::new_game_due),
                    active_wanted.pipe(show_active).in_set(ShowActiveSet),
                    // The pause's speed is drawn as the pause becomes the main clip (0x0069B478), the animation's.
                    // A draw's or a sheathing's clip events are handed out at the head of the client pass
                    // (`CCObject::DispatchAnimationEvents` 0x0069A600 to `OnEquipAnimationEvent` 0x006AAC00), before
                    // any creature's update of the frame.
                    move_weapons.before(world_pass::world_frame),
                    // The requests the pass queued are run in its frame (`CCObject::UpdateMovement` 0x00697C90).
                    animation_requests
                        .after(world_pass::world_frame)
                        .before(crate::frame::ModeUpdateSet),
                    hang_weapons.after(move_weapons),
                    additive_animations
                        .after(world_pass::world_frame)
                        .before(crate::frame::ModeUpdateSet),
                    (body_overlay::attach, body_overlay::overlay)
                        .chain()
                        .after(world_pass::world_frame)
                        .before(crate::frame::ModeUpdateSet),
                    corpse_fades.pipe(fade_corpses),
                    // FrameUpdate's tail (0x005D7560), after the mode's update, whose clip events (the game speed) are
                    // read first: the scale of the frame, before `FrameStep`; and `LodManager::Update` (0x00619060)
                    // after the camera's update.
                    game_time_scale
                        .after(crate::frame::ModeUpdateSet)
                        .before(crate::frame::FrameStepSet),
                    lod_bands
                        .in_set(crate::frame::ModeUpdateSet)
                        .after(crate::camera::CameraUpdateSet),
                    scene_model::scene_states.pipe(scene_model::scene_model),
                    #[cfg(feature = "gui")]
                    tutorial_option,
                ),
            )
            // A destroyed object's drawing goes at the end of the frame of its destroy, before a transition's or a
            // load's routine makes the next area's.
            .add_systems(
                Last,
                objects::despawn_gone.before(crate::world::transition::update_loading_mode),
            )
            // `FrameStep` (0x004025C0): the animation manager's update after the frame clock's.
            .add_systems(
                Update,
                step_animation
                    .in_set(crate::frame::FrameStepSet)
                    .after(crate::frame::frame_step),
            )
            // The overlay's weight stepped with the animation's update (`UpdateWeights` 0x00814340), before the clip
            // set weighs its clips.
            .add_systems(
                PostUpdate,
                body_overlay::step_weight.before(crate::creature::clipset::advance),
            );
        if std::env::var_os("PARAGON_ANIM_TRACE").is_some() {
            app.add_systems(Update, trace_clips);
        }
    }
}

/// The game's time scale (`CClientExoApp::FrameUpdate` 0x005D7560): its fade advances by the frame clock's step as
/// `FrameUpdate` reads it (0x005D759B, before `FrameStep` updates the clock), none while the world timer's own step is
/// 0 (the test after `UpdateSound`: the timer frozen by `SetWorldClocksStopped` 0x005D5540, which the game's pause and
/// a cutscene's hold both reach), and a value of 0 or more is the game clock's speed (the world timer's +0x54; the
/// animation manager takes the value as its scale, [`step_animation`]). Only a deathblow's slow motion moves it from
/// 1.0 (core's `time_scale`).
fn game_time_scale(
    mut interface: ResMut<paragon_core::gui::Interface>,
    clock: Res<paragon_core::world::state::timer::WorldClock>,
    mut time: ResMut<Time<Virtual>>,
    frame: Res<Time<crate::frame::Frame>>,
) {
    // Every frame, the scale's fade nearly always at rest.
    let stopped = clock.world_clocks_stopped();
    crate::frame::advance_time_scale(&mut interface.time_scale, stopped, &mut time, frame.delta_secs());
}

/// `FrameStep`'s update of the animation manager (0x004025C0 calls `AnimationManager::Update` 0x0080E280 once the frame
/// clock is updated): the frame clock's new step, scaled by the fade's value of the frame, none while the manager's
/// byte is set (core's `WorldClock::animation_pause`).
fn step_animation(
    interface: Res<paragon_core::gui::Interface>,
    world_clock: Res<paragon_core::world::state::timer::WorldClock>,
    frame: Res<Time<crate::frame::Frame>>,
    mut clock: ResMut<Time<crate::frame::Animation>>,
) {
    crate::frame::step_animation_clock(
        &mut clock,
        frame.delta_secs(),
        interface.time_scale.current(),
        world_clock.animation_pause.paused(),
    );
}

/// The client option `ShowTutorials` (DragonAge.ini [GameOptions], gui_options.rs's `apply` loads the options) ordered
/// to the tutorials' control (core's `HostOrders`, made the world's at the frame's head); on until the options are
/// loaded, as the game starts. Without the interface (PARAGON_GUI=off) there is no tree, and the option stays on.
#[cfg(feature = "gui")]
fn tutorial_option(
    tree: Option<Res<crate::ui::gui::SharedTree>>,
    interface: Res<paragon_core::gui::Interface>,
    mut orders: ResMut<HostOrders>,
    mut loaded: Local<bool>,
) {
    let Some(tree) = tree else { return };
    let mut t = tree.0.lock().unwrap();
    if t.options.loaded() {
        // The training modes seen (ClientOptions +0x1C8, which `SetTrainingMode` 0x00692E90 adds to on leaving a mode
        // and saves, 0x00692F1A..0x00692F6C): kept in Paragon's own options file, never the game's DragonAge.ini. Read
        // once and ordered to the world, then written when the world's word moves.
        const SEEN: &str = "GameOptions.CompletedTraining";

        orders.set_show_tutorials(t.options.number("GameOptions.ShowTutorials") != 0.0);
        let stored = t
            .options
            .get(&["GameOptions", "CompletedTraining"])
            .and_then(|s| s.parse::<u32>().ok());
        if !*loaded {
            *loaded = true;
            orders.add_completed_training(stored.unwrap_or(0));
        }
        // The world's word as the next head leaves it: what it holds joined with what is ordered and not yet taken.
        let completed = interface.completed_training | orders.completed_training_waiting();
        if stored != Some(completed) && (stored.is_some() || completed != 0) {
            t.options.set(SEEN, &completed.to_string());
            crate::ui::options::commit(&mut t.options);
        }
    }
}

/// Where the dispatcher finds scripts: the install's `.ncs`, decoded by core (DAOLib #166) and
/// taken by the machine, each once; one that does not read or decode is named in the log once.
struct InstallScripts<'a> {
    install: &'a paragon_assets::Index,
    cache: &'a std::sync::Mutex<HashMap<String, Option<Arc<paragon_core::scripting::machine::Script>>>>,
}

impl InstallScripts<'_> {
    /// `load`, a failure reported at `level` (a list script's absence is expected: `load_list_script`).
    fn load_reporting(&self, name: &str, quiet: bool) -> Option<Arc<paragon_core::scripting::machine::Script>> {
        let key = name.to_ascii_lowercase();
        let mut cache = self.cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
        let made = load_script(self.install, &key);
        if let Err(e) = &made {
            if quiet {
                debug!("script {key}: {e}");
            } else {
                warn!("script {key}: {e}");
            }
        }
        let made = made.ok().map(Arc::new);
        cache.insert(key, made.clone());
        made
    }
}

impl paragon_core::scripting::events::Scripts for InstallScripts<'_> {
    fn load(&mut self, name: &str) -> Option<Arc<paragon_core::scripting::machine::Script>> {
        self.load_reporting(name, false)
    }

    fn load_list_script(&mut self, name: &str) -> Option<Arc<paragon_core::scripting::machine::Script>> {
        self.load_reporting(name, true)
    }
}

/// A script from the install: its instructions decoded and each taken as the machine's.
fn load_script(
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

/// The party leaves its area: the controlled creature's EXIT to the area it is in, delivered at once, before the area
/// is written (`paragon_core::scripting::events::controlled_exits_area`: 0x0068B050, reached from the area-list swap's
/// first step and from a transition within the list's arrival alike). Exclusive: the event runs on the whole world.
pub(crate) fn exit_area(world: &mut bevy::ecs::world::World) {
    let Some(done) = rules::with_scripts(world, |rules, install, cache, talks| {
        let mut scripts = InstallScripts {
            install,
            cache: &cache.0,
        };
        let data = InstallData::new(install, talks);
        paragon_core::scripting::events::controlled_exits_area(rules, &mut scripts, Some(&data))
    }) else {
        return;
    };
    for line in done.log {
        info!("script: {line}");
    }
    let now = rules::rules(world).clock().now;
    if let Some(mut trace) = world.get_resource_mut::<ScriptTrace>() {
        trace_ran(&mut trace, now, done.ran);
    }
}

/// `PARAGON_SCRIPT_TRACE`, read once: the creatures' steps ask it every turn.
pub(crate) fn script_trace() -> bool {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TRACE.get_or_init(|| std::env::var_os("PARAGON_SCRIPT_TRACE").is_some())
}

/// The scripts a dispatch ran, traced (PARAGON_SCRIPT_TRACE's lines) and their failures logged.
pub(crate) fn trace_ran(
    trace: &mut ScriptTrace,
    now: f64,
    ran: Vec<(String, u32, i32, Result<(), paragon_core::scripting::machine::Error>)>,
) {
    for (name, target, kind, result) in ran {
        match result {
            Ok(()) => trace.push(format!("{now:.2} s: event {kind} to {target}: {name}")),
            Err(e) => {
                trace.push(format!("{now:.2} s: event {kind} to {target}: {name} failed: {e}"));
                warn!("script {name} on event {kind} of {target}: {e}");
            }
        }
    }
}

/// One pass of the time slice as PARAGON_SLICE_PROFILE logs it (target `slice`): a line per level that lists anybody
/// (how many it reached of how many, the microseconds its creatures took against the budget left it), then a line per
/// listed creature (what its update took, and the named parts of that update: the route search and its grid copy).
pub(crate) fn log_slice(report: &paragon_core::ai::ai_slice::FrameReport, at: f32) {
    for (level, l) in report.levels.iter().enumerate().rev().filter(|(_, l)| l.listed > 0) {
        info!(
            target: "slice",
            "{at:.3} s level {level}: reached {}/{}, took {} us of {} (table {})",
            l.reached,
            l.listed,
            l.charged_us,
            l.budget_us,
            paragon_core::ai::ai_slice::LEVEL_BUDGET_US[level]
        );
    }
    for c in &report.creatures {
        let parts: Vec<String> = c.parts.iter().map(|(p, us)| format!("{p} {us} us")).collect();
        info!(
            target: "slice",
            "{at:.3} s level {} object {}: {} took {} us{}{}",
            c.level,
            c.id,
            if c.reached { "ran," } else { "skipped," },
            c.charge_us,
            if parts.is_empty() { "" } else { "; " },
            parts.join(", ")
        );
    }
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
mod clock_tests {
    use super::creature_clock;

    /// A creature's command timers run on the world's clock, which stands while a script's cutscene holds the world
    /// (the creature's Update dt is world time, DAOLib dev/TURN_BASED.md; a cut holds the world timer and every Update,
    /// dev/CUTSCENES.md): a wait due 2 s after it began, 1 s before a 5 s cut, is still 1 s off after it, not done at
    /// once.
    #[test]
    fn a_commands_wait_stands_through_a_cutscene() {
        let mut world = paragon_core::world::World::default();
        world.tick(10.0);
        let until = creature_clock(&world) + 2.0;
        world.tick(11.0);
        world.load_cutscene("cut".to_owned(), Vec::new());
        world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        world.tick(13.0);
        world.tick(16.0);
        assert_eq!(creature_clock(&world), 11.0, "the clock stands in the cut");
        world.mark_cutscene_finished();
        world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        world.tick(16.5);
        assert!(
            creature_clock(&world) < until,
            "half a second after the cut, the wait goes on"
        );
        world.tick(17.0);
        assert!(creature_clock(&world) >= until, "and ends 1 s after it");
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
