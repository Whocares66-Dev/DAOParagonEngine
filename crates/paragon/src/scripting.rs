//! The game's behaviour, Paragon's side (dev/plan.md, workstreams 4 to 6): the script world
//! (`paragon-core`'s `World`) kept as a resource beside the entities, its events dispatched each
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
pub(crate) mod performer;
pub(crate) mod plots;
pub(crate) mod route;
pub(crate) mod scene_model;
pub(crate) mod world_pass;
// The remote control's paragon/use_item and paragon/levelup call these (the interface will too).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
pub mod spending;

use abilities::abilities_frame;
use ambient::hero_at_camera;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use chargen::new_game;
use commands::{
    carry_out, carry_out_frame, clear_paths, hard_stops, setup_movement_paths, show_active, stance, test_move,
};
use death::{controller_off, death_hooks, die, fade_corpses};
use install_data::InstallData;
use paragon_core::world::World;
use performer::effects::effect_poses;
use performer::{
    clips::fetch_clips, combat_moves::additive_animations, combat_moves::bound_to_cut,
    combat_moves::deathblow_safe_places, combat_moves::evade, level_of_detail::lod_bands, level_of_detail::scene_fades,
    mode_trees::appear_clips, mode_trees::apply_mode_trees, places::mark_named_nodes, places::place_early,
    places::places_to_world, play_rows::PlayRow, play_rows::animation_requests, play_rows::effect_animation_replays,
    play_rows::freeze_statues, play_rows::idle_plays, play_rows::idle_twitch, play_rows::pause_plays,
    play_rows::play_rows, play_rows::start_rows, play_rows::statues, stepping::trace_clips, weapons::hang_weapons,
    weapons::move_weapons,
};
use std::sync::Arc;

/// The world as the scripts see it.
#[derive(Resource, Default)]
pub struct ScriptWorld(pub World);

/// The hero's template's script, variables, sound set and looks (`CCPlayer::CreateHero` 0x0069D910 loads `default_player`,
/// or the resref of the record it is given, through `LoadCreatureFromTemplate` 0x0069D790, whose `CCCreature::Load` reads
/// the whole template), as a new game's hero has them, creation's reset makes them again and an import lays them under the
/// saved hero. False where the template cannot be read.
///
/// A world with no creation and no save (a level or an area started directly) keeps the hero this makes: with its template's
/// appearance it is drawn as itself, with its trees and the pause its commands are carried out from (#276: with none, it was
/// drawn as a bare model with no performer, and its commands never began).
pub fn hero_template_script(world: &mut World, install: &daolib_sys::Index, hero: u32, template: &str) -> bool {
    let Some(t) = paragon_data::templates::template_script(install, &format!("{template}.utc")) else {
        return false;
    };
    let Some(h) = world.get_mut(hero) else {
        return false;
    };
    h.script = t.script;
    h.locals = t.locals;
    // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9).
    if let Some(c) = h.creature_data_mut() {
        c.morph_name = paragon_core::animation::character::set_morph_name(&t.head_morph).to_owned();
    }
    // The template load's sound set (0x006C06F0): the template's, until character creation's SetSoundSet.
    paragon_core::world::creature::set_sound_set::load_sound_set(world, hero, &t.sound_set);
    lay_template_looks(world, install, hero, template);
    true
}

/// A creature template's looks laid over a creature, as `CCCreature::Load` reads them from the template that
/// `CCPlayer::LoadCreatureFromTemplate` (0x0069D790) opens: its `Appearance Data`'s appearance and gender, and its race. A
/// save's record laid over after replaces them; creation's choices change them through the scripts.
pub fn lay_template_looks(world: &mut World, install: &daolib_sys::Index, creature: u32, template: &str) {
    let Ok(bytes) = install.read(&format!("{template}.utc")) else {
        return;
    };
    let resolved = daolib_sys::Resolved::resolve(install, &bytes).ok();
    let race = daolib_sys::Creature::parse(&bytes)
        .ok()
        .and_then(|g| g.int(daolib_sys::CreatureInt::Race));
    let Some(c) = world.get_mut(creature) else {
        return;
    };
    if let Some(r) = &resolved {
        c.appearance = r.appearance;
    }
    let Some(c) = c.creature_data_mut() else {
        return;
    };
    if let Some(r) = resolved {
        c.identity.gender = r.gender;
    }
    if let Some(race) = race {
        c.identity.race = race as i32;
    }
}

