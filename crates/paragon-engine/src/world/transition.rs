//! Area transitions (issue #18): when a script asks for one (DoAreaTransition, through
//! UT_DoAreaTransition: `World::ask_area_transition`, an area's tag and a waypoint's), the area shown
//! is let go and the next loaded as the first was: its level, walk grid, objects, the walked
//! creature at the waypoint, and its load events (ENTER, AREALOAD_PRELOADEXIT and POSTLOADEXIT;
//! the module's own are sent only with the first area).
//!
//! Within the list in memory the area left is kept as it is and the area entered shown from its objects (every area of
//! a list is built at the list's load, `CSAreaList::LoadAreas` 0x006FABB0). A swap to another list writes every area of
//! the list left into the save tree and lets their objects go (savegame::leave_areas); the area entered is built from
//! the tree's struct under the same ids, or from its templates the first time (savegame.rs), and the rest of its list
//! with it. The game builds it in mode 9 (Loading): the transition is a request for that mode
//! (`World::ask_area_transition`), taken by the controller's update once the current mode gives way to it (a
//! conversation's or a cutscene's end), and carried out by the multi-frame phased load state machine ([`ActiveLoad`]);
//! the area's load steps, which core's frame carries on, end it.

mod loading;
#[cfg(test)]
mod tests;

use crate::movement::walk::grid_overlay::PreparedWalkGrid;
use crate::save::savegame::loading::{
    LoadOutcome, LoadTracker, PendingLoad, fail_game_load, finish_save_load, new_game_area_list_and_finish,
    new_game_module_and_player, spawn_hero_character, spawn_prepared_level, spawn_save_background_prep,
    switch_campaign_if_needed, teardown_and_level_from_save, validate_opened_save_module,
};
use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::rules;
use crate::ui::loadscreen::{Kind as LoadScreenKind, LoadScreen};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::area_contents::{self, PreparsedAreaAssets};
use crate::world::level::{AreaToShow, Install, LevelBounds, LevelName, LevelRoot, Player, StartAt};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::ecs::entity_disabling::Disabled;
use bevy::ecs::query::{Allow, QueryFilter};
use bevy::prelude::*;
use bevy::tasks::{ComputeTaskPool, Task, block_on};
use loading::{ActiveLoadGate, LoadJob, LoadStep, SCREEN_WAIT_FRAMES, classify_area_transition};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::game_modes::game_mode_loading::LoadRoutine;
use paragon_core::gui::mode_effects::{FAIL_BAD_SAVE, FAIL_LOAD_AREA, LoadKind};
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::area_list::ModuleLists;
use paragon_core::world::resources::AreaListIndex;
use paragon_core::world::state::timer::WorldClock;
use paragon_core::world::transition::{Arrival, PartyPlacing};
use std::sync::OnceLock;
use std::time::Instant;

static MEMORY_PURGE_HOOK: OnceLock<fn()> = OnceLock::new();

/// Registers the process-wide allocator purge callback (e.g. `mimalloc`'s `mi_collect(true)`), invoked once at the
/// end of every world load / area transition ([`ActiveLoadGate::close`]) and session teardown ([`start_over`]).
pub fn set_memory_purge_hook(hook: fn()) {
    let _ = MEMORY_PURGE_HOOK.set(hook);
}

/// Returns unused allocator pages to the OS at a loading-screen / area-transition boundary.
pub(crate) fn purge_allocator() {
    if let Some(&hook) = MEMORY_PURGE_HOOK.get() {
        hook();
    }
}

#[cfg(test)]
pub(crate) use loading::LoadStage;
pub(crate) use loading::{ActiveLoad, PreparedAreaLoad};

/// Set by [`despawn_level`] whenever a full level teardown/spawn occurs during `Last`, so the end-of-frame
/// presentation gate blanks that frame instead of rendering a half-built level before `PostUpdate` has propagated
/// transforms, cameras, and materials.
#[derive(Resource, Default)]
pub(crate) struct WorldSwappedThisFrame(pub(crate) bool);

/// `Last`-schedule world loading systems (`run_world_load`), ordered before the end-of-frame
/// presentation gate.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct WorldLoadSet;

pub struct TransitionPlugin;

impl Plugin for TransitionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StartAt>()
            .init_resource::<LoadTracker>()
            .init_resource::<WorldSwappedThisFrame>()
            .init_resource::<crate::world::level::module_events::ModuleLoaded>()
            .init_resource::<crate::world::level::ShownArea>()
            .init_resource::<crate::save::savegame::SaveTree>()
            .init_resource::<crate::world::area::Fixtures>()
            .init_resource::<crate::world::area::KeptAreas>()
            .add_systems(First, clear_world_swapped)
            .add_systems(
                StateTransition,
                finish_interrupted_switch.after(bevy::state::state::StateTransitionSystems::EnterSchedules),
            )
            .add_systems(
                Update,
                loading::prepare_load_screen
                    .in_set(crate::frame::InterfacePhase::LoadScreen)
                    .before(crate::ui::loadscreen::LoadScreenUpdate),
            )
            .add_systems(
                Last,
                run_world_load
                    .run_if(loading::should_run_world_load)
                    .in_set(WorldLoadSet)
                    .in_set(crate::frame::LastPhase::WorldLoad),
            )
            // `run_world_load` spawns `LevelRoot` (with -90° X rotation) and area entities in `Last`,
            // after `PostUpdate`'s transform propagation has already run. Propagate transforms right
            // after `LastPhase::WorldLoad` on swap frames so the next `Update` sees live `GlobalTransform`s.
            .add_systems(
                Last,
                (
                    bevy::transform::systems::mark_dirty_trees,
                    bevy::transform::systems::propagate_parent_transforms,
                    bevy::transform::systems::sync_simple_transforms,
                )
                    .chain()
                    .run_if(should_propagate_swapped_transforms)
                    .after(crate::frame::LastPhase::WorldLoad)
                    .before(crate::frame::LastPhase::PresentGate),
            )
            .add_systems(
                Update,
                (
                    crate::world::level::redraw::redraw_changed,
                    crate::world::level::drawing::draw_made,
                    freeze_drawn_statues,
                    crate::world::level::figures::draw_sitters,
                )
                    .chain()
                    .run_if(resource_exists::<Install>)
                    .in_set(crate::frame::WorldLiveSet)
                    // What the world pass made or changed is drawn in its frame, before cutscenes bind.
                    .after(crate::frame::WorldPassSet)
                    .before(crate::conversation::cutscene::CutsceneBindSet)
                    .before(crate::frame::ModeUpdateSet),
            )
            .add_systems(
                Update,
                (
                    crate::world::level::redraw::redraw_worn,
                    crate::world::level::figures::draw_figures,
                    crate::world::level::redraw::redraw_hero,
                    freeze_redressed_statues,
                )
                    .chain()
                    .run_if(resource_exists::<Install>)
                    .in_set(crate::frame::WorldLiveSet)
                    // Cutscene binds set `cut_worn` and spawn cutscene `Figure`s; dress and draw them before
                    // `CutsceneStepSet` prepares clips and steps the timeline at `t = 0`.
                    .in_set(crate::conversation::cutscene::CutsceneDressSet)
                    .before(crate::frame::ModeUpdateSet),
            );
    }
}

