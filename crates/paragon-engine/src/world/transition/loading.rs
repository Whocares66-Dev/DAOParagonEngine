use crate::movement::walk::grid_overlay::PreparedWalkGrid;
use crate::save::savegame::LoadedGame;
use crate::ui::loadscreen::{Kind as LoadScreenKind, LoadScreen};
use crate::world::area::Area;
use crate::world::level::AreaToShow;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::tasks::Task;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::game_modes::game_mode_loading::GameModeLoading;
use paragon_core::gui::mode_effects::{FAIL_LOAD_AREA, LOAD_KIND_NO_ARRIVAL, LoadFailure, LoadKind};
use paragon_core::gui::{GameMode, Interface, ModeData, PregameData};
use paragon_core::save::marks::SaveMarks;
use paragon_core::world::area::{AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, SAVED_LOAD_STEP};
use paragon_core::world::area_list::ModuleLists;
use paragon_core::world::resources::{AreaListIndex, EventQueue};
use std::path::PathBuf;
use std::time::Instant;

/// Rendered frames to yield once [`LoadScreen::up`] is true so Bevy + Ruffle draw and start animating
/// the loading screen before any heavy teardown or asset loading begins.
pub(crate) const SCREEN_WAIT_FRAMES: u8 = 2;

/// Pure CPU/IO results computed on the task pool during `BackgroundPrep`.
pub(crate) struct PreparedAreaLoad {
    pub(crate) area: Area,
    pub(crate) grade: Option<crate::render::grade::AreaGrade>,
    pub(crate) walk_grid: Option<PreparedWalkGrid>,
}

/// High-level stage of an in-progress multi-frame world load.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoadStage {
    WaitForScreen,
    BackgroundPrep,
    WalkGrid,
    SpawnArea,
    SpawnHeroAndFinish,
    NewGameModuleAndPlayer,
    NewGameAreaListAndFinish,
}

pub(super) enum AreaStep {
    WaitForScreen {
        rendered_frames: u8,
    },
    BackgroundPrep {
        task: Task<Result<PreparedAreaLoad, String>>,
    },
    WalkGrid {
        walk_grid: Option<Box<PreparedWalkGrid>>,
    },
    SpawnArea,
    SpawnHeroAndFinish,
}

pub(super) struct AreaTransitionState {
    pub(super) tag: String,
    pub(super) waypoint: String,
    pub(super) same_list: bool,
    pub(super) started: Instant,
    pub(super) step: AreaStep,
}

pub(super) enum SaveStep {
    WaitForScreen {
        rendered_frames: u8,
        loaded: Option<LoadedGame>,
    },
    BackgroundPrep {
        loaded: Option<LoadedGame>,
        task: Task<Result<PreparedAreaLoad, String>>,
    },
    WalkGrid {
        walk_grid: Option<Box<PreparedWalkGrid>>,
    },
    SpawnArea,
    SpawnHeroAndFinish,
}

pub(super) struct GameLoadState {
    pub(super) name: String,
    pub(super) cosave_path: Option<PathBuf>,
    pub(super) step: SaveStep,
}

pub(super) enum NewGameStep {
    WaitForScreen { rendered_frames: u8 },
    ModuleAndPlayer,
    AreaListAndFinish,
}

pub(super) enum ActiveLoadPhase {
    AreaTransition(AreaTransitionState),
    GameLoad(GameLoadState),
    NewGame(NewGameStep),
}

/// Multi-frame phased world load state machine.
///
/// While this resource exists in the ECS world:
/// - `update_loading_mode` will not leave `GameMode::Loading` early;
/// - `world_frame` skips world updates and script event draining (while still taking stacked requests when
///   `Interface::loading.interruptible` is set during `LoadPhase::NewSave`);
/// - remote `LoadGate` remains open until final completion, error, or interruption.
#[derive(Resource)]
pub(crate) struct ActiveLoad {
    pub(super) phase: ActiveLoadPhase,
    #[cfg(feature = "remote")]
    pub(super) gate: Option<crate::remote::status::LoadGate>,
}