/// The script world of a new game: its module takes the campaign's script and variables (the
/// single player campaign's `modules/single player/singleplayer.cif`, core's campaign::CampaignOf,
/// DAOLib #168): sp_module, which MODULE_LOAD and MODULE_START go to.
pub fn world_of_campaign(game: &std::path::Path, install: &daolib_sys::Index) -> World {
    let _phase = daolib_sys::profile::phase("world_of_campaign");
    let mut world = World::default();
    // The hero is the engine's player creature, default_player.utc's (its event script
    // player_core and its variables), which character creation then changes in place.
    let hero = world.hero();
    hero_template_script(&mut world, install, hero, "default_player");
    let file = single_player_cif(game);
    let campaign = std::fs::read(&file)
        .map_err(|e| e.to_string())
        .and_then(|b| daolib_sys::Campaign::parse(&b).map_err(|e| e.to_string()));
    match campaign {
        Ok(campaign) => {
            // The module's name (module +0x230, `CCModule::ForScript_GetName`): the constructor's argument (CCModule 0x00604410
            // assigns it at 0x006046DA), the load request's module name (its one caller, 0x006C7AB6), which the start menu's
            // New Game gives as `LoadModule single player` (GuiFSCommand::LoadModule compares it with u"single player",
            // 0x0051B97D). That the request carries LoadModule's argument unchanged is inferred [I]: character creation's
            // backgrounds box, which vanilla shows, needs this name with its case (CharGen.as: `== "single player"`). The
            // list scripts' runner compares it without case (0x006FBC58 → 0x004C0350).
            world.module_name = SINGLE_PLAYER_MODULE.into();
            let module = world.module();
            let mut declared = paragon_core::world::state::script_variables::Locals::default();
            if let Some(m) = world.get_mut(module) {
                m.script = campaign.script.clone();
                for (name, kind, value) in campaign.variables {
                    use daolib_sys::CampaignValue as V;
                    match (kind, value) {
                        (1, V::Int(i)) => _ = m.locals.ints.insert(name, i),
                        (1, _) => _ = m.locals.ints.insert(name, 0),
                        (2, V::Float(f)) => _ = m.locals.floats.insert(name, f),
                        (2, _) => _ = m.locals.floats.insert(name, 0.0),
                        (3, V::Text(t)) => _ = m.locals.strings.insert(name, t),
                        (3, _) => _ = m.locals.strings.insert(name, String::new()),
                        (12, V::Text(t)) => _ = m.locals.resources.insert(name, t),
                        (12, _) => _ = m.locals.resources.insert(name, String::new()),
                        _ => {}
                    }
                }
                // The campaign's variables are the module's declaration: none has been set yet.
                m.locals.mark_all_declared();
                declared = m.locals.clone();
            }
            world.declared_vars.insert(module, declared);
            // The area lists GetObjectByTag is bounded by (World::by_tag): each area's list, the
            // tree's top-level group (pre01al_kings_camp: pre100ar_kings_camp alone;
            // pre04al_kings_camp_night: the night camp and charge_betrayal_ostagar).
            let lists = campaign.areas.len();
            world.set_packages(campaign.packages.clone());
            // Each list's entries as `CSAreaList::ReadAreas` (0x006FBFF0) reads them from its file, in the file's order, which
            // the list's load builds its areas in, each with the Area_ID `CSAreaList::LoadAreas` (0x006FABB0) makes the area
            // under; an entry is named by the tag the tree gives its area. A list with no file keeps the tree's areas of it.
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
                        entries.extend(paragon_core::world::transition::read_areas(&a.list, &elements, tag_of))
                    }
                    None => entries.extend(campaign.areas.iter().filter(|b| b.list == a.list).map(|b| {
                        let name = if b.tag.is_empty() { &b.resref } else { &b.tag };
                        paragon_core::world::transition::ListEntry::read(name, &b.list, None)
                    })),
                }
            }
            world.list_order = paragon_core::world::transition::ListOrder(entries);
            world.set_area_lists(campaign.areas.into_iter().flat_map(|a| {
                [(a.resref, a.list.clone()), (a.tag, a.list)]
                    .into_iter()
                    .filter(|(name, _)| !name.is_empty())
            }));
            // The world's maps and their pins, objects of the module from the start (SetWorldMapPrimary is among the first things
            // sp_module_start does); they are made in the same order each time, so their ids are the same in a saved game.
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
    with_world_functions(&mut world, install, &mut ScriptCache::default(), None, |f| {
        paragon_core::world::properties::load_property_rows(f.game.world, f.game.tables())
    });
    // The module's journal and the party's plot manager (`CCModule::CCModule` 0x00604410, `CCParty::EnsurePlotManager`
    // 0x0062EBC0 -> `PlotManager::LoadPlotResources` 0x0075DB80): every plot entered, the codex and the quest headings.
    plots::enter_plots(&mut world, install);
    world
}

/// An area list's file's Area_List (`<list>.lst`, GFF V3.2: the `CResLST` a `CSAreaList` is, 0x006FA260), its elements in
/// order, each its Area_Name and its Area_ID where it has them (`CSAreaList::ReadAreas` 0x006FBFF0 reads the two at
/// 0x006FC130 and 0x006FC0F8; `transition::read_areas` makes the entries). None for a list with no file.
fn area_list_elements(install: &daolib_sys::Index, list: &str) -> Option<Vec<(Option<String>, Option<u32>)>> {
    let file = install
        .read(&format!("{list}.lst"))
        .ok()
        .and_then(|bytes| daolib_sys::Gff3::parse(&bytes).ok())?;
    Some(
        (0..file.count("Area_List"))
            .map(|i| {
                let area = file.text(&format!("Area_List[{i}]/Area_Name"));
                let id = file
                    .int(&format!("Area_List[{i}]/Area_ID"))
                    .and_then(|id| u32::try_from(id).ok());
                (area, id)
            })
            .collect(),
    )
}

/// The single player campaign's module name: the one module Paragon's module load makes ([`world_of_campaign`]).
pub const SINGLE_PLAYER_MODULE: &str = "single player";

/// The single player campaign's file, `modules/single player/singleplayer.cif` (the module's own `.cif`, its name with the
/// space taken out).
fn single_player_cif(game: &std::path::Path) -> std::path::PathBuf {
    let folder = game.join("modules").join(SINGLE_PLAYER_MODULE);
    folder.join("singleplayer.cif")
}

