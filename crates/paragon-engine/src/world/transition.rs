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
//! conversation's or a cutscene's end), and carried out by the mode's update ([`update_loading_mode`]) and the
//! multi-frame phased load state machine ([`ActiveLoad`]); the area's load steps end it.

mod loading;

use crate::movement::walk::grid_overlay::{PreparedWalkGrid, PreparsedWalkGrid};
use crate::save::savegame::loading::{
    LoadOutcome, LoadTracker, PendingLoad, fail_game_load, finish_save_load, new_game_area_list_and_finish,
    new_game_module_and_player, spawn_save_background_prep, teardown_and_level_from_save,
};
use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::rules;
use crate::ui::loadscreen::{Kind as LoadScreenKind, LoadScreen};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{AreaToShow, Install, LevelBounds, LevelName, LevelRoot, Player, StartAt};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::ecs::query::QueryFilter;
use bevy::prelude::*;
use bevy::tasks::{ComputeTaskPool, Task, block_on};
use loading::{
    ActiveLoadPhase, AreaStep, AreaTransitionState, GameLoadState, NewGameStep, SCREEN_WAIT_FRAMES, SaveStep,
};
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::game_modes::game_mode_loading::LoadRoutine;
use paragon_core::gui::mode_effects::{FAIL_BAD_SAVE, FAIL_LOAD_AREA, LoadKind};
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::area_list::ModuleLists;
use paragon_core::world::resources::AreaListIndex;
use paragon_core::world::state::timer::WorldClock;
use paragon_core::world::transition::Arrival;
use std::time::Instant;

#[cfg(test)]
pub(crate) use loading::LoadStage;
pub(crate) use loading::{ActiveLoad, PreparedAreaLoad, update_loading_mode};

pub struct TransitionPlugin;