/// During NewSave the gated world frame publishes the switch, then returns before
/// walking the host parts. Finish just the switch after the mode's enter hooks.
/// Last still owns the load and keeps the client and event drain gated.
fn finish_interrupted_switch(
    mut switches: MessageReader<StateTransitionEvent<GameMode>>,
    load: Option<Res<ActiveLoad>>,
    mut commands: Commands,
) {
    for switch in switches.read() {
        if switch.exited == Some(GameMode::Loading)
            && switch.entered.is_some_and(|mode| mode != GameMode::Loading)
            && load
                .as_ref()
                .is_some_and(|load| matches!(load.step, LoadStep::NewGameAreaListAndFinish))
        {
            commands.queue(|world: &mut World| {
                // Headless loading apps can omit the scripting schedules.
                let _ = world.try_run_schedule(crate::scripting::world_pass::FrameSwitched);
            });
        }
    }
}

/// Clears [`WorldSwappedThisFrame`] at the start of the next frame so every `Last`-schedule observer
/// (`LastPhase::PresentGate`, `LastPhase::Screenshot`) sees the swap flag consistently on the swap frame.
fn clear_world_swapped(mut swapped: ResMut<WorldSwappedThisFrame>) {
    if swapped.0 {
        swapped.0 = false;
    }
}

/// Run condition for immediate post-swap transform propagation in `Last`: triggers only on frames where
/// [`despawn_level`] marked [`WorldSwappedThisFrame`] and Bevy's transform plugin initialized
/// [`StaticTransformOptimizations`](bevy::transform::systems::StaticTransformOptimizations).
fn should_propagate_swapped_transforms(
    swapped: Option<Res<WorldSwappedThisFrame>>,
    static_optimizations: Option<Res<bevy::transform::systems::StaticTransformOptimizations>>,
) -> bool {
    swapped.is_some_and(|s| s.0) && static_optimizations.is_some()
}

/// Pauses any animation clip started during `draw_made`'s `start_drawn_bodies` on creatures marked
/// [`Statue`](crate::scripting::performer::play_rows::Statue) before `PostUpdate` advances animations.
fn freeze_drawn_statues(
    statues: Query<
        &mut AnimationPlayer,
        (
            With<crate::scripting::performer::play_rows::Statue>,
            Without<crate::conversation::cutscene::Acting>,
        ),
    >,
) {
    pause_statue_players(statues);
}

/// Pauses any animation clip restarted during figure redress or hero redraw on creatures marked
/// [`Statue`](crate::scripting::performer::play_rows::Statue) before `PostUpdate` advances animations.
fn freeze_redressed_statues(
    statues: Query<
        &mut AnimationPlayer,
        (
            With<crate::scripting::performer::play_rows::Statue>,
            Without<crate::conversation::cutscene::Acting>,
        ),
    >,
) {
    pause_statue_players(statues);
}

fn pause_statue_players(
    mut statues: Query<
        &mut AnimationPlayer,
        (
            With<crate::scripting::performer::play_rows::Statue>,
            Without<crate::conversation::cutscene::Acting>,
        ),
    >,
) {
    for mut player in &mut statues {
        if player.as_ref().playing_animations().any(|(_, anim)| !anim.is_paused()) {
            player.pause_all();
        }
    }
}

/// Whether a multi-frame world load is currently active.
pub(crate) fn has_active_load(world: &World) -> bool {
    world.contains_resource::<ActiveLoad>()
}

#[cfg(test)]
pub(crate) fn insert_test_active_load(world: &mut World) {
    insert_active_load(
        world,
        LoadJob::AreaTransition {
            tag: "test_area".into(),
            waypoint: String::new(),
            same_list: true,
            started: Instant::now(),
        },
        LoadStep::WaitForScreen { rendered_frames: 0 },
    );
}

/// Dispatch and advance the multi-frame phased loading routines that replace the scene and its world graph.
pub(crate) fn run_world_load(world: &mut World) {
    let sync = crate::settings::Settings::in_world(world).load_sync;
    if !world.contains_resource::<ActiveLoad>() {
        begin_world_load(world);
    }
    if sync {
        while world.contains_resource::<ActiveLoad>() {
            step_active_load(world, true);
        }
    } else if world.contains_resource::<ActiveLoad>() {
        step_active_load(world, false);
    }
}

fn begin_world_load(world: &mut World) {
    match rules::rules(world).loading_routine() {
        Some(LoadRoutine::AreaTransition(arrival)) => begin_area_transition(world, &arrival.area, &arrival.waypoint),
        Some(LoadRoutine::GameLoad) => {
            if world.resource::<Interface>().loading_kind == LoadKind::NewGame as i32 {
                begin_new_game_load(world);
            } else {
                begin_save_load(world);
            }
        }
        _ => {}
    }
}

fn set_screen_next(world: &mut World, next: LoadScreenKind) {
    if let Some(mut screen) = world.get_resource_mut::<LoadScreen>()
        && !screen.up
    {
        screen.reborrow().map_unchanged(|s| &mut s.next).set_if_neq(next);
        screen.request_show();
    }
}

fn insert_active_load(world: &mut World, job: LoadJob, step: LoadStep) {
    let gate = ActiveLoadGate::open(world);
    world.insert_resource(ActiveLoad { job, step, gate });
}