/// Whether `LoadModule` (0x005D95C0) opens a file for `module`, a save's campaign (the jumps to its missing module box at
/// 0x005D9A5F and 0x005D9A69 not taken): the module's file, found by `Resources::BuildModulePath` (replaced by the
/// install's index, as the ledger notes). Paragon's module load is the single player campaign's alone
/// ([`world_of_campaign`]), so that campaign's file is the one a module can open, and another module, an add-in's
/// campaign, has none. The name is compared without case, as a file's name is found on Windows.
pub fn module_file_opens(game: &std::path::Path, module: &str) -> bool {
    module.eq_ignore_ascii_case(SINGLE_PLAYER_MODULE) && single_player_cif(game).is_file()
}

/// The Achievements table (m2da_base 268): `ID` is the row, `AchievementID` the name the profile keeps.
const TABLE_ACHIEVEMENTS: i32 = 268;

/// The achievements unlocked at the start, from the player's profile (`Settings\Profile.dap`, core's profile::Read, DAOLib #310
/// and dev/SAVES.md "Achievements and the profile"), the one place the sets are filled from it: the names, which
/// `HasAchievement` (gui.rs) and the by-name commands answer from, and the ids of the Achievements table whose
/// `AchievementID` is among them, which `GetHasAchievementByID` (603, 0x00651CF0: a byte of the profile's record, false for
/// anything it lacks) answers from. No profile leaves both empty, as the engine's is. The original's profile is only read;
/// what is unlocked in play is written to Paragon's own (`save::profile`, the engine's `LoadOrCreateProfile` 0x0048A030 at
/// a save's last step and the end), and that file, when there is one, is what the world starts from: it holds what the
/// original gave and what play added since. Which account the engine asks for (`LoadProfile` 0x00481D30) was not read
/// [I]: the one `lastUsed` names, else the first, as 0x00480440 falls back.
fn seed_achievements(world: &mut World, install: &daolib_sys::Index) {
    let own = crate::save::profile::profile_file();
    if let Some(profile) = crate::save::profile::OwnProfile::read(&own) {
        profile.apply(&mut world.interface);
        info!(
            "profile: {}: {} achievements unlocked ({} by id)",
            own.display(),
            world.interface.achievement_names.len(),
            world.interface.achievements.len()
        );
        return;
    }
    let Some(profile) = daolib_sys::Profile::read_player() else {
        return;
    };
    let ui = &mut world.interface;
    ui.achievement_names.extend(profile.unlocked.iter().cloned());
    for id in install.worksheet_rows(TABLE_ACHIEVEMENTS).unwrap_or_default() {
        let name = install.worksheet_cell(TABLE_ACHIEVEMENTS, id, "AchievementID").ok();
        if name
            .as_ref()
            .and_then(daolib_sys::Cell::text)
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

/// The effects the script world asked to have applied again with the events off or taken off (`World::effects_requests`: an object
/// shown, `CCObject::SetVisible` 0x0069A950, activated or its conversation left, `CCObject::ResumeEffects` 0x006978F0, an equipped
/// item's or a cutscene actor's, `SetEquippedItemsEffectsActive` 0x006A00D0 and `SetEffectsActive` 0x006A0F10), done with the install's
/// tables (`SEffectsHolder::ApplyAllEffects` 0x007A17D0, `RemoveAllEffects` 0x007A1710). No script runs: the events are off.
/// The game's diagnostics noted since the last frame, written as warnings ([`paragon_core::world::World::take_notes`]).
fn log_notes(mut world: ResMut<ScriptWorld>) {
    for line in world.bypass_change_detection().0.take_notes() {
        warn!("game: {line}");
    }
}

fn apply_requested_effects(mut world: ResMut<ScriptWorld>, install: Option<Res<crate::world::level::Install>>) {
    if world.0.effects_requests.is_empty() {
        return;
    }
    // No install, no tables: the asks wait.
    let Some(install) = install else { return };
    install_data::with_install_data(&mut world.0, &install.0, |f| {
        paragon_core::game::effects::suspend::apply_requested_effects(&mut f.game)
    });
}

/// The client options the scripts read into the script world: the graphics detail (`GetGraphicsDetailLevel`, 0x00654CE0),
/// AutoPauseCombat (+0xB8), ShowSpecialMoveFloaties (+0xF8) and PlotAssist (+0xA8) of `ClientOptions` (0x00C32938): the
/// player's DragonAge.ini with Paragon's kept changes over it (options.rs), read once; set again whenever the world is a new
/// one (a load).
fn client_options(mut world: ResMut<ScriptWorld>, mut read: Local<Option<(i32, bool, bool, i32)>>) {
    let (level, auto_pause, floaties, plot_assist) = *read.get_or_insert_with(|| {
        let o = crate::ui::options::load();
        (
            o.number("VideoOptions.GraphicsDetailLevel") as i32,
            o.number("GameOptions.AutoPauseCombat") != 0.0,
            o.number("GameOptions.ShowSpecialMoveFloaties") != 0.0,
            o.number("GameOptions.PlotAssist") as i32,
        )
    });
    let i = &world.0.interface;
    if (
        i.graphics_detail_level,
        i.auto_pause_combat,
        i.show_special_move_floaties,
        i.plot_assist,
    ) != (level, auto_pause, floaties, plot_assist)
    {
        let i = &mut world.0.interface;
        i.graphics_detail_level = level;
        i.auto_pause_combat = auto_pause;
        i.show_special_move_floaties = floaties;
        i.plot_assist = plot_assist;
    }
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
    install: Arc<daolib_sys::Index>,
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
    mut world: ResMut<ScriptWorld>,
    cache: Res<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut with_talks: Local<bool>,
) {
    let Some(install) = install else { return };
    if world.0.has_script_host() && *with_talks == talks.is_some() {
        return;
    }
    *with_talks = talks.is_some();
    world.0.set_script_host(Arc::new(InstallHost {
        install: install.0.clone(),
        talks: talks.as_deref().cloned(),
        cache: cache.clone(),
    }));
}

/// Runs a script at once for `caller` (`OBJECT_SELF`), as the engine's RunScript does for a
/// conversation's condition or action (0x00A31E70): the int it returns, if it returns one.
pub fn run_now(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    name: &str,
    caller: u32,
) -> Result<Option<i32>, String> {
    run_now_in(&mut world.0, install, cache, talks, name, caller)
}

/// [`run_now`] over a bare world (a conversation's conditions and actions, through the core's rules: `Conversation::RunAction`'s
/// call at 0x007EEE37 and `RunLineConditionScript`'s at 0x007F04FA).
pub(crate) fn run_now_in(
    world: &mut World,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    name: &str,
    caller: u32,
) -> Result<Option<i32>, String> {
    use paragon_core::scripting::events::Scripts as _;
    // `RunScript` (0x00A31E70) hands the name to `LoadScript` as it is (the call at 0x00A31EE7, which adds ".ncs" itself), so a
    // name given with its extension finds no script and the run answers 0.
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
    for line in functions.game.take_printed().into_iter() {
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
    Ok(machine
        .stack()
        .first()
        .and_then(paragon_core::scripting::value::Value::int))
}

/// Runs an object's script on an event at once (not queued), as the engine does for the character
/// creation screen's events (CScriptEvent run on the module, DAOLib dev/CHARGEN.md): the log the
/// scripts wrote. Events they queue in turn are left for the dispatcher.
pub fn event_now(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    event: paragon_core::scripting::events::EventData,
) -> Result<Vec<String>, String> {
    event_now_with(world, install, cache, talks, target, event, None) // `RunEventScript` 0x00698960 (DeliverNow, 0x0064AD80)
}

/// [`event_now`] for an event with its own script (the wstring at the event's +0x2C, which the engine runs in place of the
/// object's own where the event has one: `RunEventScript` 0x00698960, DAOLib dev/script_commands/events.md; no row of
/// engineevents.gda names a script for the numbers the scripts' own events have).
pub fn event_now_with(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    target: u32,
    event: paragon_core::scripting::events::EventData,
    own: Option<&str>,
) -> Result<Vec<String>, String> {
    use paragon_core::scripting::events::Scripts as _;
    let name = own
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| world.0.get(target).map(|o| o.script.clone()))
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
    let mut functions = paragon_core::scripting::delivery::functions(&mut world.0);
    functions.game.scripts = Some(&mut scripts);
    functions.game.tables = Some(&data);
    let result = paragon_core::scripting::events::run_event(&mut functions, &script, target, event);
    let log = functions.game.take_printed();
    result.map_err(|e| e.to_string())?;
    Ok(log)
}

/// The player's order to use an ability queued as `QueuePlayerCommand` does (0x0073D060), with QueueCommand's modal check run
/// at once inside it (0x0073CEF3): a mode of the ability's condition group is switched off, its DEACTIVATE event delivered,
/// before this returns. What the scripts print is logged. The remote control's orders are its only caller.
#[cfg(feature = "remote")]
pub(crate) fn queue_player_order(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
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
        paragon_core::game::combat::modal::queue_player_command_now(&mut world.0, &mut scripts, &data, object, command);
    for line in log {
        info!("script: {line}");
    }
    queued
}

/// The script functions over the world with the install's scripts and data, for one call; what
/// the scripts print, logged.
pub(crate) fn with_functions<T>(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    call: impl FnOnce(&mut paragon_core::scripting::commands::Functions<'_>) -> T,
) -> T {
    with_world_functions(&mut world.0, install, cache, talks, call)
}

/// [`with_functions`] over a bare world: a save's load runs the scripts before the app holds one.
pub(crate) fn with_world_functions<T>(
    world: &mut paragon_core::world::World,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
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
    for line in functions.game.take_printed().into_iter() {
        info!("script: {line}");
    }
    answer
}

/// The creatures' own clock, in seconds: the world's (`World::now`), which stands while the world is held (a script's cutscene).
/// A command's sub-actions advance by the creature's Update dt, its `ObjectTimer` (+0x2B8) refreshed once per Update
/// (0x006FA1D0 at 0x006BE58D): the world-clock milliseconds since that creature's last Update (DAOLib dev/TURN_BASED.md, "How
/// often a creature's command runs"). In a cut the world timer holds and no creature is updated (0x005D5540(1); the AIMaster
/// pass 0x0064B010 not run: dev/CUTSCENES.md, "What 0x005D5540 does and what a cut holds"), so a command's waits, its clip
/// ends, the approach's timeout and the stall counter stand, and go on after the cut from where they stood. Every Performer
/// timer is on this one clock; the animation players play on the frame's.
pub(crate) fn creature_clock(world: &ScriptWorld) -> f32 {
    world.0.now as f32
}

/// The object an entity is in the script world.
#[derive(Component, Clone, Copy)]
pub struct ScriptObject(pub u32);

pub struct ScriptPlugin;

impl Plugin for ScriptPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ScriptWorld>()
            .init_resource::<ScriptCache>()
            .init_resource::<ScriptTrace>()
            .init_resource::<AgreedPause>()
            .add_systems(Update, frame_head.in_set(crate::frame::FrameHeadSet))
            .add_systems(PreStartup, ensure_script_host)
            .add_systems(First, ensure_script_host)
            .add_message::<crate::audio::creature_sound::ProjectileSound>()
            .add_message::<crate::audio::creature_sound::StopAllSounds>()
            .add_message::<PlayRow>()
            .add_message::<performer::play_rows::PlayRowNow>()
            .add_message::<performer::play_rows::ReplayRow>()
            .add_systems(
                Update,
                (
                    client_options,
                    hero_at_camera,
                    // The client pass's (`ClientAIMaster::Update` 0x0064A2D0), before the drain at 0x0064B047: the
                    // blocked tick (slot 0x160's `UpdateMovement` 0x006BB890, after the walk and the root motion), then
                    // the projectiles' flight, the pass's last call (`CProjectileManager::Update` 0x00679D20).
                    carry_out_frame.after(crate::creature::root_motion::RootMotionSet),
                    abilities_frame,
                    run_scripts,
                    // Each creature's update whole in turn (World_Update 0x0064B010, world_pass.rs).
                    world_pass::update_creatures,
                    mode_update,
                    apply_requested_effects,
                    log_notes,
                    evade,
                    effect_poses,
                    appear_clips,
                    play_rows,
                    deathblow_safe_places,
                    bound_to_cut,
                    die,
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
                    .after(run_scripts)
                    .run_if(resource_exists::<crate::world::level::Install>),
            )
            .add_systems(Update, mark_named_nodes.before(places_to_world))
            .add_systems(Update, start_rows.before(play_rows).after(appear_clips))
            .add_systems(Update, idle_plays.before(play_rows))
            .add_systems(Update, pause_plays.before(play_rows))
            .add_systems(Update, (statues.before(play_rows), freeze_statues.after(play_rows)))
            .add_systems(
                Update,
                effect_animation_replays
                    .after(apply_requested_effects)
                    .before(play_rows),
            )
            // What the script world asked of the host: the modes' blend trees, a simulated death's hooks and the physics let go.
            .add_systems(Update, (apply_mode_trees.before(play_rows), death_hooks.after(die)))
            .add_systems(
                Update,
                (controller_off, clear_paths, hard_stops, setup_movement_paths).after(die),
            )
            // The combat trees switch where the combat state changes (`SetCombatState`'s enter calls `SetCombatTrees` 0x006A7F30
            // at once, 0x006ABA40), before this frame's commands begin: a move that begins in the frame the state turns would
            // otherwise start under the exploring trees, with a start clip that sets the speed at once (a hurlock's approach, #375).
            // A creature's turn: the twitch at its place (the ambient branch's or the statue block's), the host's part of
            // the statue block (the party's update, movement/follow.rs), and its command step, each acting on the creature
            // whose turn it is. Its combat trees switch before its step begins (`SetCombatState`'s enter calls
            // `SetCombatTrees` 0x006A7F30 at once, 0x006ABA40): a move that begins in the frame the state turns would
            // otherwise start under the exploring trees, with a start clip that sets the speed at once (a hurlock's
            // approach, #375).
            .add_schedule(world_pass::schedule(world_pass::CreatureTwitch))
            .add_schedule(world_pass::schedule(world_pass::CreatureStatue))
            .add_schedule(world_pass::schedule(world_pass::CreatureStep))
            .add_systems(world_pass::CreatureTwitch, idle_twitch)
            .add_systems(world_pass::CreatureStatue, abilities::tick_approach)
            .add_systems(
                world_pass::CreatureStep,
                (
                    stance,
                    place_early,
                    fetch_clips,
                    carry_out,
                    conjuring_to_world,
                    performer::effects::begin_effect_command,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    test_move,
                    new_game,
                    show_active,
                    // The pause's speed is drawn as the pause becomes the main clip (0x0069B478), the animation's.
                    move_weapons,
                    animation_requests,
                    hang_weapons.after(move_weapons),
                    additive_animations,
                    (body_overlay::attach, body_overlay::overlay).chain(),
                    trace_clips.run_if(|| std::env::var_os("PARAGON_ANIM_TRACE").is_some()),
                    fade_corpses,
                    tutorial_pause,
                    load_step_pause,
                    // FrameUpdate's tail (0x005D7560), after the mode's update, whose clip events (the game speed) are read
                    // first: the scale of the frame; and `LodManager::Update` (0x00619060) after the camera's update.
                    game_time_scale
                        .after(crate::frame::ModeUpdateSet)
                        .after(crate::frame::ClipEventSet),
                    lod_bands
                        .in_set(crate::frame::ModeUpdateSet)
                        .after(crate::camera::CameraUpdateSet),
                    // `ClientAIMaster::Update` (0x0064A2D0) runs each object's `UpdateFade` before its slot 0x160: the list the
                    // gate reads is this frame's.
                    scene_fades
                        .after(crate::frame::FrameHeadSet)
                        .before(crate::creature::update_gate::UpdateGateSet),
                    scene_model::scene_model,
                    #[cfg(feature = "gui")]
                    tutorial_option,
                ),
            )
            // The overlay's weight stepped with the animation's update (`UpdateWeights` 0x00814340), before the clip set
            // weighs its clips.
            .add_systems(
                PostUpdate,
                body_overlay::step_weight.before(crate::creature::clipset::advance),
            );
    }
}

/// Core's part of the mode's update (the mode's slot +0x20, CALL at 0x00641FEA, after `World_Update` at 0x00641FD1): the
/// explore mode lets a colour fade go (`GameModeExplore::Update` 0x00712F90, 0x0071318F), and `CCModule::Update` as the
/// mode's update reaches it (core's `update_module`: the army's plot-action cooldowns, `ArmyControl::UpdateCooldowns`
/// 0x006FC7B0, gated on the mode at 0x006946B9 of `GameMode::Update` 0x00694640). The purse's money event is the party's
/// GUI pass's (`update_quickbars`).
fn mode_update(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
) {
    let dt = time.delta_secs();
    if world.0.game_mode_controller.mode().is_explore_or_combat() {
        world.0.frame_effects.explore_colour_fade(dt);
    }
    with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
        f.update_module(dt)
    });
}

