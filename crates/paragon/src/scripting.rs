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
pub(crate) mod interact;
pub(crate) mod move_update;
pub(crate) mod multi_move;
pub(crate) mod performer;
pub(crate) mod plots;
pub(crate) mod route;
pub(crate) mod scene_model;
// The remote control's paragon/use_item and paragon/levelup call these (the interface will too).
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
pub mod spending;

use abilities::use_abilities;
use ambient::hero_at_camera;
use attack::validate_attack_targets;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use chargen::new_game;
use commands::{carry_out, show_active, stance, test_move};
use death::{death_hooks, die, fade_corpses};
use install_data::InstallData;
use paragon_core::GameMode;
use paragon_core::World;
use performer::effects::effect_poses;
use performer::{
    PlayRow, additive_animations, appear_clips, apply_mode_trees, bound_to_cut, deathblow, evade, fetch_clips,
    hang_weapons, idle_twitch, lod_bands, mark_named_nodes, move_weapons, place_early, places_to_world, play_rows,
    scene_fades, start_rows, trace_clips,
};
use std::collections::HashSet;
use std::sync::Arc;

/// script.ldf's `COMMAND_FAILED`.
const FAILED: i32 = -1;

/// The world as the scripts see it.
#[derive(Resource, Default)]
pub struct ScriptWorld(pub World);

/// The script world of a new game: its module takes the campaign's script and variables (the
/// single player campaign's `modules/single player/singleplayer.cif`, core's campaign::CampaignOf,
/// DAOLib #168): sp_module, which MODULE_LOAD and MODULE_START go to.
pub fn world_of_campaign(game: &std::path::Path, install: &daolib_sys::Index) -> World {
    let _phase = daolib_sys::profile::phase("world_of_campaign");
    let mut world = World::default();
    // The hero is the engine's player creature, default_player.utc's (its event script
    // player_core and its variables), which character creation then changes in place.
    let hero = world.hero();
    if let (Some(h), Some(t)) = (
        world.get_mut(hero),
        crate::world::area::template_script(install, "default_player.utc"),
    ) {
        h.script = t.script;
        h.locals = t.locals;
        // The template load's sound set (0x006C06F0): default_player's, until character creation's SetSoundSet.
        paragon_core::load_sound_set(&mut world, hero, &t.sound_set);
    }
    let file = game.join("modules").join("single player").join("singleplayer.cif");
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
            world.module_name = "single player".into();
            let module = world.module();
            let mut declared = paragon_core::Locals::default();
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
                declared = m.locals.clone();
            }
            world.declared_vars.insert(module, declared);
            // The area lists GetObjectByTag is bounded by (World::by_tag): each area's list, the
            // tree's top-level group (pre01al_kings_camp: pre100ar_kings_camp alone;
            // pre04al_kings_camp_night: the night camp and charge_betrayal_ostagar).
            let lists = campaign.areas.len();
            world.set_packages(campaign.packages.clone());
            world.set_area_lists(campaign.areas.into_iter().flat_map(|a| {
                [(a.resref, a.list.clone()), (a.tag, a.list)]
                    .into_iter()
                    .filter(|(name, _)| !name.is_empty())
            }));
            // The world's maps and their pins, objects of the module from the start (SetWorldMapPrimary is among the first things
            // sp_module_start does); they are made in the same order each time, so their ids are the same in a saved game.
            world.add_world_maps(crate::world::worldmap_files::map_defs(install));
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
        paragon_core::load_property_rows(f)
    });
    // The plot manager's load (CCParty::EnsurePlotManager 0x0062EBC0 -> PlotManager::Load 0x0075E300): the codex and the plot
    // groups.
    plots::fill_journal(&mut world, install);
    world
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

/// The scripts read so far, by name, shared by the event dispatcher and the conversations.
#[derive(Resource, Default)]
pub struct ScriptCache(HashMap<String, Option<Arc<paragon_core::Script>>>);