/// Start an area transition (`UpdateAreaTransition` 0x006C7380): reject same-area no-ops immediately,
/// otherwise choose `LoadScreen.next`, open `LoadGate`, and enter Phase 1 (`WaitForScreen`).
fn begin_area_transition(world: &mut World, tag: &str, waypoint: &str) {
    // A transition to the area the party is already in sets no load: `ReadArrivalPoint` finds the target's id equal to
    // the controlled creature's area (0x006C7236) and answers false, so the kind becomes 1, which ends the load.
    // Nothing is saved, unloaded or loaded, the waypoint isn't read and the arrival isn't reached (DAOLib
    // dev/LOAD_EVENTS.md:202; issue #140). Scripts move within an area with UT_LocalJump and UT_TeamJump instead.
    let current = paragon_core::world::transition::is_current_area(
        world.resource::<AreaToShow>().0.as_ref().map(|a| a.tag.as_str()),
        tag,
    );
    if current {
        info!("area transition to {tag} at {waypoint}: the area is the current one, so nothing is done");
        loading::accept_arrival(world, tag, None);
        return;
    }
    let current_list = world.resource::<ModuleLists>().current_list.as_deref();
    let next_list = world
        .resource::<AreaListIndex>()
        .0
        .get(&tag.to_ascii_lowercase())
        .map(String::as_str);
    let (same_list, next) = classify_area_transition(
        world.get_resource::<ModuleLists>(),
        world.get_resource::<AreaListIndex>(),
        tag,
    );
    let source = world.resource::<AreaToShow>().0.as_ref().map(|a| a.tag.as_str());
    info!(
        source,
        target = tag,
        waypoint,
        ?current_list,
        ?next_list,
        "area transition started"
    );
    set_screen_next(world, next);
    insert_active_load(
        world,
        LoadJob::AreaTransition {
            tag: tag.to_owned(),
            waypoint: waypoint.to_owned(),
            same_list,
            started: Instant::now(),
        },
        LoadStep::WaitForScreen { rendered_frames: 0 },
    );
}

fn begin_save_load(world: &mut World) {
    let request_id = world
        .get_resource_mut::<LoadTracker>()
        .and_then(|mut t| t.take_pending());
    if let Some(target) = world.remove_resource::<PendingLoad>() {
        set_screen_next(world, LoadScreenKind::Town);
        let cosave_path = crate::save::savegame::save_path_in(world, target.name());
        insert_active_load(
            world,
            LoadJob::GameLoad {
                request_id,
                cosave_path,
                target,
            },
            LoadStep::WaitForScreen { rendered_frames: 0 },
        );
        return;
    }
    let failure = fail_game_load(world, FAIL_BAD_SAVE);
    let msg = format!("no save read for the loading mode ({:?})", failure.reason);
    LoadTracker::finish_in(
        world,
        request_id,
        LoadOutcome::Failed {
            error: msg.clone(),
            code: FAIL_BAD_SAVE,
        },
    );
    error!("load: {msg}");
}

fn begin_new_game_load(world: &mut World) {
    set_screen_next(world, LoadScreenKind::Town);
    insert_active_load(world, LoadJob::NewGame, LoadStep::WaitForScreen { rendered_frames: 0 });
}

fn step_active_load(world: &mut World, sync: bool) {
    let Some(active) = world.remove_resource::<ActiveLoad>() else {
        return;
    };
    // If an interrupting mode (e.g. a request taken during `LoadPhase::NewSave`) moved the controller out of
    // `GameMode::Loading` between frames, abort cleanly and release `LoadGate`.
    if !sync
        && world
            .get_resource::<GameModeController>()
            .is_some_and(|controller| controller.mode() != GameMode::Loading)
    {
        if let LoadJob::GameLoad { request_id, .. } = &active.job {
            LoadTracker::finish_in(world, *request_id, LoadOutcome::Interrupted);
        }
        if let Some(mut interface) = world.get_resource_mut::<Interface>() {
            interface.loading.interruptible = false;
        }
        ActiveLoadGate::close(active.gate, world);
        return;
    }
    let ActiveLoad { job, step, gate } = active;
    match advance_load_step(world, job, step, sync) {
        Some((job, step)) => world.insert_resource(ActiveLoad { job, step, gate }),
        None => ActiveLoadGate::close(gate, world),
    }
}

/// Both a rebuilt install and a reused one allow preparation to proceed.
fn switch_save_campaign(world: &mut World, request_id: Option<u64>, name: &str, campaign: &str) -> bool {
    if let Err(e) = switch_campaign_if_needed(world, campaign, false) {
        let failure = fail_game_load(world, FAIL_LOAD_AREA);
        LoadTracker::finish_in(
            world,
            request_id,
            LoadOutcome::Failed {
                error: e.clone(),
                code: FAIL_LOAD_AREA,
            },
        );
        error!(
            "load {name}: campaign switch to {campaign} failed: {e} ({:?})",
            failure.reason
        );
        return false;
    }
    true
}