/// The pause the area load's step 7 asks for (`World::load_step_pause`, 0x006C91A0..0x006C9247): paused while the load holds
/// on the world map's movie, let go as the load goes on to its POSTLOADEXIT, whoever paused (`CClientExoApp::SetPaused`
/// 0x005D6740 keeps one flag). Without it a travel's pause, taken when the map came up and kept through the load the map
/// was the screen of, outlived the journey.
fn load_step_pause(mut world: ResMut<ScriptWorld>, mut time: ResMut<Time<Virtual>>) {
    match world.0.take_load_step_pause() {
        Some(true) if !time.is_paused() => time.pause(),
        Some(false) if time.is_paused() => {
            info!("area load: step 7 lets the pause go");
            time.unpause();
        }
        _ => {}
    }
}

/// The game's time scale (`CClientExoApp::FrameUpdate` 0x005D7560): its fade advances by the frame's real seconds, none while
/// the game is paused (the world timer's speed 0), and a value of 0 or more is the game clock's speed (the world timer's +0x54;
/// the animation manager and the effects take it from the same clock). Only a deathblow's slow motion moves it from 1.0
/// (core's `time_scale`).
fn game_time_scale(
    mut world: ResMut<ScriptWorld>,
    mut time: ResMut<Time<Virtual>>,
    real: Res<Time<Real>>,
    mut step: ResMut<crate::frame::AnimationStep>,
) {
    let ui = &mut world.0.interface;
    step.0 = crate::frame::step_time_scale(&mut ui.time_scale, &ui.animation_pause, &mut time, real.delta_secs());
}