impl ActiveLoad {
    #[cfg(test)]
    pub(crate) fn stage(&self) -> LoadStage {
        match &self.phase {
            ActiveLoadPhase::AreaTransition(state) => match &state.step {
                AreaStep::WaitForScreen { .. } => LoadStage::WaitForScreen,
                AreaStep::BackgroundPrep { .. } => LoadStage::BackgroundPrep,
                AreaStep::WalkGrid { .. } => LoadStage::WalkGrid,
                AreaStep::SpawnArea => LoadStage::SpawnArea,
                AreaStep::SpawnHeroAndFinish => LoadStage::SpawnHeroAndFinish,
            },
            ActiveLoadPhase::GameLoad(state) => match &state.step {
                SaveStep::WaitForScreen { .. } => LoadStage::WaitForScreen,
                SaveStep::BackgroundPrep { .. } => LoadStage::BackgroundPrep,
                SaveStep::WalkGrid { .. } => LoadStage::WalkGrid,
                SaveStep::SpawnArea => LoadStage::SpawnArea,
                SaveStep::SpawnHeroAndFinish => LoadStage::SpawnHeroAndFinish,
            },
            ActiveLoadPhase::NewGame(step) => match step {
                NewGameStep::WaitForScreen { .. } => LoadStage::WaitForScreen,
                NewGameStep::ModuleAndPlayer => LoadStage::NewGameModuleAndPlayer,
                NewGameStep::AreaListAndFinish => LoadStage::NewGameAreaListAndFinish,
            },
        }
    }

    #[cfg(test)]
    #[cfg(feature = "remote")]
    pub(crate) fn has_gate(&self) -> bool {
        self.gate.is_some()
    }
}

#[cfg(feature = "remote")]
pub(super) fn finish_active_load(active: ActiveLoad, world: &mut World) {
    if let Some(gate) = active.gate {
        gate.close(world);
    }
}

#[cfg(not(feature = "remote"))]
pub(super) fn finish_active_load(_active: ActiveLoad, _world: &mut World) {}

/// Read-only state consulted when choosing [`LoadScreen::next`] ahead of [`crate::ui::loadscreen::LoadScreenUpdate`].
#[derive(SystemParam)]
pub(super) struct ScreenPrep<'w> {
    active: Option<Res<'w, ActiveLoad>>,
    controller: Option<Res<'w, GameModeController>>,
    interface: Option<Res<'w, Interface>>,
    loading_mode: Option<Res<'w, GameModeLoading>>,
    area_to_show: Option<Res<'w, AreaToShow>>,
    module_lists: Option<Res<'w, ModuleLists>>,
    area_list_index: Option<Res<'w, AreaListIndex>>,
}

/// Choose [`LoadScreen::next`] before [`crate::ui::loadscreen::LoadScreenUpdate`] on the frame
/// `GameMode::Loading` activates, so the first rendered frame already displays the right loading screen
/// (`Kind::Light` vs `Kind::Town`, or `Kind::WorldMap` when overridden by `loadscreen::run`).
pub(super) fn prepare_load_screen(prep: ScreenPrep, screen: Option<ResMut<LoadScreen>>) {
    if prep.active.is_some() {
        return;
    }
    let (Some(controller), Some(interface), Some(mut screen)) = (prep.controller, prep.interface, screen) else {
        return;
    };
    if controller.mode() != GameMode::Loading || interface.loading.is_finished() {
        return;
    }
    let next = match LoadKind::from_i32(interface.loading_kind) {
        Some(LoadKind::AreaTransition) => {
            let tag = prep
                .loading_mode
                .as_deref()
                .and_then(GameModeLoading::arrival)
                .map_or("", |arrival| arrival.area.as_str());
            let current = prep
                .area_to_show
                .as_deref()
                .and_then(|area| area.0.as_ref())
                .map(|area| area.tag.as_str());
            if paragon_core::world::transition::is_current_area(current, tag) {
                return;
            }
            let current_list = prep
                .module_lists
                .as_deref()
                .and_then(|lists| lists.current_list.as_deref());
            let next_list = prep
                .area_list_index
                .as_deref()
                .and_then(|index| index.0.get(&tag.to_ascii_lowercase()))
                .map(String::as_str);
            if paragon_core::world::transition::same_list(current_list, next_list) {
                LoadScreenKind::Light
            } else {
                LoadScreenKind::Town
            }
        }
        Some(LoadKind::GameLoad | LoadKind::NewGame) => LoadScreenKind::Town,
        _ => return,
    };
    screen.reborrow().map_unchanged(|s| &mut s.next).set_if_neq(next);
    screen.request_show();
}