fn advance_load_step(world: &mut World, mut job: LoadJob, step: LoadStep, sync: bool) -> Option<(LoadJob, LoadStep)> {
    match step {
        LoadStep::WaitForScreen { mut rendered_frames } => {
            if !wait_for_screen(world, &mut rendered_frames, sync) {
                return Some((job, LoadStep::WaitForScreen { rendered_frames }));
            }
            let next_step = match &job {
                LoadJob::AreaTransition { tag, .. } => LoadStep::BackgroundPrep {
                    task: spawn_area_background_prep(world, tag),
                },
                LoadJob::GameLoad { request_id, target, .. } => match target {
                    PendingLoad::ByName(save_name) => {
                        let save_name = save_name.clone();
                        let saves_dir = crate::settings::Settings::in_world(world).saves_dir.clone();
                        LoadStep::OpenSave {
                            task: ComputeTaskPool::get_or_init(Default::default).spawn(async move {
                                paragon_assets::profile::on_pool(|| {
                                    crate::save::savegame::open_with_saves_dir(&save_name, saves_dir.as_deref())
                                })
                            }),
                        }
                    }
                    PendingLoad::Opened(loaded) => {
                        if !switch_save_campaign(world, *request_id, &loaded.name, &loaded.save.campaign.resource) {
                            return None;
                        }
                        LoadStep::BackgroundPrep {
                            task: spawn_save_background_prep(world, loaded),
                        }
                    }
                },
                LoadJob::NewGame => {
                    if sync {
                        LoadStep::NewGameModuleAndPlayer
                    } else {
                        // Run steps 1..0xC (`LoadPhase::NewSave`) immediately after screen wait, then yield one frame
                        // before `LoadPhase::AreaList` so `interruptible` is observable across a frame boundary.
                        if !new_game_module_and_player(world) {
                            return None;
                        }
                        LoadStep::NewGameAreaListAndFinish
                    }
                }
            };
            Some((job, next_step))
        }
        LoadStep::OpenSave { mut task } => {
            if !sync && !task.is_finished() {
                return Some((job, LoadStep::OpenSave { task }));
            }
            let opened = block_on(&mut task);
            let LoadJob::GameLoad { request_id, target, .. } = &mut job else {
                return None;
            };
            let name = target.name().to_owned();
            let opened = match opened {
                Ok(opened) => opened,
                Err(e) => {
                    crate::save::savegame::loading::report_unreadable_save(world);
                    // The existing world has not been touched yet: finish `GameMode::Loading` back to the
                    // prior mode without triggering `GameMode::Pregame` / `start_over` (which would destroy
                    // a live in-game session and wipe `popup_pending`).
                    if let Some(mut interface) = world.get_resource_mut::<Interface>() {
                        loading::finish_load(&mut interface, 0);
                    }
                    LoadTracker::finish_in(
                        world,
                        *request_id,
                        LoadOutcome::Failed {
                            error: e.clone(),
                            code: FAIL_BAD_SAVE,
                        },
                    );
                    error!("save screen: loading {name}: {e}");
                    return None;
                }
            };
            if let Err(e) = validate_opened_save_module(world, &opened) {
                if let Some(mut interface) = world.get_resource_mut::<Interface>() {
                    loading::finish_load(&mut interface, 0);
                }
                LoadTracker::finish_in(
                    world,
                    *request_id,
                    LoadOutcome::Failed {
                        error: e.clone(),
                        code: FAIL_LOAD_AREA,
                    },
                );
                error!("save screen: loading {name}: {e}");
                return None;
            }
            if !switch_save_campaign(world, *request_id, &name, &opened.save.campaign.resource) {
                return None;
            }
            // Flip `front_end = 2` only after `.das` parsing, module validation, and campaign switch succeed.
            #[cfg(feature = "gui")]
            crate::ui::saves::into_game(world);
            let prep_task = spawn_save_background_prep(world, &opened);
            *target = PendingLoad::Opened(opened);
            Some((job, LoadStep::BackgroundPrep { task: prep_task }))
        }
        LoadStep::BackgroundPrep { mut task } => {
            if !sync && !task.is_finished() {
                return Some((job, LoadStep::BackgroundPrep { task }));
            }
            let prepared = block_on(&mut task);
            match job {
                LoadJob::AreaTransition {
                    tag,
                    waypoint,
                    same_list,
                    started,
                } => finish_area_transition(world, &tag, &waypoint, same_list, started, prepared),
                LoadJob::GameLoad {
                    request_id,
                    cosave_path,
                    target,
                } => finish_save_load_job(world, request_id, cosave_path.as_deref(), target, prepared),
                LoadJob::NewGame => {}
            }
            None
        }
        LoadStep::NewGameModuleAndPlayer => {
            if !new_game_module_and_player(world) {
                return None;
            }
            Some((job, LoadStep::NewGameAreaListAndFinish))
        }
        LoadStep::NewGameAreaListAndFinish => {
            new_game_area_list_and_finish(world);
            None
        }
    }
}

/// Yield `SCREEN_WAIT_FRAMES` rendered frames after `LoadScreen::up` becomes true so Bevy + Ruffle draw and
/// animate the loading screen before any heavy work begins. Skipped in headless mode (no `LoadScreen` resource)
/// or when `sync` (`PARAGON_LOAD_SYNC=1`) is set.
fn wait_for_screen(world: &World, rendered_frames: &mut u8, sync: bool) -> bool {
    if sync {
        return true;
    }
    let Some(screen) = world.get_resource::<LoadScreen>() else {
        return true;
    };
    if !screen.up {
        return false;
    }
    if *rendered_frames < SCREEN_WAIT_FRAMES {
        *rendered_frames += 1;
        return false;
    }
    true
}

impl PreparedAreaLoad {
    pub(crate) fn prepare_level(
        install: &std::sync::Arc<paragon_assets::Index>,
        definitions: Option<&paragon_assets::Materials>,
        area: crate::world::area::Area,
        collision_enabled: bool,
    ) -> Result<Self, String> {
        let grade = area
            .area_id
            .and_then(|id| crate::render::grade::of_area(install, id).ok());
        let level = area.layout.to_ascii_lowercase();
        let walk_grid = crate::movement::walk::grid_overlay::prepare_grid(install, &level, collision_enabled)?;
        let level_assets =
            definitions.map(|defs| crate::world::level::layout::prepare_level_off_thread(install, defs, &level));
        Ok(Self {
            area,
            grade,
            walk_grid,
            level_assets,
            area_assets: None,
        })
    }
}