/// The game is paused when the tutorials' control pauses it (`TutorialControl::paused`, set by a tutorial that allows pausing),
/// as Paragon pauses for a screen (gui.rs `screen_pause`): the game's clock stops. It is unpaused only where a consume asks
/// (`TutorialControl::unpause`: the list emptied in explore or combat, `ConsumeTutorial` 0x00693630's `SetPaused(0)`); an
/// emptied list in another mode leaves the game paused.
fn tutorial_pause(mut world: ResMut<ScriptWorld>, mut time: ResMut<Time<Virtual>>, mut ours: Local<bool>) {
    let control = &world.0.interface.tutorials;
    if control.paused && !*ours && !time.is_paused() {
        time.pause();
        *ours = true;
    } else if !control.paused {
        *ours = false;
    }
    if control.unpause {
        world.0.interface.tutorials.unpause = false;
        if time.is_paused() {
            time.unpause();
        }
    }
}

/// The client option `ShowTutorials` (DragonAge.ini [GameOptions], gui_options.rs's `apply` loads the options) handed to the
/// tutorials' control; on until the options are loaded, as the game starts. Without the interface (PARAGON_GUI=off) there is no
/// tree, and the option stays on.
#[cfg(feature = "gui")]
fn tutorial_option(
    tree: Option<Res<crate::ui::gui::SharedTree>>,
    mut world: ResMut<ScriptWorld>,
    mut loaded: Local<bool>,
) {
    let Some(tree) = tree else { return };
    let mut t = tree.0.lock().unwrap();
    if t.options.loaded() {
        let show = t.options.number("GameOptions.ShowTutorials") != 0.0;
        if world.0.interface.tutorials.show != show {
            world.0.interface.tutorials.show = show;
        }
        // The training modes seen (ClientOptions +0x1C8, which `SetTrainingMode` 0x00692E90 adds to on leaving a mode and saves,
        // 0x00692F1A..0x00692F6C): kept in Paragon's own options file, never the game's DragonAge.ini. Read once, then
        // written when the world's word moves.
        const SEEN: &str = "GameOptions.CompletedTraining";
        let stored = t
            .options
            .get(&["GameOptions", "CompletedTraining"])
            .and_then(|s| s.parse::<u32>().ok());
        let ui = &mut world.0.interface;
        if !*loaded {
            *loaded = true;
            ui.completed_training |= stored.unwrap_or(0);
        }
        if stored != Some(ui.completed_training) && (stored.is_some() || ui.completed_training != 0) {
            t.options.set(SEEN, &ui.completed_training.to_string());
            crate::ui::options::commit(&mut t.options);
        }
    }
}