impl Plugin for TransitionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StartAt>()
            .init_resource::<LoadTracker>()
            .init_resource::<crate::world::level::module_events::ModuleLoaded>()
            .init_resource::<crate::world::level::ShownArea>()
            .init_resource::<crate::save::savegame::SaveTree>()
            .init_resource::<crate::world::area::Fixtures>()
            .init_resource::<crate::world::area::KeptAreas>()
            .add_systems(
                Update,
                loading::prepare_load_screen
                    .in_set(crate::frame::InterfaceUpdateSet)
                    .before(crate::ui::loadscreen::LoadScreenUpdate),
            )
            .add_systems(
                Last,
                (
                    update_loading_mode
                        .run_if(in_state(GameMode::Loading))
                        .run_if(load_in_progress)
                        .run_if(not(resource_exists::<ActiveLoad>)),
                    run_world_load.run_if(loading::should_run_world_load),
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    crate::world::level::redraw::redraw_changed,
                    crate::world::level::drawing::draw_made,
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

/// Whether a multi-frame world load is currently active.
pub(crate) fn has_active_load(world: &World) -> bool {
    world.contains_resource::<ActiveLoad>()
}

#[cfg(test)]
pub(crate) fn insert_test_active_load(world: &mut World) {
    insert_active_load(
        world,
        ActiveLoadPhase::AreaTransition(AreaTransitionState {
            tag: "test_area".into(),
            waypoint: String::new(),
            same_list: true,
            started: Instant::now(),
            step: AreaStep::WaitForScreen { rendered_frames: 0 },
        }),
    );
}

fn load_in_progress(interface: Option<Res<Interface>>) -> bool {
    interface.is_some_and(|ui| !ui.loading.is_finished() && ui.loading_kind != LoadKind::Save as i32)
}

enum StepOutcome {
    Continue,
    Finished,
}

/// Dispatch and advance the multi-frame phased loading routines that replace the scene and its world graph.
fn run_world_load(world: &mut World) {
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

/// Drive a save load or new game load synchronously to completion through the unified phased state machine.
#[cfg(test)]
pub(crate) fn run_game_load_sync(world: &mut World) {
    if !world.contains_resource::<ActiveLoad>() {
        let kind = world.resource::<Interface>().loading_kind;
        if kind == LoadKind::NewGame as i32 {
            begin_new_game_load(world);
        } else {
            begin_save_load(world);
        }
    }
    while world.contains_resource::<ActiveLoad>() {
        step_active_load(world, true);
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

#[cfg(feature = "remote")]
fn insert_active_load(world: &mut World, phase: ActiveLoadPhase) {
    let gate = crate::remote::status::LoadGate::open(world);
    world.insert_resource(ActiveLoad { phase, gate });
}

#[cfg(not(feature = "remote"))]
fn insert_active_load(world: &mut World, phase: ActiveLoadPhase) {
    world.insert_resource(ActiveLoad { phase });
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
        world
            .run_system_cached_with(loading::accept_arrival, (tag.is_empty(), None))
            .expect("arrival state can be updated");
        return;
    }
    let current_list = world.resource::<ModuleLists>().current_list.as_deref();
    let next_list = world
        .resource::<AreaListIndex>()
        .0
        .get(&tag.to_ascii_lowercase())
        .map(String::as_str);
    let same_list = paragon_core::world::transition::same_list(current_list, next_list);
    info!("area transition: list {current_list:?} to {next_list:?}");
    let next = if same_list {
        LoadScreenKind::Light
    } else {
        LoadScreenKind::Town
    };
    set_screen_next(world, next);
    insert_active_load(
        world,
        ActiveLoadPhase::AreaTransition(AreaTransitionState {
            tag: tag.to_owned(),
            waypoint: waypoint.to_owned(),
            same_list,
            started: Instant::now(),
            step: AreaStep::WaitForScreen { rendered_frames: 0 },
        }),
    );
}

fn begin_save_load(world: &mut World) {
    let request_id = world
        .get_resource_mut::<LoadTracker>()
        .and_then(|mut t| t.take_pending());
    let Some(loaded) = world.get_resource_mut::<PendingLoad>().and_then(|mut p| p.0.take()) else {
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
        return;
    };
    set_screen_next(world, LoadScreenKind::Town);
    let name = loaded.name.clone();
    let cosave_path = crate::save::savegame::save_path(&name);
    insert_active_load(
        world,
        ActiveLoadPhase::GameLoad(GameLoadState {
            request_id,
            name,
            cosave_path,
            step: SaveStep::WaitForScreen {
                rendered_frames: 0,
                loaded: Some(loaded),
            },
        }),
    );
}

fn begin_new_game_load(world: &mut World) {
    set_screen_next(world, LoadScreenKind::Town);
    insert_active_load(
        world,
        ActiveLoadPhase::NewGame(NewGameStep::WaitForScreen { rendered_frames: 0 }),
    );
}

fn step_active_load(world: &mut World, sync: bool) {
    let Some(mut active) = world.remove_resource::<ActiveLoad>() else {
        return;
    };
    // If an interrupting mode (e.g. a request taken during `LoadPhase::NewSave`) moved the controller out of
    // `GameMode::Loading` between frames, abort cleanly and release `LoadGate`.
    if !sync
        && world
            .get_resource::<GameModeController>()
            .is_some_and(|controller| controller.mode() != GameMode::Loading)
    {
        if let ActiveLoadPhase::GameLoad(state) = &active.phase {
            LoadTracker::finish_in(world, state.request_id, LoadOutcome::Interrupted);
        }
        if let Some(mut interface) = world.get_resource_mut::<Interface>() {
            interface.loading.interruptible = false;
        }
        loading::finish_active_load(active, world);
        return;
    }
    let outcome = match &mut active.phase {
        ActiveLoadPhase::AreaTransition(state) => step_area_transition(world, state, sync),
        ActiveLoadPhase::GameLoad(state) => step_game_load(world, state, sync),
        ActiveLoadPhase::NewGame(step) => step_new_game(world, step, sync),
    };
    match outcome {
        StepOutcome::Continue => world.insert_resource(active),
        StepOutcome::Finished => loading::finish_active_load(active, world),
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

fn spawn_area_background_prep(world: &World, tag: &str) -> Task<Result<PreparedAreaLoad, String>> {
    let install = world.resource::<Install>().0.clone();
    let tag = tag.to_owned();
    let collision_enabled = !crate::settings::Settings::in_world(world).no_ground;
    ComputeTaskPool::get_or_init(Default::default).spawn(async move {
        let area = crate::world::area::Area::read(&install, &tag)?;
        let grade = area
            .area_id
            .and_then(|id| crate::render::grade::of_area(&install, id).ok());
        let level_lower = area.layout.to_ascii_lowercase();
        let walk_grid = Some(crate::movement::walk::grid_overlay::prepare_grid(
            &install,
            &level_lower,
            collision_enabled,
        ));
        Ok(PreparedAreaLoad {
            area,
            grade,
            walk_grid,
            expects_grid: false,
        })
    })
}

fn step_area_transition(world: &mut World, state: &mut AreaTransitionState, sync: bool) -> StepOutcome {
    match &mut state.step {
        AreaStep::WaitForScreen { rendered_frames } => {
            if !wait_for_screen(world, rendered_frames, sync) {
                return StepOutcome::Continue;
            }
            let task = spawn_area_background_prep(world, &state.tag);
            state.step = AreaStep::BackgroundPrep { task };
            StepOutcome::Continue
        }
        AreaStep::BackgroundPrep { task } => {
            if !sync && !task.is_finished() {
                return StepOutcome::Continue;
            }
            let prepared = match block_on(task) {
                Ok(prepared) => prepared,
                Err(e) => {
                    // The area's file does not open: the load fails (`FailLoad` 0x006C5A60 with 0x12, the swap's and
                    // the light loading's failure), to the front end with its box.
                    let failure = world
                        .run_system_cached(loading::fail_area_load)
                        .expect("area load failure can be recorded");
                    warn!("area transition to {}: {e}: {:?}", state.tag, failure.reason);
                    return StepOutcome::Finished;
                }
            };
            // Run the ECS teardown and rebuild atomically in one tick once off-thread prep finishes so no `Update`
            // frame ever observes a half-built world (e.g. despawned `Player` with stale camera/rooms/ground).
            let Some(walk_grid) = area_teardown_and_level(world, state, prepared) else {
                return StepOutcome::Finished;
            };
            install_walk_grid_phase(world, walk_grid, "area transition");
            if let Err(e) = world.run_system_cached(crate::world::level::area_contents::spawn_area) {
                warn!("area transition: area: {e}");
            }
            area_spawn_hero_and_finish(world, state);
            StepOutcome::Finished
        }
    }
}

fn step_game_load(world: &mut World, state: &mut GameLoadState, sync: bool) -> StepOutcome {
    let fail = |world: &mut World, request_id: Option<u64>, name: &str, code: i32, msg: String| {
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
        StepOutcome::Finished
    };
    match &mut state.step {
        SaveStep::WaitForScreen {
            rendered_frames,
            loaded,
        } => {
            if !wait_for_screen(world, rendered_frames, sync) {
                return StepOutcome::Continue;
            }
            let Some(loaded) = loaded.take() else {
                return fail(
                    world,
                    state.request_id,
                    &state.name,
                    FAIL_BAD_SAVE,
                    "missing save state".into(),
                );
            };
            let task = spawn_save_background_prep(world, &loaded);
            state.step = SaveStep::BackgroundPrep {
                loaded: Some(loaded),
                task,
            };
            StepOutcome::Continue
        }
        SaveStep::BackgroundPrep { loaded, task } => {
            if !sync && !task.is_finished() {
                return StepOutcome::Continue;
            }
            let prepared = match block_on(task) {
                Ok(prepared) => prepared,
                Err(e) => {
                    return fail(world, state.request_id, &state.name, FAIL_LOAD_AREA, e);
                }
            };
            let Some(loaded) = loaded.take() else {
                return fail(
                    world,
                    state.request_id,
                    &state.name,
                    FAIL_BAD_SAVE,
                    "missing save state".into(),
                );
            };
            let expects_grid = prepared.expects_grid;
            // Run the ECS teardown and save rebuild atomically in one tick once off-thread prep finishes.
            if let Err(e) = teardown_and_level_from_save(world, loaded, prepared.area, prepared.grade) {
                return fail(world, state.request_id, &state.name, FAIL_LOAD_AREA, e);
            }
            world.insert_resource(PreparsedWalkGrid(prepared.walk_grid));
            let grid_result = world.run_system_cached(crate::movement::walk::grid_overlay::read_grid);
            world.remove_resource::<PreparsedWalkGrid>();
            if let Err(e) = grid_result {
                return fail(
                    world,
                    state.request_id,
                    &state.name,
                    FAIL_LOAD_AREA,
                    format!("walk grid: {e}"),
                );
            }
            if let Err(e) = world.run_system_cached(crate::world::level::spawn_area) {
                return fail(
                    world,
                    state.request_id,
                    &state.name,
                    FAIL_LOAD_AREA,
                    format!("area: {e}"),
                );
            }
            if expects_grid {
                let area_id = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
                let grid_installed = area_id.is_some_and(|id| {
                    world
                        .get_resource::<paragon_core::ai::pathfinding::area_grids::AreaGrids>()
                        .and_then(|grids| grids.get(id))
                        .is_some()
                });
                if !grid_installed {
                    return fail(
                        world,
                        state.request_id,
                        &state.name,
                        FAIL_LOAD_AREA,
                        "playable area walk grid failed to install".into(),
                    );
                }
            }
            if let Err(e) = finish_save_load(world, &state.name, state.cosave_path.as_deref()) {
                return fail(world, state.request_id, &state.name, FAIL_LOAD_AREA, e);
            }
            LoadTracker::finish_in(world, state.request_id, LoadOutcome::Loaded);
            StepOutcome::Finished
        }
    }
}

fn step_new_game(world: &mut World, step: &mut NewGameStep, sync: bool) -> StepOutcome {
    match step {
        NewGameStep::WaitForScreen { rendered_frames } => {
            if !wait_for_screen(world, rendered_frames, sync) {
                return StepOutcome::Continue;
            }
            *step = NewGameStep::ModuleAndPlayer;
            if !sync {
                // Run steps 1..0xC (`LoadPhase::NewSave`) immediately after screen wait, then yield one frame
                // before `LoadPhase::AreaList` so `interruptible` is observable across a frame boundary.
                if !new_game_module_and_player(world) {
                    return StepOutcome::Finished;
                }
                *step = NewGameStep::AreaListAndFinish;
            }
            StepOutcome::Continue
        }
        NewGameStep::ModuleAndPlayer => {
            if !new_game_module_and_player(world) {
                return StepOutcome::Finished;
            }
            *step = NewGameStep::AreaListAndFinish;
            StepOutcome::Continue
        }
        NewGameStep::AreaListAndFinish => {
            new_game_area_list_and_finish(world);
            StepOutcome::Finished
        }
    }
}

fn install_walk_grid_phase(world: &mut World, walk_grid: Option<PreparedWalkGrid>, operation: &str) {
    world.insert_resource(PreparsedWalkGrid(walk_grid));
    if let Err(e) = world.run_system_cached(crate::movement::walk::grid_overlay::read_grid) {
        warn!("{operation}: walk grid: {e}");
    }
    world.remove_resource::<PreparsedWalkGrid>();
}

/// Teardown and level spawn step of an area transition's atomic swap. Returns `None` if arrival acceptance failed.
fn area_teardown_and_level(
    world: &mut World,
    state: &AreaTransitionState,
    prepared: PreparedAreaLoad,
) -> Option<Option<PreparedWalkGrid>> {
    let _phase = paragon_assets::profile::phase("change_area (self)");
    let tag = state.tag.as_str();
    let waypoint = state.waypoint.as_str();
    let same_list = state.same_list;
    info!("area transition to {tag} at {waypoint}: level {}", prepared.area.layout);
    // A conversation's line cut let go now, its actors put back and unfrozen before the party is placed in the area
    // entered: let go a frame later, its release would put the party back at its places in the area left (#63:
    // Ostagar's gate to the Wilds, the gate guard's line).
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::loading::let_go_line) {
        warn!("area transition: the line's cut: {e}");
    }
    // The party is taken out of its area, which tells the area EVENT_TYPE_EXIT for the controlled creature
    // (0x0068B050): by the swap of another list's first step (0x006C8800 state 1, 0x006C8720), and within the list by
    // the arrival (0x006C8420 step 0xD, 0x006C73C0), whose add to the new area (slot 0xF8, CCObject::SetLocation
    // 0x00696F90) first takes each creature out of its old one (slot 0xFC, 0x006B6E60, 0x00697060), before the new
    // area's ENTER (CCArea::AddObject 0x0068BF90; spawn_area's). Delivered here, before the area is written and let go:
    // the camp's script clears the party-at-camp flag on it (#292).
    if let Err(e) = world.run_system_cached(crate::scripting::exit_area) {
        warn!("area transition: the controlled creature's exit: {e}");
    }
    // The swap's step 1 pauses the game once the party has left (`UpdateAreaListSwap` 0x006C8800, 0x006C8B15).
    if !same_list && !world.resource::<WorldClock>().paused() {
        rules::rules_mut(world).update_area_list_swap_begin();
    }
    // Within the list in memory nothing is written or let go (the light loading, state 5): the area left keeps its
    // objects and the rooms seen in it. A swap writes and lets go every area of the list (state 4's steps 3 to 5).
    let gone = paragon_core::world::transition::areas_to_let_go(rules::rules(world), tag);
    if !gone.is_empty() {
        crate::save::savegame::loading::leave_areas(world, &gone);
    }
    // The area is built in mode 9 (Loading), the mode in which a placed creature is not snapped to the ground
    // (0x006B5F76); the area's load steps end it (core's `World::update_loading_mode`). The kind's routine
    // (`UpdateAreaTransition` 0x006C7380): the arrival found above, `ReadArrivalPoint` (0x006C7080) sets the light
    // loading's kind or the list swap's.
    let failed = world
        .run_system_cached_with(loading::accept_arrival, (tag.is_empty(), Some(same_list)))
        .expect("arrival state can be updated");
    if let Some(failure) = failed {
        warn!("area transition to {tag}: the load failed: {:?}", failure.reason);
        return None;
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
    if let Err(e) = world.run_system_cached(crate::world::level::layout::spawn_level) {
        warn!("area transition: level: {e}");
    }
    Some(prepared.walk_grid)
}

/// Final step of an area transition's atomic swap: locate waypoint, spawn hero, place party, and show arrival.
fn area_spawn_hero_and_finish(world: &mut World, state: &AreaTransitionState) {
    let tag = state.tag.as_str();
    let waypoint = state.waypoint.as_str();
    let same_list = state.same_list;
    // The arrival waypoint, found by its tag in the module's tag index now that the area's objects are in it
    // (`GetWaypointIdByTag` 0x005FF890). An empty tag, or one no waypoint has: the point is the origin, facing +y
    // (0x006C7080, 0x006C7288 .. 0x006C7320: the request's tag empty or GetWayPointById null; DAOLib
    // dev/LOAD_EVENTS.md, "An arrival at an empty or unknown waypoint"; #72). The party is then placed about it as
    // about a waypoint (0x006C73C0).
    let found = paragon_core::world::transition::find_waypoint(rules::rules(world), waypoint)
        .map(|(at, turn)| (at.glam(), turn.glam()));
    if found.is_none() {
        warn!("area transition to {tag}: no waypoint {waypoint:?}; arriving at the origin, as the engine does");
    }
    let start = found.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
    world.insert_resource(StartAt(Some(start.0.truncate()), Some(start.1)));
    if !crate::settings::Settings::in_world(world).no_character
        && let Err(e) = world.run_system_cached(crate::world::level::hero::spawn_character)
    {
        warn!("area transition: character: {e}");
    }
    // The hero where the transition put it: a teleport a script or a cutscene's end told of it (World::is_placed)
    // belongs to the area left, and is let go.
    let hero_pose = world
        .run_system_cached(arrival_hero_pose)
        .expect("arrival hero can be read");
    // The party's other members come along, placed by `paragon_core::world::transition::place_party` (the engine's
    // arrival formation, PlaceParty 0x006C73C0); the nearest safe place about each slot is found here, on the walk grid
    // and the ground.
    let install = Install::of(world);
    let data = InstallData::of(install.as_deref());
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    let ground = crate::movement::ground::Ground::walk_of(world).cloned();
    let (at, turn) = start;
    let arrival = Arrival {
        at: at.core(),
        right: (turn * Vec3::X).core(),
        ahead: (turn * Vec3::Y).core(),
        facing: turn.to_euler(EulerRot::ZYX).0.to_degrees(),
    };
    // Placement transfers creatures between area indexes and updates their activation, effects and AI levels.
    let rules = rules::rules_mut(world);
    if let Some(at) = hero_pose {
        paragon_core::world::transition::put_hero(
            rules,
            at.translation.core(),
            at.rotation.to_euler(EulerRot::ZYX).0.to_degrees(),
        );
    }
    let played = paragon_core::world::transition::place_party(rules, arrival, |rules, member, spot| {
        let grid = crate::movement::walk::shown_grid_in(rules.ecs())?;
        // `GetSafeLocation` about the slot as the arrival asks it (`GameModeLoading`, PlaceParty 0x006C73C0):
        // within 20 m, the member's movement path (IsLocationSafe's radius and ray, its own controller passing),
        // reachable 1, snap 1, no creature check, a least radius of 0; over the area's scene.
        let probe = paragon_core::world::placement::safe_probe(rules, tables, member, false);
        let ask = paragon_core::ai::pathfinding::placement::SafeLocationAsk {
            min_radius: 0.0,
            max_radius: paragon_core::ai::pathfinding::placement::ARRIVAL_REACH,
            reachable: true,
            snap: true,
        };
        let scene = crate::movement::walkgrid::SceneOf(ground.as_ref());
        match grid.get_safe_location(Some(&scene), spot, ask, &probe) {
            paragon_core::world::placement::SafeSearch::Found(found) => Some(found),
            paragon_core::world::placement::SafeSearch::Stopped(_)
            | paragon_core::world::placement::SafeSearch::Nothing => None,
        }
    });
    // `UpdateLightLoading` sets the loading mode's LOD gate right after `PlaceParty` (0x006C8650); the swap's steps
    // 0xD and 0xE set none and unpause the game (`UpdateAreaListSwap` 0x006C8800).
    if !same_list {
        // Training can refuse the unpause and send the popup refresh through the rules.
        rules.update_area_list_swap_end();
    }
    world
        .run_system_cached_with(show_arrival, (start, same_list, played))
        .expect("arrival presentation can run");
    if paragon_assets::profile::enabled() {
        info!(
            "area transition took {:.2} s\n{}",
            state.started.elapsed().as_secs_f32(),
            paragon_assets::profile::take_report()
        );
        if let Some(stats) = world.get_resource::<crate::world::level::pictures::PictureStats>() {
            crate::world::level::pictures::report_pictures(stats, "after the transition");
        }
    }
}

fn arrival_hero_pose(heroes: Query<&Transform, With<Player>>) -> Option<Transform> {
    heroes.iter().next().copied()
}

/// Let the level go before querying for hero drawings that survived outside its root.
pub(crate) fn despawn_level(world: &mut World) {
    world
        .run_system_cached(despawn_entities::<With<LevelRoot>>)
        .expect("level roots can be despawned");
    world
        .run_system_cached(despawn_entities::<With<Player>>)
        .expect("remaining hero drawings can be despawned");
    world
        .run_system_cached(despawn_entities::<With<crate::movement::walk::grid_overlay::Overlay>>)
        .expect("walk grid overlays can be despawned");
    let orphaned_effects: Vec<Entity> = {
        let mut query = world.query::<(Entity, &crate::render::vfx::playing::VisualEffect)>();
        query
            .iter(world)
            .filter_map(|(entity, effect)| world.get_entity(effect.root).is_err().then_some(entity))
            .collect()
    };
    for entity in orphaned_effects {
        if let Ok(entity_mut) = world.get_entity_mut(entity) {
            entity_mut.despawn();
        }
    }
    if let Some(mut look) = world.get_resource_mut::<crate::world::rooms::RoomLook>() {
        look.clear();
    }
    if let Some(mut vis) = world.get_resource_mut::<crate::world::rooms::RoomVisibility>() {
        *vis = crate::world::rooms::RoomVisibility::default();
    }
    if let Some(mut party) = world.get_resource_mut::<crate::world::rooms::RoomParty>() {
        *party = crate::world::rooms::RoomParty::default();
    }
    if let Some(mut orders) = world.get_resource_mut::<paragon_core::app::host_orders::HostOrders>() {
        orders.clear_hero_placement();
    }
    if let Some(mut library) = world.get_resource_mut::<crate::render::vfx::EffectLibrary>() {
        library.clear_area_assets();
    }
    if let Some(mut cache) = world.get_resource_mut::<crate::creature::anim::ClipCache>() {
        cache.clear();
    }
    if world.contains_resource::<crate::audio::creature_sound::ClipNames>() {
        world.resource_scope(|world, mut names: Mut<crate::audio::creature_sound::ClipNames>| {
            if let Some(assets) = world.get_resource::<Assets<AnimationClip>>() {
                names.retain_live(assets);
            }
        });
    }
}

pub(crate) fn despawn_entities<F: QueryFilter + 'static>(entities: Query<Entity, F>, mut commands: Commands) {
    for entity in &entities {
        commands.entity(entity).try_despawn();
    }
}

/// Hand the party's pause row to the drawings and put the free camera behind the arrival.
/// The explore camera covers it from the next frame.
fn show_arrival(
    In(((at, turn), light_load, played)): In<((Vec3, Quat), bool, Vec<u32>)>,
    mut interface: ResMut<Interface>,
    mut rows: Option<MessageWriter<crate::scripting::performer::play_rows::PlayRow>>,
    mut cameras: Query<(&mut Transform, Option<&mut FreeCameraState>), With<crate::render::render_path::PathCamera>>,
) {
    if light_load && !interface.loading_lod {
        interface.loading_lod = true;
    }
    // `CCCreature::Play(1, 1.0, 0x00AFF63C, 1)`, PlaceParty 0x006C7511.
    if !played.is_empty()
        && let Some(rows) = rows.as_mut()
    {
        rows.write_batch(
            played
                .into_iter()
                .map(|object| crate::scripting::performer::play_rows::PlayRow { object, row: 1 }),
        );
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
mod tests {
    use super::*;

    #[test]
    fn level_teardown_removes_hero_drawings_before_the_next_scene_is_built() {
        let mut world = World::new();
        let root = world.spawn(LevelRoot).id();
        let attached_hero = world.spawn((Player, ChildOf(root))).id();
        let detached_hero = world.spawn(Player).id();
        let overlay = world.spawn(crate::movement::walk::grid_overlay::Overlay).id();
        let vfx_root = world.spawn(ChildOf(root)).id();
        let orphaned_vfx = world
            .spawn(crate::render::vfx::playing::VisualEffect::bare(
                [None, None, None, None],
                vfx_root,
            ))
            .id();
        let retained = world.spawn_empty().id();
        let live_vfx = world
            .spawn(crate::render::vfx::playing::VisualEffect::bare(
                [None, None, None, None],
                retained,
            ))
            .id();

        despawn_level(&mut world);

        assert!(world.get_entity(root).is_err());
        assert!(world.get_entity(attached_hero).is_err());
        assert!(world.get_entity(detached_hero).is_err());
        assert!(world.get_entity(overlay).is_err());
        assert!(world.get_entity(orphaned_vfx).is_err());
        assert!(world.get_entity(live_vfx).is_ok());
        assert!(world.get_entity(retained).is_ok());
    }

    #[test]
    fn despawn_level_resets_room_visibility_and_clears_pending_hero_placement() {
        let mut world = World::new();
        world.insert_resource(crate::world::rooms::RoomVisibility(
            paragon_core::world::rooms::RoomVisibility {
                engaged: true,
                level: "lak307d".into(),
                ..Default::default()
            },
        ));
        world.init_resource::<crate::world::rooms::RoomParty>();
        let mut orders = paragon_core::app::host_orders::HostOrders::default();
        orders.place_hero(paragon_core::math::Vec3::new(255.0, 282.0, 42.0));
        world.insert_resource(orders);

        despawn_level(&mut world);

        let vis = world.resource::<crate::world::rooms::RoomVisibility>();
        assert!(!vis.engaged);
        assert!(vis.level.is_empty());

        let mut rules = paragon_core::world::World::default();
        let hero = rules.hero();
        let arrived = paragon_core::math::Vec3::new(129.0, 165.0, 26.0);
        rules.place_mut(hero).unwrap().position = arrived;
        world
            .resource_mut::<paragon_core::app::host_orders::HostOrders>()
            .apply(&mut rules);
        assert_eq!(
            rules.place(hero).unwrap().position,
            arrived,
            "despawn_level must clear any stale HostOrders::place_hero"
        );
    }

    fn minimal_loading_app(with_load_screen: bool) -> App {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .add_plugins((
                bevy::state::app::StatesPlugin,
                crate::frame::FrameOrderPlugin,
                TransitionPlugin,
            ))
            .init_state::<GameMode>();
        if with_load_screen {
            app.add_plugins(crate::ui::loadscreen::LoadScreenPlugin);
        }
        let mut rules_world = paragon_core::world::World::default();
        rules_world
            .game_mode_controller_mut()
            .set_mode_for_test(GameMode::Explore);
        rules::rules_into(app.world_mut(), rules_world);
        app.insert_resource(AreaToShow(None));
        app
    }

    fn enter_loading(app: &mut App) {
        let rules_world = rules::rules_mut(app.world_mut());
        let switch = rules_world
            .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost)
            .expect("mode switches into Loading");
        assert_eq!(switch.entered, GameMode::Loading);
        paragon_core::game_modes::game_mode_controller::publish_switch(app.world_mut(), switch);
    }

    /// Before any heavy load phase begins, `LoadScreen.next` is chosen (`Kind::Light` for same-list,
    /// `Kind::Town` for list swap), `LoadScreen.up` becomes true on frame 0, and `ActiveLoad` yields
    /// `SCREEN_WAIT_FRAMES` rendered frames before starting `BackgroundPrep` / heavy phases.
    #[test]
    fn load_screen_kind_is_chosen_and_rendered_before_heavy_phases_start() {
        for (same_list, expected_kind) in [(true, LoadScreenKind::Light), (false, LoadScreenKind::Town)] {
            let mut app = minimal_loading_app(true);
            app.world_mut().resource_mut::<ModuleLists>().current_list = Some("list_a".into());
            app.world_mut()
                .resource_mut::<AreaListIndex>()
                .0
                .insert("target_area".into(), if same_list { "list_a" } else { "list_b" }.into());
            rules::rules_mut(app.world_mut()).ask_area_transition("target_area", "wp_start", 0);
            enter_loading(&mut app);

            // Frame 0: `prepare_load_screen` sets `screen.next`, `LoadScreenPlugin` puts the screen up with
            // the right kind, and `run_world_load` yields in `WaitForScreen` (rendered_frames = 1).
            app.update();
            let screen = app.world().resource::<LoadScreen>();
            assert!(screen.up, "screen must be up on the first loading frame");
            assert_eq!(screen.kind, expected_kind, "same_list={same_list}");
            let active = app.world().resource::<ActiveLoad>();
            assert_eq!(
                active.stage(),
                LoadStage::WaitForScreen,
                "frame 0 must yield for screen rendering"
            );

            // Frame 1: second rendered frame of the loading screen, still waiting before heavy work.
            app.update();
            assert_eq!(
                app.world().resource::<ActiveLoad>().stage(),
                LoadStage::WaitForScreen,
                "frame 1 must yield the second screen frame"
            );
            assert!(
                app.world().resource::<Interface>().loading.active,
                "loading mode stays active while waiting for screen"
            );
        }
    }

    /// Headless apps without `LoadScreenPlugin` must not stall in `WaitForScreen`.
    #[test]
    fn headless_without_load_screen_skips_screen_wait() {
        let mut app = minimal_loading_app(false);
        let area = rules::rules_mut(app.world_mut()).add(
            paragon_core::world::state::object::ObjectType::Area,
            "char_stage",
            "char_stage",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        app.world_mut().resource_mut::<crate::world::level::ShownArea>().0 = Some(area);
        rules::rules_mut(app.world_mut()).ask_new_game();
        enter_loading(&mut app);

        // Without `LoadScreen`, frame 0 skips `WaitForScreen` and advances straight through `NewSave`
        // to `AreaListAndFinish` without stalling.
        app.update();
        assert_eq!(
            app.world().resource::<ActiveLoad>().stage(),
            LoadStage::NewGameAreaListAndFinish
        );
        assert!(
            app.world().resource::<Interface>().loading.is_interruptible(),
            "NewSave sets interruptible for a plain new game (#463)"
        );

        // Frame 1 runs `AreaListAndFinish`, clearing interruptible and finishing `ActiveLoad`.
        app.update();
        assert!(!app.world().contains_resource::<ActiveLoad>());
        assert!(!app.world().resource::<Interface>().loading.is_interruptible());
        assert_eq!(
            app.world().resource::<Interface>().loading_kind,
            LoadKind::AreaLoadSteps as i32
        );
    }

    /// While `ActiveLoad` is in progress (even if `loading_kind` is already `AreaLoadSteps` with an
    /// empty event queue), `update_loading_mode` must NOT exit `GameMode::Loading` early.
    #[test]
    fn active_load_blocks_update_loading_mode_from_ending_early() {
        let mut world = World::new();
        let mut rules_world = paragon_core::world::World::default();
        rules_world.ask_new_game();
        rules_world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        rules_world.begin_area_load_steps();
        rules_world.move_into(&mut world);
        world
            .resource_mut::<paragon_core::world::resources::EventQueue>()
            .0
            .clear();

        insert_active_load(
            &mut world,
            ActiveLoadPhase::AreaTransition(AreaTransitionState {
                tag: "next_area".into(),
                waypoint: "wp".into(),
                same_list: true,
                started: Instant::now(),
                step: AreaStep::WaitForScreen { rendered_frames: 0 },
            }),
        );

        world.run_system_cached(update_loading_mode).unwrap();
        let ui = world.resource::<Interface>();
        assert!(ui.loading.active, "ActiveLoad keeps loading active");
        assert_eq!(ui.loading_kind, LoadKind::AreaLoadSteps as i32);

        // Once ActiveLoad finishes and is removed, update_loading_mode ends the load normally.
        let active = world.remove_resource::<ActiveLoad>().unwrap();
        loading::finish_active_load(active, &mut world);
        world.run_system_cached(update_loading_mode).unwrap();
        let ui = world.resource::<Interface>();
        assert!(ui.loading.is_finished());
        assert_eq!(ui.loading_kind, paragon_core::gui::mode_effects::LOAD_KIND_NO_ARRIVAL);
    }

    /// `BackgroundPrep` polling does not block the main thread while incomplete, and cleanly fails to
    /// `Pregame` while releasing `ActiveLoad` when background prep returns an error.
    #[test]
    fn background_prep_polls_non_blockingly_and_cleans_up_on_error() {
        let mut world = World::new();
        let mut rules_world = paragon_core::world::World::default();
        rules_world.ask_area_transition("missing_area", "wp", 0);
        rules_world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        rules_world.move_into(&mut world);
        let level = world.spawn(LevelRoot).id();

        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let task = ComputeTaskPool::get_or_init(Default::default).spawn(async move {
            let _ = rx.recv();
            Err::<PreparedAreaLoad, String>("missing .are fixture".into())
        });
        insert_active_load(
            &mut world,
            ActiveLoadPhase::AreaTransition(AreaTransitionState {
                tag: "missing_area".into(),
                waypoint: "wp".into(),
                same_list: false,
                started: Instant::now(),
                step: AreaStep::BackgroundPrep { task },
            }),
        );

        // While the task is blocked on `rx`, stepping must return immediately without blocking.
        let t0 = Instant::now();
        step_active_load(&mut world, false);
        assert!(
            t0.elapsed() < std::time::Duration::from_millis(200),
            "BackgroundPrep polling must not block the main thread"
        );
        assert_eq!(
            world.resource::<ActiveLoad>().stage(),
            LoadStage::BackgroundPrep,
            "still polling while incomplete"
        );
        assert!(world.resource::<Interface>().loading.active);

        // Release the background task and wait briefly for worker completion.
        tx.send(()).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        while world.contains_resource::<ActiveLoad>() && Instant::now() < deadline {
            step_active_load(&mut world, false);
            if world.contains_resource::<ActiveLoad>() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }

        assert!(
            !world.contains_resource::<ActiveLoad>(),
            "ActiveLoad must be removed on BackgroundPrep failure"
        );
        assert!(
            world.get_entity(level).is_ok(),
            "old level stays standing on prep failure"
        );
        let ui = world.resource::<Interface>();
        assert!(ui.loading.is_finished());
        assert_eq!(ui.loading_kind, 0);
        assert_eq!(ui.loading_error, FAIL_LOAD_AREA);
        assert_eq!(
            world.resource::<GameModeController>().requests().back().map(|r| r.mode),
            Some(GameMode::Pregame),
            "failure queues Pregame"
        );
    }

    /// `PARAGON_LOAD_SYNC` (`Settings::load_sync = true`) runs a load synchronously in one tick even
    /// when `LoadScreen` is present and not yet up.
    #[test]
    fn load_sync_runs_new_game_to_completion_in_one_tick() {
        let mut app = minimal_loading_app(false);
        app.world_mut().init_resource::<LoadScreen>();
        app.world_mut().insert_resource(crate::settings::Settings {
            load_sync: true,
            ..Default::default()
        });
        let area = rules::rules_mut(app.world_mut()).add(
            paragon_core::world::state::object::ObjectType::Area,
            "char_stage",
            "char_stage",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        app.world_mut().resource_mut::<crate::world::level::ShownArea>().0 = Some(area);
        rules::rules_mut(app.world_mut()).ask_new_game();
        enter_loading(&mut app);

        app.update();
        assert!(!app.world().contains_resource::<ActiveLoad>());
        assert!(!app.world().resource::<Interface>().loading.is_interruptible());
        assert_eq!(
            app.world().resource::<Interface>().loading_kind,
            LoadKind::AreaLoadSteps as i32
        );
    }

    /// During a plain new game's `LoadPhase::NewSave` yielded frame, if a stacked mode request interrupts
    /// `GameMode::Loading`, `step_active_load` cleanly aborts `ActiveLoad` and clears `interruptible`.
    #[test]
    fn new_game_interrupted_during_new_save_cleans_up_active_load() {
        let mut app = minimal_loading_app(false);
        let area = rules::rules_mut(app.world_mut()).add(
            paragon_core::world::state::object::ObjectType::Area,
            "char_stage",
            "char_stage",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        app.world_mut().resource_mut::<crate::world::level::ShownArea>().0 = Some(area);
        rules::rules_mut(app.world_mut()).ask_new_game();
        enter_loading(&mut app);

        // Frame 0: enters `NewSave` (`interruptible = true`) and yields before `AreaList`.
        app.update();
        assert!(app.world().resource::<Interface>().loading.is_interruptible());
        assert_eq!(
            app.world().resource::<ActiveLoad>().stage(),
            LoadStage::NewGameAreaListAndFinish
        );

        // A stacked Movie request filed during `NewSave` interrupts `GameMode::Loading`.
        {
            let rules_world = rules::rules_mut(app.world_mut());
            rules_world.set_game_mode(GameMode::Movie, false);
            let switch = rules_world
                .update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost)
                .expect("interruptible NewSave yields to stacked Movie");
            assert_eq!(switch.entered, GameMode::Movie);
            paragon_core::game_modes::game_mode_controller::publish_switch(app.world_mut(), switch);
        }

        // Next tick sees mode != Loading, cleans up ActiveLoad and clears interruptible.
        app.update();
        assert!(!app.world().contains_resource::<ActiveLoad>());
        assert!(!app.world().resource::<Interface>().loading.is_interruptible());
    }

    /// Under `--features remote`, `LoadGate` stays open for the entire lifetime of `ActiveLoad` (answering
    /// `paragon/status` with `loading: true` and holding other requests) and closes cleanly on completion
    /// or failure, returning held requests to the mailbox.
    #[cfg(feature = "remote")]
    #[test]
    fn load_gate_stays_open_across_phases_and_closes_on_finish_or_error() {
        let mut app = App::new();
        app.add_plugins(bevy::remote::RemotePlugin::default());
        app.world_mut().run_schedule(PreStartup);
        let world = app.world_mut();
        let mut rules_world = paragon_core::world::World::default();
        rules_world.ask_area_transition("missing_area", "wp", 0);
        rules_world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        rules_world.move_into(world);
        world.init_resource::<Time<Virtual>>();
        world.insert_resource(AreaToShow(None));
        world.init_resource::<crate::conversation::dialogue::open_conversation::Dialogue>();
        world.init_resource::<crate::conversation::cutscene::Cutscenes>();

        let sender = (**world.resource::<bevy::remote::BrpSender>()).clone();
        let receiver = (**world.resource::<bevy::remote::BrpReceiver>()).clone();

        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let task = ComputeTaskPool::get_or_init(Default::default).spawn(async move {
            let _ = rx.recv();
            Err::<PreparedAreaLoad, String>("boom".into())
        });
        insert_active_load(
            world,
            ActiveLoadPhase::AreaTransition(AreaTransitionState {
                tag: "missing_area".into(),
                waypoint: "wp".into(),
                same_list: false,
                started: Instant::now(),
                step: AreaStep::BackgroundPrep { task },
            }),
        );
        assert!(
            world.resource::<ActiveLoad>().has_gate(),
            "LoadGate opens when remote mailbox is present"
        );

        // Send a status request and a non-status request while `ActiveLoad` is polling.
        let (status_tx, status_rx) = async_channel::bounded(1);
        sender
            .try_send(bevy::remote::BrpMessage {
                method: "paragon/status".into(),
                params: None,
                sender: status_tx,
            })
            .unwrap();
        let (other_tx, _other_rx) = async_channel::bounded(1);
        sender
            .try_send(bevy::remote::BrpMessage {
                method: "paragon/custom".into(),
                params: None,
                sender: other_tx,
            })
            .unwrap();

        // Status is answered immediately by the open LoadGate thread with `loading: true`.
        let status = block_on(status_rx.recv()).unwrap().unwrap();
        assert_eq!(status["loading"], serde_json::json!(true));

        // Step once while still incomplete: LoadGate stays open.
        step_active_load(world, false);
        assert!(world.resource::<ActiveLoad>().has_gate());

        // Finish with error: ActiveLoad closes LoadGate and returns the held request to the mailbox.
        tx.send(()).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        while world.contains_resource::<ActiveLoad>() && Instant::now() < deadline {
            step_active_load(world, false);
            if world.contains_resource::<ActiveLoad>() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        assert!(!world.contains_resource::<ActiveLoad>());
        let returned = receiver.try_recv().expect("held request returned when LoadGate closes");
        assert_eq!(returned.method, "paragon/custom");
    }
}