/// The final area load step runs after the frame's event drains have delivered the load events.
pub(crate) fn update_loading_mode(
    active: Option<Res<ActiveLoad>>,
    controller: Res<GameModeController>,
    mut interface: ResMut<Interface>,
    events: Res<EventQueue>,
) {
    if active.is_some()
        || controller.mode() != GameMode::Loading
        || interface.loading.is_finished()
        || interface.loading_kind != LoadKind::AreaLoadSteps as i32
        || events.0.iter().any(|(_, queued, ..)| {
            let event = &queued.event;
            event.plain.is_none()
                && (AREALOAD_PRELOADEXIT..=AREALOAD_POSTLOADEXIT + SAVED_LOAD_STEP).contains(&event.kind)
        })
    {
        return;
    }
    interface.loading_lod = true;
    finish_load(&mut interface, LOAD_KIND_NO_ARRIVAL);
}

pub(super) fn should_run_world_load(
    active: Option<Res<ActiveLoad>>,
    controller: Option<Res<GameModeController>>,
    interface: Option<Res<Interface>>,
) -> bool {
    if active.is_some() {
        return true;
    }
    let (Some(controller), Some(interface)) = (controller, interface) else {
        return false;
    };
    controller.mode() == GameMode::Loading
        && !interface.loading.is_finished()
        && matches!(
            LoadKind::from_i32(interface.loading_kind),
            Some(LoadKind::AreaTransition | LoadKind::GameLoad | LoadKind::NewGame)
        )
}

#[derive(SystemParam)]
pub(super) struct Loading<'w> {
    interface: ResMut<'w, Interface>,
    controller: ResMut<'w, GameModeController>,
}

impl Loading<'_> {
    fn fail_area_load(&mut self) -> LoadFailure {
        let failure = paragon_core::gui::mode_effects::fail_load(self.interface.loading_kind, FAIL_LOAD_AREA);
        self.interface.loading_error = FAIL_LOAD_AREA;
        finish_load(&mut self.interface, 0);
        self.controller.set_game_mode(
            GameMode::Pregame,
            false,
            Some(ModeData::Pregame(PregameData {
                popup: failure.popup(),
                ..default()
            })),
        );
        failure
    }
}

pub(super) fn fail_area_load(mut loading: Loading) -> LoadFailure {
    loading.fail_area_load()
}

/// Advance into light loading or the list swap. A missing arrival ends the load in the current area.
pub(super) fn accept_arrival(
    In((empty_tag, same_list)): In<(bool, Option<bool>)>,
    mut loading: Loading,
    mut marks: ResMut<SaveMarks>,
) -> Option<LoadFailure> {
    if loading.interface.loading_error != 0 {
        return None;
    }
    if empty_tag {
        return Some(loading.fail_area_load());
    }
    if let Some(same_list) = same_list {
        paragon_core::world::transition::begin_transition_load(&mut loading.interface, marks.reborrow(), same_list);
    } else {
        finish_load(&mut loading.interface, LOAD_KIND_NO_ARRIVAL);
    }
    None
}

fn finish_load(interface: &mut Interface, kind: i32) {
    interface.loading_kind = kind;
    interface.loading.active = false;
    interface.loading.interruptible = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::game_modes::game_mode_controller::NoHost;
    use paragon_core::scripting::events::{EventData, Queued};

    #[test]
    fn area_load_steps_wait_for_saved_load_events_and_ignore_plain_events() {
        let mut rules = paragon_core::world::World::default();
        rules.ask_new_game();
        rules.update_game_mode(&mut NoHost);
        rules.begin_area_load_steps();

        let mut world = World::new();
        rules.move_into(&mut world);
        let final_step = AREALOAD_POSTLOADEXIT + SAVED_LOAD_STEP;
        let mut queued = Queued {
            at: 0,
            event: EventData::new(final_step),
            script: None,
        };
        world.resource_mut::<EventQueue>().0.push((0, queued.clone(), 0, None));

        world.run_system_cached(update_loading_mode).unwrap();
        let interface = world.resource::<Interface>();
        assert_eq!(interface.loading_kind, LoadKind::AreaLoadSteps as i32);
        assert!(interface.loading.active);
        assert!(!interface.loading_lod);

        queued.event.plain = Some(final_step);
        world.resource_mut::<EventQueue>().0 = vec![(0, queued, 0, None)];
        world.run_system_cached(update_loading_mode).unwrap();
        let interface = world.resource::<Interface>();
        assert_eq!(interface.loading_kind, LOAD_KIND_NO_ARRIVAL);
        assert!(interface.loading.is_finished());
        assert!(interface.loading_lod);
    }
}