/// Where the dispatcher finds scripts: the install's `.ncs`, decoded by core (DAOLib #166) and
/// taken by the machine, each once; one that does not read or decode is named in the log once.
struct InstallScripts<'a> {
    install: &'a daolib_sys::Index,
    cache: &'a std::sync::Mutex<HashMap<String, Option<Arc<paragon_core::scripting::machine::Script>>>>,
}

impl InstallScripts<'_> {
    /// `load`, a failure reported at `level` (a list script's absence is expected: `load_list_script`).
    fn load_reporting(&mut self, name: &str, quiet: bool) -> Option<Arc<paragon_core::scripting::machine::Script>> {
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
fn load_script(install: &daolib_sys::Index, name: &str) -> Result<paragon_core::scripting::machine::Script, String> {
    let ncs = install
        .read(&format!("{name}.ncs"))
        .and_then(|b| daolib_sys::Ncs::parse(&b))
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

/// The party leaves its area: the controlled creature's EXIT to the area it is in, delivered at once, before the area is
/// written (`paragon_core::scripting::events::controlled_exits_area`: 0x0068B050, reached from the area-list swap's first step and from a
/// transition within the list's arrival alike).
pub(crate) fn exit_area(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    cache: Res<ScriptCache>,
    mut trace: ResMut<ScriptTrace>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
) {
    let mut scripts = InstallScripts {
        install: &install.0,
        cache: &cache.0,
    };
    let data = InstallData::new(&install.0, talks.as_deref());
    let done = paragon_core::scripting::events::controlled_exits_area(&mut world.0, &mut scripts, Some(&data));
    for line in done.log {
        info!("script: {line}");
    }
    for (name, target, kind, result) in done.ran {
        let now = world.0.now;
        match result {
            Ok(()) => trace.push(format!("{now:.2} s: event {kind} to {target}: {name}")),
            Err(e) => {
                trace.push(format!("{now:.2} s: event {kind} to {target}: {name} failed: {e}"));
                warn!("script {name} on event {kind} of {target}: {e}");
            }
        }
    }
}

/// Files on each creature the ability its cast is conjuring, for IsConjuring (0x00659CC0) and the quickbar's
/// `CanUseAbility` (0x0071D15D): the conjure is a step of the creature's use (`SubActionList::conjuring`).
fn conjuring_to_world(
    pass: Res<world_pass::PassCreature>,
    mut world: ResMut<ScriptWorld>,
    mut filed: Local<HashMap<u32, i32>>,
) {
    // The creature's own conjure changes only in its own step (`carry_out`, just after): its ability is filed then.
    let now = world.0.get(pass.id).and_then(|o| o.sub_actions.conjuring());
    if now != filed.get(&pass.id).copied() {
        paragon_core::game::combat::set_conjuring(&mut world.0, pass.id, now);
        match now {
            Some(ability) => filed.insert(pass.id, ability),
            None => filed.remove(&pass.id),
        };
    }
}

/// The game's pause as it and the host's clock last agreed ([`agree_on_pause`]), kept across the frame's systems.
#[derive(Resource, Default)]
pub(crate) struct AgreedPause(bool);

/// The head of the world's frame (`CClientExoApp::FrameUpdate` 0x005D7560 into `GameModeController::Update` 0x00641F90):
/// the world's clock advanced (held in a cutscene: `World::advance_clock`, `EC::WorldTimer::Advance` 0x00A35A10), then the
/// controller's one switch with the modes' parts the app holds ([`crate::conversation::mode_host::ModeParts`], `SwitchMode`
/// at 0x00641F9A), before the client pass ([`crate::frame::FrameHeadSet`]). The game's pause is agreed with the clock
/// around the switch ([`agree_on_pause`]).
pub(crate) fn frame_head(
    time: Res<Time>,
    mut clock: ResMut<Time<Virtual>>,
    mut agreed_pause: ResMut<AgreedPause>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut modes: crate::conversation::mode_host::ModeParts,
) {
    world.0.advance_clock(time.elapsed_secs_f64());
    agree_on_pause(&mut world.0, &mut clock, &mut agreed_pause.0);
    modes.update_game_mode(&mut world.0, &install.0, &mut cache, talks.as_deref());
    agree_on_pause(&mut world.0, &mut clock, &mut agreed_pause.0);
}

/// The world's frame after the client pass's host systems: the client pass's parts that are not an object's own update
/// (the cooldowns, the shown corpses, the quickbar) and then every event due delivered within the drain's budget, in the
/// exe's order ([`paragon_core::frame::client_pass_and_drain`]). The objects' updates follow, each whole in turn
/// ([`world_pass::update_creatures`]). The game's pause is agreed with the clock after the drain ([`agree_on_pause`]).
pub(crate) fn run_scripts(
    time: Res<Time>,
    mut clock: ResMut<Time<Virtual>>,
    mut agreed_pause: ResMut<AgreedPause>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut trace: ResMut<ScriptTrace>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
) {
    // CREATURE_SPAWN_DEAD for the creatures placed since the last frame (Functions::spawn_dead).
    for object in std::mem::take(&mut world.0.spawn_dead_pending) {
        with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
            paragon_core::game::effects::death::spawn_dead(&mut f.game, object)
        });
    }
    let mut scripts = InstallScripts {
        install: &install.0,
        cache: &cache.0,
    };
    let data = InstallData::new(&install.0, talks.as_deref());
    // The client pass's parts (`ClientAIMaster::Update` 0x0064A2D0, called at 0x00641FC0), then AIMaster::Update's drain
    // (0x0064B047) within its time budget, the rest left for the next frame; none in a frame whose world update the exe does
    // not run (a pause, a cutscene's hold, a mode that does not run the world).
    let done = paragon_core::frame::client_pass_and_drain(&mut world.0, &mut scripts, Some(&data), time.delta_secs());
    // A pause an event's script set or lifted (`CClientExoApp::SetPaused` 0x005D6740 from ToggleGamePause 0x0066A7A0 or
    // ShowStartMenu's unpause) is the clock's at once.
    agree_on_pause(&mut world.0, &mut clock, &mut agreed_pause.0);
    for line in &done.log {
        info!("script: {line}");
    }
    trace_ran(&mut trace, world.0.now, done.ran);
}