fn spawn_area_background_prep(world: &World, tag: &str) -> Task<Result<PreparedAreaLoad, String>> {
    let install = world.resource::<Install>().0.clone();
    let definitions = world
        .get_resource::<crate::world::level::MaterialDefinitions>()
        .map(|d| d.0.clone());
    let detail = world
        .get_resource::<Interface>()
        .map_or(0, |ui| ui.graphics_detail_level);
    let has_kept_area = world
        .get_resource::<paragon_core::world::state::object_table::Objects>()
        .zip(world.get_resource::<crate::world::area::KeptAreas>())
        .is_some_and(|(table, kept)| kept.find(table, tag, |e| world.get(e)).is_some());
    let (saved_area, raw_file) = if has_kept_area {
        (None, None)
    } else {
        let tree = world.get_resource::<crate::save::savegame::SaveTree>();
        (tree.and_then(|t| t.area(tag)), tree.and_then(|t| t.raw_file().cloned()))
    };
    let tag = tag.to_owned();
    let collision_enabled = !crate::settings::Settings::in_world(world).no_ground;
    ComputeTaskPool::get_or_init(Default::default).spawn(async move {
        paragon_assets::profile::on_pool(move || {
            let mut area = crate::world::area::Area::read(&install, &tag)?;
            // Overlay the saved area (or filter by graphics detail) once off-thread so `prepare_arrival`
            // does not re-read `SaveTree` and re-overlay on the main thread. Same-list returns reuse
            // `KeptAreas`, and if the `.are`'s internal tag differs from `tag` we leave `min_importance`
            // unset so `prepare_arrival` resolves against `area.tag`.
            if !has_kept_area && area.tag.eq_ignore_ascii_case(&tag) {
                area.apply_saved_or_select(saved_area.as_ref(), raw_file, detail);
            }
            let mut prepared =
                PreparedAreaLoad::prepare_level(&install, definitions.as_deref(), area, collision_enabled)?;
            if !has_kept_area && let Some(defs) = definitions.as_deref() {
                if prepared.area.min_importance.is_some() {
                    prepared.area_assets = Some(area_contents::prepare_area_assets_off_thread(
                        &install,
                        defs,
                        &prepared.area,
                    ));
                } else {
                    let mut preview = prepared.area.clone();
                    preview.apply_saved_or_select(saved_area.as_ref(), None, detail);
                    prepared.area_assets =
                        Some(area_contents::prepare_area_assets_off_thread(&install, defs, &preview));
                }
            }
            Ok(prepared)
        })
    })
}

fn finish_area_transition(
    world: &mut World,
    tag: &str,
    waypoint: &str,
    same_list: bool,
    started: Instant,
    prepared: Result<PreparedAreaLoad, String>,
) {
    let swap = |world: &mut World| -> Result<(), String> {
        let mut prepared = prepared?;
        let area_assets = prepared.area_assets.take();
        // Once preparation succeeds the whole swap runs in one tick.
        let Some(walk_grid) = area_teardown_and_level(world, tag, waypoint, same_list, prepared)? else {
            return Ok(());
        };
        let area = install_area(world, walk_grid, area_assets)?;
        area_spawn_hero_and_place_party(world, area, tag, waypoint, same_list, started)?;
        area_contents::begin_load_steps(world);
        Ok(())
    };
    if let Err(e) = swap(world) {
        let failure = paragon_core::world::World::from_ecs_mut(world).fail_load(FAIL_LOAD_AREA);
        warn!("area transition to {tag}: {e}: {:?}", failure.reason);
    }
}

fn finish_save_load_job(
    world: &mut World,
    request_id: Option<u64>,
    cosave_path: Option<&std::path::Path>,
    target: PendingLoad,
    prepared: Result<PreparedAreaLoad, String>,
) {
    let name = target.name().to_owned();
    let fail = |world: &mut World, code: i32, msg: String| {
        let failure = fail_game_load(world, code);
        LoadTracker::finish_in(
            world,
            request_id,
            LoadOutcome::Failed {
                error: msg.clone(),
                code,
            },
        );
        error!("load {name}: {msg} ({:?})", failure.reason);
    };
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(e) => {
            fail(world, FAIL_LOAD_AREA, e);
            return;
        }
    };
    let PendingLoad::Opened(loaded) = target else {
        fail(world, FAIL_BAD_SAVE, "missing save state".into());
        return;
    };
    // Run the ECS teardown and save rebuild atomically in one tick once off-thread prep finishes.
    if let Err((code, message, already_failed)) =
        teardown_and_level_from_save(world, loaded, prepared.area, prepared.grade, prepared.level_assets)
    {
        if let Some(failure) = already_failed {
            LoadTracker::finish_in(
                world,
                request_id,
                LoadOutcome::Failed {
                    error: message.clone(),
                    code,
                },
            );
            error!("load {name}: {message} ({:?})", failure.reason);
        } else {
            fail(world, code, message);
        }
        return;
    }
    // Unlike area transitions (which spawn the hero at `StartAt` before `party_arrives` + `begin_load_steps`),
    // save loads run `finish_arrival` before `finish_save_load` (`spawn_character`) so `loaded_stand` draws the
    // hero at the position left by `party_arrives` and `AREALOADSAVE_SPECIAL`.
    let install = |world: &mut World| {
        let area = install_area(world, prepared.walk_grid, prepared.area_assets)?;
        area_contents::finish_arrival(world, area);
        finish_save_load(world, &name, cosave_path)
    };
    if let Err(e) = install(world) {
        fail(world, FAIL_LOAD_AREA, e);
        return;
    }
    LoadTracker::finish_in(world, request_id, LoadOutcome::Loaded);
}

/// Travel and save restoration both need a live area and its required grid before
/// beginning arrival. A retained grid alone cannot prove that this load installed one.
fn install_area(
    world: &mut World,
    walk_grid: PreparedWalkGrid,
    area_assets: Option<PreparsedAreaAssets>,
) -> Result<u32, String> {
    let expects_grid = walk_grid.grid.is_some();
    let used = world
        .run_system_cached_with(crate::movement::walk::grid_overlay::read_grid, Some(walk_grid))
        .map_err(|e| format!("walk grid: {e}"))?;
    if !used {
        return Err("prepared walk grid did not match the level".into());
    }
    let built = world.run_system_cached_with(area_contents::build_area, area_assets);
    let area = built
        .map_err(|e| format!("area: {e}"))?
        .then(|| world.resource::<crate::world::level::ShownArea>().0)
        .flatten()
        .ok_or("destination area was not built")?;
    if expects_grid && crate::movement::walk::shown_grid_in(world).is_none() {
        return Err("playable area walk grid failed to install".into());
    }
    Ok(area)
}