/// Runs a script at once for `caller` (`OBJECT_SELF`), as the engine's RunScript does for a
/// conversation's condition or action (0x00A31E70): the int it returns, if it returns one.
pub fn run_now(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    name: &str,
    caller: u32,
) -> Result<Option<i32>, String> {
    run_now_in(&mut world.0, install, cache, talks, name, caller)
}

/// [`run_now`] over a bare world (a conversation's conditions and actions, through the core's rules).
pub(crate) fn run_now_in(
    world: &mut World,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    name: &str,
    caller: u32,
) -> Result<Option<i32>, String> {
    use paragon_core::Scripts as _;
    let stem = name.strip_suffix(".ncs").unwrap_or(name);
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let script = scripts.load(stem).ok_or_else(|| format!("no script {stem}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let mut machine = paragon_core::Machine::default();
    machine.caller = caller;
    let result = machine.run(&script, &mut functions);
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    result.map_err(|e| e.to_string())?;
    Ok(machine.stack().first().and_then(paragon_core::Value::int))
}

/// Runs an object's script on an event at once (not queued), as the engine does for the character
/// creation screen's events (CScriptEvent run on the module, DAOLib dev/CHARGEN.md): the log the
/// scripts wrote. Events they queue in turn are left for the dispatcher.
pub fn event_now(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    target: u32,
    event: paragon_core::EventData,
) -> Result<Vec<String>, String> {
    use paragon_core::Scripts as _;
    let name = world.0.get(target).map(|o| o.script.clone()).unwrap_or_default();
    if name.is_empty() {
        return Err(format!("object {target} has no script"));
    }
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let script = scripts.load(&name).ok_or_else(|| format!("no script {name}"))?;
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let result = paragon_core::run_event(&mut functions, &script, target, event);
    let log = std::mem::take(&mut functions.log);
    result.map_err(|e| e.to_string())?;
    Ok(log)
}

/// The player's order to use an ability queued as `QueuePlayerCommand` does (0x0073D060), with QueueCommand's modal check run
/// at once inside it (0x0073CEF3): a mode of the ability's condition group is switched off, its DEACTIVATE event delivered,
/// before this returns. What the scripts print is logged.
pub(crate) fn queue_player_order(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    object: u32,
    command: paragon_core::CommandData,
) -> bool {
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let data = InstallData::new(install, talks);
    let (queued, log) =
        paragon_core::queue_player_command_now(&mut world.0, &mut scripts, Some(&data), object, command);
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
    talks: Option<&crate::conversation::dialogue::Talks>,
    call: impl FnOnce(&mut paragon_core::Functions<'_>) -> T,
) -> T {
    with_world_functions(&mut world.0, install, cache, talks, call)
}

/// [`with_functions`] over a bare world: a save's load runs the scripts before the app holds one.
pub(crate) fn with_world_functions<T>(
    world: &mut paragon_core::World,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    call: impl FnOnce(&mut paragon_core::Functions<'_>) -> T,
) -> T {
    let mut scripts = InstallScripts {
        install,
        cache: &mut cache.0,
    };
    let data = InstallData::new(install, talks);
    let mut functions = paragon_core::Functions::new(world);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    let answer = call(&mut functions);
    for line in functions.log.drain(..) {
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
            .add_message::<crate::audio::creature_sound::ProjectileSound>()
            .add_message::<PlayRow>()
            .add_message::<performer::PlayRowNow>()
            .add_systems(
                Update,
                (
                    client_options,
                    hero_at_camera,
                    run_scripts,
                    // `ClearTargetIfGone` (0x007C3490) is in the creatures' updates, before their commands' step.
                    validate_attack_targets,
                    place_early,
                    use_abilities,
                    conjuring_to_world,
                    fetch_clips,
                    carry_out,
                    evade,
                    effect_poses,
                    appear_clips,
                    play_rows,
                    deathblow,
                    bound_to_cut,
                    die,
                    places_to_world,
                    crate::movement::creature_stamps::sync,
                    crate::save::savegame::end_loading,
                    crate::save::capture::autosave,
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
            // What the script world asked of the host: the modes' blend trees, a simulated death's hooks and the physics let go.
            .add_systems(Update, (apply_mode_trees.before(play_rows), death_hooks.after(die)))
            // The combat trees switch where the combat state changes (`SetCombatState`'s enter calls `SetCombatTrees` 0x006A7F30
            // at once, 0x006ABA40), before this frame's commands begin: a move that begins in the frame the state turns would
            // otherwise start under the exploring trees, with a start clip that sets the speed at once (a hurlock's approach, #375).
            .add_systems(Update, stance.after(run_scripts).before(use_abilities))
            .add_systems(
                Update,
                (
                    test_move,
                    new_game,
                    module_update,
                    show_active,
                    // `UpdateIdleTwitch` (0x006AB6E0) is the creature update's, after the time slice is chosen.
                    idle_twitch.after(run_scripts),
                    move_weapons,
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
                    scene_fades.before(crate::creature::update_gate::UpdateGateSet),
                    scene_model::scene_model,
                    #[cfg(feature = "gui")]
                    tutorial_option,
                ),
            );
    }
}

/// What runs each frame beside the creatures: the army's plot-action cooldowns (`ArmyControl::UpdateCooldowns` 0x006FC7B0, from
/// `CCModule::Update` 0x005FE82E), and the money part of the party's GUI stats pass (`CCParty::UpdateMemberGuiStats` 0x0062FD60:
/// a changed purse told to the module, `paragon_core::announce_money`).
fn module_update(time: Res<Time>, mut world: ResMut<ScriptWorld>) {
    world.0.update_army_cooldowns(time.delta_secs());
    paragon_core::announce_money(&mut world.0);
}

/// The pause the area load's step 7 asks for (`World::load_step_pause`, 0x006C91A0..0x006C9247): paused while the load holds
/// on the world map's movie, let go as the load goes on to its POSTLOADEXIT, whoever paused (`CClientExoApp::SetPaused`
/// 0x005D6740 keeps one flag). Without it a travel's pause, taken when the map came up and kept through the load the map
/// was the screen of, outlived the journey.
fn load_step_pause(mut world: ResMut<ScriptWorld>, mut time: ResMut<Time<Virtual>>) {
    match world.0.interface.world_map.step_pause.take() {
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
    step.0 = crate::frame::step_time_scale(&mut world.0.interface.time_scale, &mut time, real.delta_secs());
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
    cache: &'a mut HashMap<String, Option<Arc<paragon_core::Script>>>,
}

impl InstallScripts<'_> {
    /// `load`, a failure reported at `level` (a list script's absence is expected: `load_list_script`).
    fn load_reporting(&mut self, name: &str, quiet: bool) -> Option<Arc<paragon_core::Script>> {
        let key = name.to_ascii_lowercase();
        if let Some(found) = self.cache.get(&key) {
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
        self.cache.insert(key, made.clone());
        made
    }
}

impl paragon_core::Scripts for InstallScripts<'_> {
    fn load(&mut self, name: &str) -> Option<Arc<paragon_core::Script>> {
        self.load_reporting(name, false)
    }

    fn load_list_script(&mut self, name: &str) -> Option<Arc<paragon_core::Script>> {
        self.load_reporting(name, true)
    }
}

/// A script from the install: its instructions decoded and each taken as the machine's.
fn load_script(install: &daolib_sys::Index, name: &str) -> Result<paragon_core::Script, String> {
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
            let fields = paragon_core::Fields {
                opcode: i.opcode,
                kind: i.kind,
                value: i.value,
                second: i.second,
                third: i.third,
                real: i.real,
                text: &i.text,
            };
            paragon_core::op_of(&fields)
                .map(|op| paragon_core::Instruction { offset: i.offset, op })
                .map_err(|e| format!("at 0x{:x}: {e}", i.offset))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(paragon_core::Script::new(name, code))
}

/// The party leaves its area: the controlled creature's EXIT to the area it is in, delivered at once, before the area is
/// written (`paragon_core::controlled_exits_area`: 0x0068B050, reached from the area-list swap's first step and from a
/// transition within the list's arrival alike).
pub(crate) fn exit_area(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut trace: ResMut<ScriptTrace>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
) {
    let mut scripts = InstallScripts {
        install: &install.0,
        cache: &mut cache.0,
    };
    let data = InstallData::new(&install.0, talks.as_deref());
    let done = paragon_core::controlled_exits_area(&mut world.0, &mut scripts, Some(&data));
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

/// Files on each creature whether its cast is in its conjure, for IsConjuring (0x00659CC0): the cast is the host's
/// (`Casting`), the script world answers the command.
fn conjuring_to_world(
    casts: Query<(&ScriptObject, &abilities::Casting)>,
    mut world: ResMut<ScriptWorld>,
    mut filed: Local<HashSet<u32>>,
) {
    let now: HashSet<u32> = casts
        .iter()
        .filter(|(_, c)| c.conjuring().is_some())
        .map(|(s, _)| s.0)
        .collect();
    for o in filed.difference(&now) {
        paragon_core::set_conjuring(&mut world.0, *o, false);
    }
    for o in now.difference(&filed) {
        paragon_core::set_conjuring(&mut world.0, *o, true);
    }
    *filed = now;
}

/// The world's clock to the game's (held in a cutscene: `World::tick`), and every event due delivered.
pub(crate) fn run_scripts(
    time: Res<Time>,
    mut clock: ResMut<Time<Virtual>>,
    mut dialog_pause: Local<paragon_core::screens::DialogPause>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    mut trace: ResMut<ScriptTrace>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut door_kinds: Local<HashMap<(i32, i32), Option<bool>>>,
) {
    world.0.tick(time.elapsed_secs_f64());
    // Dialogue mode unpauses the game and pauses it again as it ends if it was paused (GameModeDialog::Enter 0x0068FE40,
    // Leave 0x006910D0).
    match dialog_pause.step(world.0.interface.game_mode, clock.is_paused()) {
        Some(true) => clock.pause(),
        Some(false) => clock.unpause(),
        None => {}
    }
    // Whoever paused or unpaused the clock, not the player's own toggle (input.rs's `user_pause` asks the world first, with
    // byPlayer set): a training mode refuses the unpause (`CClientExoApp::SetPaused` 0x005D6740), so the clock goes back.
    if !world.0.set_paused(clock.is_paused(), false) {
        clock.pause();
    }
    // The explore mode's update lets a colour fade go (`GameModeExplore::Update` 0x00712F90, 0x0071318F).
    if world.0.interface.game_mode.is_explore_or_combat() {
        world.0.interface.color_fade.explore_update(time.delta_secs());
    }
    // CREATURE_SPAWN_DEAD for the creatures placed or let go since the last frame (Functions::spawn_dead).
    for object in std::mem::take(&mut world.0.spawn_dead_pending) {
        with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
            f.spawn_dead(object)
        });
    }
    let mut scripts = InstallScripts {
        install: &install.0,
        cache: &mut cache.0,
    };
    let data = InstallData::new(&install.0, talks.as_deref());
    // AIMaster::Update's drain (0x0064AE30): within its time budget, the rest left for the next frame.
    let done = paragon_core::dispatch_budgeted(&mut world.0, &mut scripts, Some(&data));
    // World_Update's time slice (0x0064B010): which creatures' updates run this frame, and the time each is given. Everything
    // of CCCreature::Update below (perception, threat, regeneration, the heartbeat, corpse decay, the commands' step, the
    // abilities and the ambient check) waits for the creature's turn; what is not in its update (the walkers' following of
    // a path, the animation, the root motion) runs every frame.
    let loading = world.0.interface.game_mode == GameMode::Loading;
    // PARAGON_SLICE_PROFILE: each pass logged, per level and per creature, as charged against the budgets.
    static SLICE_PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let profile = *SLICE_PROFILE.get_or_init(|| std::env::var_os("PARAGON_SLICE_PROFILE").is_some());
    if profile {
        world.0.slice.set_profiling(true);
    }
    paragon_core::ai_slice::begin_frame(&mut world.0, time.delta_secs() * 1000.0, loading);
    if let Some(report) = world.0.slice.report() {
        log_slice(report, time.elapsed_secs());
    }
    // The creatures' updates, phase by phase, each in the pass's order (`World::update_order`). First the ambient branch
    // (0x006BE5A0): its AMBIENT_CONTINUE run at once.
    let ambient = paragon_core::ambient_update(
        &mut world.0,
        &mut scripts,
        Some(&data),
        paragon_core::ai_slice::ms_of(time.delta_secs()),
    );
    // The events are drained first, then the creatures are updated (World_Update 0x0064B010: `AIMaster::Update`, the creature tree, then each
    // active object's update, perception among them), so a creature made last frame has had its spawn event (the autoscale
    // script: its Level) before its first perception, and what perception raises is delivered by the next frame's drain.
    // Perception, each frame while exploring or fighting, over the places places_to_world mirrored
    // last frame: what each creature perceives, APPEAR and DISAPPEAR queued for the next frame's dispatch.
    // Line of sight is the eye-to-eye ray (0x0067C530) through the level's collision (ground.rs),
    // asked only of a hostile newcomer, after the room test (the perceiver's room sees the newcomer's, ground.rs
    // `views`, asked of every newcomer); both clear where the level has no collision. A fight can start
    // later than with a sight always clear, behind a wall or a closed door: the AI's Nearest* uses
    // the perceived set, which is as the engine's. Not in dialogue mode (4): perception stops for
    // all while a conversation plays.
    // A hostile newcomer in another room must also pass the room walk (0x00687EC0, at 0x006B88C8) through the doors
    // registered in the hero's area, before the ray (#213: a sentinel behind a closed door was perceived, and the party
    // tried and failed to reach it for ever).
    if world.0.interface.game_mode != GameMode::Dialog {
        match &ground {
            Some(ground) => {
                let hero_area = world.0.get(world.0.hero()).map(|h| h.area);
                let doors: Vec<crate::world::rooms::Door> = world
                    .0
                    .ids()
                    .into_iter()
                    .filter_map(|id| world.0.get(id))
                    .filter(|o| o.kind == paragon_core::ObjectType::Placeable && Some(o.area) == hero_area)
                    .filter_map(|o| crate::world::rooms::door_of(o, &install.0, &mut door_kinds))
                    .collect();
                let blocked = |a: i32, b: i32| crate::world::rooms::pair_blocked(&doors, a, b);
                paragon_core::perceive_with(&mut world.0, &|w, a, b| ground.views(w, a, b), &|w, a, b| {
                    ground.walks(w, a, b, &blocked) && ground.sees(w, a, b)
                })
            }
            None => paragon_core::perceive(&mut world.0, &|_, _, _| true),
        }
    } else {
        // World_Update's rebuild of the creature trees is not the perception's: it runs in every mode (0x0064B05F).
        match &ground {
            Some(ground) => paragon_core::rebuild_creature_trees(&mut world.0, &|w, a, b| ground.views(w, a, b)),
            None => paragon_core::rebuild_creature_trees(&mut world.0, &|_, _, _| true),
        }
    }
    for line in done.log.into_iter().chain(ambient.log) {
        info!("script: {line}");
    }
    // An inactive creature's effects do not age: their ends move on with the clock.
    paragon_core::hold_inactive_effects(&mut world.0, time.delta_secs());
    // The temporary effects whose time is up, each with its REMOVE_EFFECT, and the deaths left to
    // the default (no death animation is played yet): the host's to ask for each frame.
    let mut functions = paragon_core::Functions::new(&mut world.0);
    functions.scripts = Some(&mut scripts);
    functions.data = Some(&data);
    // The deaths it finishes are DEATH (4) delivered by the host, not through the queue: traced as the queued ones are.
    let dying: Vec<u32> = functions.world.dying.iter().map(|d| d.creature).collect();
    paragon_core::expire_effects(&mut functions);
    // The areas of effect's update: their first heartbeat and their end (paragon_core's aoe.rs; the creatures' own
    // crossings are interact.rs's).
    paragon_core::update_areas_of_effect(&mut functions, (time.delta_secs() * 1000.0) as u32);
    let finished: Vec<u32> = dying
        .into_iter()
        .filter(|d| !functions.world.dying.iter().any(|x| x.creature == *d))
        .collect();
    // Health and mana or stamina regenerating, as the engine's creature update does.
    paragon_core::regenerate(&mut functions, time.delta_secs());
    // The threat decay and proximity term (0x00741AC0, from CCCreature::Update).
    paragon_core::decay_threat(&mut functions, time.delta_secs() * 1000.0);
    // The update's own events: the roam check (0x006A2D30) and the heartbeat (0x006BE889).
    paragon_core::raise_update_events(functions.world, time.delta_secs() * 1000.0);
    // The dead creatures' decay (decay.rs): the fade is `creature.decay.fade`; the end destroys the creature.
    paragon_core::decay_corpses(&mut functions, time.delta_secs());
    for line in functions.log.drain(..) {
        info!("script: {line}");
    }
    for creature in finished {
        let script = world.0.get(creature).map(|o| o.script.clone()).unwrap_or_default();
        trace.push(format!("{:.2} s: event 4 to {creature}: {script}", world.0.now));
    }
    // The heads of the objects' steps, at the end of their updates' world part (`CCObject::StepCommands` 0x0073D320 is
    // CCCreature::Update's last call, 0x006BE958, after the effects' ageing and the regeneration): each command whose
    // sub-actions a past frame finished ends in success, its COMMAND_COMPLETE run at once, unless the drain above
    // cleared it. The runners below (`use_abilities`, `carry_out`, `effect_poses`) then start and run what is next.
    let heads = paragon_core::end_finished_commands(&mut world.0, Some(&mut scripts), Some(&data));
    for line in heads.log {
        info!("script: {line}");
    }
    for (name, target, kind, result) in done.ran.into_iter().chain(ambient.ran).chain(heads.ran) {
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

/// One pass of the time slice as PARAGON_SLICE_PROFILE logs it (target `slice`): a line per level that lists anybody (how
/// many it reached of how many, the microseconds charged against the budget left it), then a line per listed creature (its
/// charge, its last update's measured cost, and the named parts of that update: the route search and its grid copy).
fn log_slice(report: &paragon_core::ai_slice::FrameReport, at: f32) {
    for (level, l) in report.levels.iter().enumerate().rev().filter(|(_, l)| l.listed > 0) {
        info!(
            target: "slice",
            "{at:.3} s level {level}: reached {}/{}, charged {} us of {} (table {})",
            l.reached,
            l.listed,
            l.charged_us,
            l.budget_us,
            paragon_core::ai_slice::LEVEL_BUDGET_US[level]
        );
    }
    for c in &report.creatures {
        let parts: Vec<String> = c.parts.iter().map(|(p, us)| format!("{p} {us} us")).collect();
        info!(
            target: "slice",
            "{at:.3} s level {} object {}: {} charge {} us{}{}",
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
mod clock_tests {
    use super::{ScriptWorld, creature_clock};
    use paragon_core::GameMode;

    /// A creature's command timers run on the world's clock, which stands while a script's cutscene holds the world (the
    /// creature's Update dt is world time, DAOLib dev/TURN_BASED.md; a cut holds the world timer and every Update, dev/CUTSCENES.md):
    /// a wait due 2 s after it began, 1 s before a 5 s cut, is still 1 s off after it, not done at once.
    #[test]
    fn a_commands_wait_stands_through_a_cutscene() {
        let mut world = ScriptWorld(paragon_core::World::default());
        world.0.tick(10.0);
        let until = creature_clock(&world) + 2.0;
        world.0.tick(11.0);
        world.0.set_game_mode(GameMode::Cutscene, true);
        world.0.tick(13.0);
        world.0.tick(16.0);
        assert_eq!(creature_clock(&world), 11.0, "the clock stands in the cut");
        world.0.set_game_mode(GameMode::Explore, true);
        world.0.tick(16.5);
        assert!(
            creature_clock(&world) < until,
            "half a second after the cut, the wait goes on"
        );
        world.0.tick(17.0);
        assert!(creature_clock(&world) >= until, "and ends 1 s after it");
    }
}