/// The game's pause and the host's clock kept in step, `agreed` the pause both stood at when last agreed. The game's flag
/// is the world's (`CClientExoApp::SetPaused` 0x005D6740, which the modes' enters and leaves, the scripts and the player's
/// own toggle call): a change of it since is the clock's to follow. Otherwise a change of the clock (a host's own pause)
/// is asked of the world, whose training mode refuses an unpause, and the clock goes back.
pub(crate) fn agree_on_pause(world: &mut paragon_core::world::World, clock: &mut Time<Virtual>, agreed: &mut bool) {
    if world.paused() != *agreed {
        if world.paused() {
            clock.pause();
        } else {
            clock.unpause();
        }
    } else if clock.is_paused() != *agreed && !world.set_paused(clock.is_paused()) {
        clock.pause();
    }
    *agreed = world.paused();
}

/// The scripts a dispatch ran, traced (PARAGON_SCRIPT_TRACE's lines) and their failures logged.
/// `PARAGON_SCRIPT_TRACE`, read once: the creatures' steps ask it every turn.
pub(crate) fn script_trace() -> bool {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *TRACE.get_or_init(|| std::env::var_os("PARAGON_SCRIPT_TRACE").is_some())
}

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

/// One pass of the time slice as PARAGON_SLICE_PROFILE logs it (target `slice`): a line per level that lists anybody (how
/// many it reached of how many, the microseconds its creatures took against the budget left it), then a line per listed
/// creature (what its update took, and the named parts of that update: the route search and its grid copy).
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

    /// `LoadModule` (0x005D95C0, the jumps at 0x005D9A5F and 0x005D9A69): a save's module opens where its campaign file is
    /// there, the single player campaign's, its name in any case; without the file it does not, and an add-in's campaign
    /// (Leliana's Song's uid) never does, Paragon's module load being the single player campaign's alone.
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
    use super::{ScriptWorld, creature_clock};

    /// A creature's command timers run on the world's clock, which stands while a script's cutscene holds the world (the
    /// creature's Update dt is world time, DAOLib dev/TURN_BASED.md; a cut holds the world timer and every Update, dev/CUTSCENES.md):
    /// a wait due 2 s after it began, 1 s before a 5 s cut, is still 1 s off after it, not done at once.
    #[test]
    fn a_commands_wait_stands_through_a_cutscene() {
        let mut world = ScriptWorld(paragon_core::world::World::default());
        world.0.tick(10.0);
        let until = creature_clock(&world) + 2.0;
        world.0.tick(11.0);
        world.0.load_cutscene("cut".to_owned(), Vec::new());
        world
            .0
            .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        world.0.tick(13.0);
        world.0.tick(16.0);
        assert_eq!(creature_clock(&world), 11.0, "the clock stands in the cut");
        world.0.mark_cutscene_finished();
        world
            .0
            .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        world.0.tick(16.5);
        assert!(
            creature_clock(&world) < until,
            "half a second after the cut, the wait goes on"
        );
        world.0.tick(17.0);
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
    /// (`LoadCreatureFromTemplate` 0x0069D790, `CCCreature::Load`): with no creation and no save after it (a level or an
    /// area started directly) the hero has the template's looks, so it is drawn as itself, with its trees and a performer
    /// for its commands (#276: its appearance was left 0, it was drawn as a bare model, and its commands never began).
    #[test]
    fn the_hero_made_has_default_players_looks() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = World::default();
        let hero = world.hero();
        assert!(hero_template_script(&mut world, &install, hero, "default_player"));
        let h = world.get(hero).unwrap();
        assert_eq!(h.appearance, DEFAULT_PLAYER_APPEARANCE);
        assert_eq!(Some(h.creature.identity.gender), Some(DEFAULT_PLAYER_GENDER));
        assert_eq!(Some(h.creature.identity.race), Some(DEFAULT_PLAYER_RACE));
        let look = crate::creature::character::hero_look(&world);
        let look = look.expect("the hero is drawn from its looks");
        assert_eq!(
            (look.appearance, look.gender),
            (DEFAULT_PLAYER_APPEARANCE, DEFAULT_PLAYER_GENDER)
        );
    }
}