/// Teardown and level spawn step of an area transition's atomic swap. Returns `Ok(None)` if arrival acceptance failed.
fn area_teardown_and_level(
    world: &mut World,
    tag: &str,
    waypoint: &str,
    same_list: bool,
    prepared: PreparedAreaLoad,
) -> Result<Option<PreparedWalkGrid>, String> {
    let _phase = paragon_assets::profile::phase("change_area (self)");
    info!("area transition to {tag} at {waypoint}: level {}", prepared.area.layout);
    // A conversation's line cut let go now, its actors put back and unfrozen before the party is placed in the area
    // entered: let go a frame later, its release would put the party back at its places in the area left (#63:
    // Ostagar's gate to the Wilds, the gate guard's line).
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::loading::let_go_line) {
        warn!("area transition: the line's cut: {e}");
    }
    // A standalone area's identity comes from the hero's location; resolve departing areas before
    // `exit_area` detaches the party and clears the hero's area.
    let gone = paragon_core::world::transition::areas_to_let_go(rules::rules(world), tag);
    // The swap of another list begins by taking the party out of its area and draining the AI events
    // (`UpdateAreaListSwap` 0x006C8800, its first step: `RemovePartyFromArea` 0x006C8720, then `AIMaster::Update(0)`),
    // so the area left hears the controlled creature's EXIT before it is written and let go: the camp's script clears
    // the party-at-camp flag on it (#292). The light loading has no such step (`UpdateLightLoading` 0x006C8420): the
    // party leaves the area inside its placement, after the world's reset, and the area left hears EXIT from the
    // drain of the area's load steps, after the new area's SPECIAL.
    if !same_list && let Err(e) = world.run_system_cached(crate::scripting::exit_area) {
        warn!("area transition: the controlled creature's exit: {e}");
    }
    // The swap's step 1 pauses the game once the party has left (`UpdateAreaListSwap` 0x006C8800, 0x006C8B15).
    if !same_list && !world.resource::<WorldClock>().paused() {
        rules::rules_mut(world).update_area_list_swap_begin();
    }
    // Within the list in memory nothing is written or let go (the light loading, state 5): the area left keeps its
    // objects and the rooms seen in it. A swap writes and lets go every area of the list (state 4's steps 3 to 5).
    if !gone.is_empty() {
        crate::save::savegame::loading::leave_areas(world, &gone);
    }
    // The area is built in mode 9 (Loading), the mode in which a placed creature is not snapped to the ground
    // (0x006B5F76); the area's load steps end it (core's `area_load_steps`). The kind's routine
    // (`UpdateAreaTransition` 0x006C7380): the arrival found above, `ReadArrivalPoint` (0x006C7080) sets the light
    // loading's kind or the list swap's.
    let failed = loading::accept_arrival(world, tag, Some(same_list));
    if let Some(failure) = failed {
        warn!("area transition to {tag}: the load failed: {:?}", failure.reason);
        return Ok(None);
    }
    // The light loading's first step resets the world it leaves (`ResetWorldForLoad` 0x006C5E40, core's
    // `reset_world_for_load`): the area's own effects removed, every projectile cleared and every bark ended with its
    // end action. The area's sounds and visual effects go with its root below. The list swap has no such step.
    if same_list {
        rules::rules_mut(world)
            .with_installed_tables(paragon_core::game_modes::game_mode_loading::reset_world_for_load);
    }
    let area = world
        .run_system_cached_with(crate::world::area::prepare_arrival, prepared.area)
        .expect("arrival area can be prepared");
    // The area left: its level and everything placed under it, and any drawing of the hero left
    // outside it (one spawned for the area as its root went is left without a parent). The next rows of the creatures
    // that stay in it are kept for their drawing again (a creature seated sits when the party comes back, #571).
    crate::scripting::performer::play_rows::keep_drawn_rows(world);
    despawn_level(world);
    world.insert_resource(crate::render::grade::AreaGradeSetting(prepared.grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(AreaToShow(Some(area)));
    spawn_prepared_level(world, prepared.level_assets)?;
    Ok(Some(prepared.walk_grid))
}

/// For a campaign that starts directly in its `.cif` entry area without a waypoint tag (e.g. `dao_prc_lel`,
/// `dao_prc_drk`), resolve the arrival point and facing from the `.cif`'s entry position/orientation.
fn campaign_entry_start(rules: &paragon_core::world::World, tag: &str, waypoint: &str) -> Option<(Vec3, Quat)> {
    if !waypoint.is_empty() {
        return None;
    }
    let lists = rules.module_lists();
    if lists.entry_area.is_empty() || !lists.entry_area.eq_ignore_ascii_case(tag) {
        return None;
    }
    let pos = lists.entry_position?;
    let turn = lists
        .entry_orientation
        .filter(|o| o[0] * o[0] + o[1] * o[1] > 1e-6)
        .map_or(Quat::IDENTITY, |o| Quat::from_rotation_z((-o[0]).atan2(o[1])));
    Some((Vec3::from_array(pos), turn))
}

/// Locate the waypoint, spawn the hero and place the party before any arrival callback.
fn area_spawn_hero_and_place_party(
    world: &mut World,
    area: u32,
    tag: &str,
    waypoint: &str,
    same_list: bool,
    started: Instant,
) -> Result<(), String> {
    // The arrival waypoint, found by its tag in the module's tag index now that the area's objects are in it
    // (`GetWaypointIdByTag` 0x005FF890). An empty tag, or one no waypoint has: use the campaign's `.cif` entry
    // position when arriving at its `entry_area`, else the origin facing +y (0x006C7080, 0x006C7288 .. 0x006C7320:
    // the request's tag empty or GetWayPointById null; DAOLib dev/LOAD_EVENTS.md, "An arrival at an empty or unknown
    // waypoint"; #72). The party is then placed about it as about a waypoint (0x006C73C0).
    let found = paragon_core::world::transition::find_waypoint(rules::rules(world), waypoint)
        .map(|(at, turn)| (at.glam(), turn.glam()))
        .or_else(|| campaign_entry_start(rules::rules(world), tag, waypoint));
    if found.is_none() {
        warn!("area transition to {tag}: no waypoint {waypoint:?}; arriving at the origin, as the engine does");
    }
    let start = found.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
    world.insert_resource(StartAt(Some(start.0.truncate()), Some(start.1)));
    spawn_hero_character(world)?;
    // The party placed by core's `place_party` (the engine's arrival formation, PlaceParty 0x006C73C0), the controlled
    // creature at the point and the others at their slots; the nearest safe place about each is found here, on the
    // walk grid and the ground. Each placement takes the creature out of the area it is in and puts it in this one,
    // with its events, effects and AI level.
    let install = Install::of(world);
    let data = InstallData::of(install.as_deref());
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    let ground = world.get_resource::<crate::movement::ground::Ground>().cloned();
    let (at, turn) = start;
    let arrival = Arrival {
        at: at.core(),
        ahead: (turn * Vec3::Y).core(),
        facing: turn.to_euler(EulerRot::ZYX).0.to_degrees(),
    };
    let scene = crate::movement::walkgrid::SceneOf(ground.as_ref());
    let mut safe = |rules: &paragon_core::world::World, member, spot| {
        paragon_core::world::transition::arrival_spot(rules, tables, area, member, spot, &scene)
    };
    let played = area_contents::party_arrives(world, area, PartyPlacing::Arrival(arrival, &mut safe));
    let rules = rules::rules_mut(world);
    // `UpdateLightLoading` sets the loading mode's LOD gate right after `PlaceParty` (0x006C8650); the swap's steps
    // 0xD and 0xE set none and unpause the game (`UpdateAreaListSwap` 0x006C8800).
    if !same_list {
        // Training can refuse the unpause and send the popup refresh through the rules.
        rules.update_area_list_swap_end();
    }
    world
        .run_system_cached_with(show_arrival, (start, same_list, played))
        .expect("arrival presentation can run");
    let w = rules::rules(world);
    let at = w.place(w.hero()).map(|p| p.position);
    info!(
        area = tag,
        x = at.map(|p| p.x),
        y = at.map(|p| p.y),
        z = at.map(|p| p.z),
        "area transition finished"
    );
    if paragon_assets::profile::enabled() {
        info!(
            "area transition took {:.2} s\n{}",
            started.elapsed().as_secs_f32(),
            paragon_assets::profile::take_report()
        );
        if let Some(stats) = world.get_resource::<crate::world::level::pictures::PictureStats>() {
            crate::world::level::pictures::report_pictures(stats, "after the transition");
        }
    }
    Ok(())
}

fn despawn_matching<F: QueryFilter>(world: &mut World) {
    let entities: Vec<Entity> = world.query_filtered::<Entity, F>().iter(world).collect();
    for entity in entities {
        if let Ok(entity_mut) = world.get_entity_mut(entity) {
            entity_mut.despawn();
        }
    }
}

/// Tear down the current level and reset all per-area ECS caches and room state before spawning the next scene.
pub(crate) fn despawn_level(world: &mut World) {
    world.get_resource_or_init::<WorldSwappedThisFrame>().0 = true;
    // Both ResetWorldForLoad (0x006C5E40) and CCArea::DestroyContents (0x00684760)
    // call VfxManager::DestroyAllEffects (0x0079E0B0). An effect on a retained
    // drawing still owns parts of the outgoing scene. PartOf releases those too.
    despawn_matching::<(With<crate::render::vfx::playing::VisualEffect>, Allow<Disabled>)>(world);
    despawn_matching::<With<LevelRoot>>(world);
    despawn_matching::<
        Or<(
            With<Player>,
            With<crate::movement::walk::grid_overlay::Overlay>,
            With<crate::conversation::dialogue::barks::Bark>,
            With<crate::conversation::cutscene::Figure>,
            With<crate::conversation::cutscene::Acting>,
        )>,
    >(world);
    #[cfg(feature = "gui")]
    despawn_matching::<With<crate::world::level::Paperdoll>>(world);
    crate::world::rooms::reset_area_rooms(world);
    crate::scripting::performer::level_of_detail::reset_lod_state(world);
    world.remove_resource::<crate::movement::ground::Ground>();
    if let Some(mut orders) = world.get_resource_mut::<paragon_core::app::host_orders::HostOrders>() {
        orders.clear_hero_placement();
    }
    if let Some(mut library) = world.get_resource_mut::<crate::render::vfx::EffectLibrary>() {
        library.clear_area_assets();
    }
    if let Some(mut cache) = world.get_resource_mut::<crate::world::level::loader::AreaRenderCache>() {
        cache.clear();
    }
    if let Some(mut cache) = world.get_resource_mut::<crate::creature::anim::ClipCache>() {
        cache.clear();
    }
    if let Some(mut pending) = world.get_resource_mut::<crate::world::level::pending::PendingAssets>() {
        pending.advance_generation();
    }
    if world.contains_resource::<crate::world::level::pictures::PictureStats>() {
        world.resource_scope(
            |world, mut pictures: Mut<crate::world::level::pictures::PictureStats>| {
                let device = world.get_resource::<bevy::render::renderer::RenderDevice>();
                let adapter = world.get_resource::<bevy::render::renderer::RenderAdapter>();
                pictures.evict_for_level_teardown(device, adapter);
            },
        );
    }
    if world.contains_resource::<crate::audio::creature_sound::ClipNames>() {
        world.resource_scope(|world, mut names: Mut<crate::audio::creature_sound::ClipNames>| {
            if let Some(assets) = world.get_resource::<Assets<AnimationClip>>() {
                names.retain_live(assets);
            }
        });
    }
}

/// Hand the party's pause row to the drawings and put the free camera behind the arrival.
/// The explore camera covers it from the next frame.
fn show_arrival(
    In(((at, turn), light_load, played)): In<((Vec3, Quat), bool, Vec<u32>)>,
    mut interface: ResMut<Interface>,
    mut rows: Option<MessageWriter<paragon_core::animation::play::RowPlay>>,
    mut cameras: Query<(&mut Transform, Option<&mut FreeCameraState>), With<crate::render::render_path::PathCamera>>,
) {
    if light_load && !interface.loading_lod {
        interface.loading_lod = true;
    }
    // `CCCreature::Play(1, 1.0, 0x00AFF63C, 1)`, PlaceParty 0x006C7511.
    if !played.is_empty()
        && let Some(rows) = rows.as_mut()
    {
        rows.write_batch(played.into_iter().map(|object| paragon_core::animation::play::RowPlay {
            blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
            object,
            row: 1,
        }));
    }
    let facing = turn * Vec3::Y;
    let target = crate::coords::to_bevy(at + Vec3::Z * 1.2);
    let behind = Vec3::new(-facing.x, 0.0, facing.y).normalize_or(Vec3::Z) * 5.0;
    let eye = target + behind + Vec3::Y * 2.0;
    let pose = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    let (yaw, pitch, _) = pose.rotation.to_euler(EulerRot::YXZ);
    for (mut camera, state) in &mut cameras {
        *camera = pose;
        if let Some(mut state) = state {
            state.yaw = yaw;
            state.pitch = pitch;
        }
    }
}

#[cfg(test)]
mod entry_start_tests {
    use super::*;

    #[test]
    fn campaign_entry_start_resolves_entry_area_pose_only_without_waypoint() {
        let mut w = paragon_core::world::World::default();
        {
            let lists = w.module_lists_mut();
            lists.entry_area = "drk100ar_gates".into();
            lists.entry_position = Some([177.8, 710.8, 1.85]);
            lists.entry_orientation = Some([-1.0, 0.0, 0.0]);
        }
        let (pos, turn) = campaign_entry_start(&w, "DRK100AR_GATES", "").expect("entry pose");
        assert_eq!(pos, Vec3::new(177.8, 710.8, 1.85));
        let forward = turn * Vec3::Y;
        assert!(
            (forward - Vec3::NEG_X).length() < 1e-4,
            "expected -X facing, got {forward:?}"
        );

        assert!(campaign_entry_start(&w, "drk100ar_gates", "some_wp").is_none());
        assert!(campaign_entry_start(&w, "other_area", "").is_none());
    }
}

#[cfg(test)]
mod swap_transform_propagation_tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[derive(Resource, Default)]
    struct SwapFixture {
        trigger: bool,
        root: Option<Entity>,
        child: Option<Entity>,
    }

    #[derive(Resource, Default)]
    struct SeenInUpdate {
        root_rot: Option<Quat>,
        child_pos: Option<Vec3>,
    }

    /// Regression (INV46-02): after a `Last`-schedule level swap (`WorldSwappedThisFrame(true)`),
    /// `LevelRoot` (with -90° X rotation) and its descendants must already have propagated
    /// `GlobalTransform`s before the next frame's `Update` runs.
    #[test]
    fn swapped_level_root_and_child_have_propagated_global_transforms_before_next_update() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::state::app::StatesPlugin,
            bevy::transform::TransformPlugin,
            crate::frame::FrameOrderPlugin,
            TransitionPlugin,
        ))
        .init_state::<GameMode>()
        .init_resource::<SwapFixture>()
        .init_resource::<SeenInUpdate>();

        let simulate_world_load =
            |mut commands: Commands, mut swapped: ResMut<WorldSwappedThisFrame>, mut fixture: ResMut<SwapFixture>| {
                if !fixture.trigger {
                    return;
                }
                fixture.trigger = false;
                swapped.0 = true;
                let root = commands
                    .spawn((LevelRoot, Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2))))
                    .id();
                let child = commands
                    .spawn((Transform::from_translation(Vec3::new(1.0, 2.0, 3.0)), ChildOf(root)))
                    .id();
                fixture.root = Some(root);
                fixture.child = Some(child);
            };
        let observe_in_update =
            |fixture: Res<SwapFixture>, globals: Query<&GlobalTransform>, mut seen: ResMut<SeenInUpdate>| {
                if let Some(root) = fixture.root
                    && let Ok(g) = globals.get(root)
                {
                    seen.root_rot = Some(g.to_scale_rotation_translation().1);
                }
                if let Some(child) = fixture.child
                    && let Ok(g) = globals.get(child)
                {
                    seen.child_pos = Some(g.translation());
                }
            };
        app.add_systems(Last, simulate_world_load.in_set(crate::frame::LastPhase::WorldLoad))
            .add_systems(Update, observe_in_update.in_set(crate::frame::WorldPassSet));

        let expected_rot = Quat::from_rotation_x(-FRAC_PI_2);
        // Rotating (1, 2, 3) by -90° around X maps (x, y, z) -> (x, z, -y) = (1, 3, -2).
        let expected_pos = Vec3::new(1.0, 3.0, -2.0);

        // Frame 1: swap happens in `LastPhase::WorldLoad`; transforms must be propagated before Frame 1 ends.
        app.world_mut().resource_mut::<SwapFixture>().trigger = true;
        app.update();

        let (root, child) = {
            let fixture = app.world().resource::<SwapFixture>();
            (fixture.root.unwrap(), fixture.child.unwrap())
        };
        let root_rot = app
            .world()
            .get::<GlobalTransform>(root)
            .unwrap()
            .to_scale_rotation_translation()
            .1;
        let child_pos = app.world().get::<GlobalTransform>(child).unwrap().translation();
        assert!(
            root_rot.dot(expected_rot).abs() > 0.9999,
            "LevelRoot GlobalTransform must carry -90° X rotation right after Last swap: got {root_rot:?}"
        );
        assert!(
            child_pos.distance(expected_pos) < 1e-4,
            "child GlobalTransform must be propagated right after Last swap: got {child_pos:?}, expected {expected_pos:?}"
        );

        // Frame 2: `Update` sees the already-propagated `GlobalTransform`s before `PostUpdate` runs.
        app.update();
        let seen = app.world().resource::<SeenInUpdate>();
        assert!(
            seen.root_rot.unwrap().dot(expected_rot).abs() > 0.9999,
            "Update must observe propagated LevelRoot rotation: {:?}",
            seen.root_rot
        );
        assert!(
            seen.child_pos.unwrap().distance(expected_pos) < 1e-4,
            "Update must observe propagated child translation: {:?}",
            seen.child_pos
        );
        assert!(
            !app.world().resource::<WorldSwappedThisFrame>().0,
            "First::clear_world_swapped resets the swap flag on the following frame"
        );
    }

    /// Headless test apps that omit `TransformPlugin` or `WorldSwappedThisFrame` must not panic on `Last`.
    #[test]
    fn headless_app_without_transform_plugin_or_swap_resource_does_not_panic() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .add_plugins((
                bevy::state::app::StatesPlugin,
                crate::frame::FrameOrderPlugin,
                TransitionPlugin,
            ))
            .init_state::<GameMode>();

        app.world_mut().resource_mut::<WorldSwappedThisFrame>().0 = true;
        app.update();

        app.world_mut().remove_resource::<WorldSwappedThisFrame>();
        app.world_mut().run_schedule(Last);
    }
}
