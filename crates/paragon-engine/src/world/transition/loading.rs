use crate::movement::walk::grid_overlay::PreparedWalkGrid;
use crate::save::savegame::LoadedGame;
use crate::save::savegame::loading::PendingLoad;
use crate::ui::loadscreen::{Kind as LoadScreenKind, LoadScreen};
use crate::world::area::Area;
use crate::world::level::AreaToShow;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::tasks::Task;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::game_modes::game_mode_loading::GameModeLoading;
use paragon_core::gui::mode_effects::{LoadFailure, LoadKind};
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::area_list::ModuleLists;
use paragon_core::world::resources::AreaListIndex;
use std::path::PathBuf;
use std::time::Instant;

/// Rendered frames to yield once [`LoadScreen::up`] is true so Bevy + Ruffle draw and start animating
/// the loading screen before any heavy teardown or asset loading begins.
pub(super) const SCREEN_WAIT_FRAMES: u8 = 2;

/// Pure CPU/IO results computed on the task pool during `BackgroundPrep`.
pub(crate) struct PreparedAreaLoad {
    pub(crate) area: Area,
    pub(crate) grade: Option<crate::render::grade::AreaGrade>,
    pub(crate) walk_grid: PreparedWalkGrid,
    pub(crate) level_assets: Option<crate::world::level::layout::PreparsedLevel>,
    pub(crate) area_assets: Option<crate::world::level::area_contents::PreparsedAreaAssets>,
}

/// High-level stage of an in-progress multi-frame world load.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoadStage {
    WaitForScreen,
    OpenSave,
    BackgroundPrep,
    NewGameModuleAndPlayer,
    NewGameAreaListAndFinish,
}

/// Job metadata owned by [`ActiveLoad`] for the duration of a multi-frame world load.
pub(super) enum LoadJob {
    AreaTransition {
        tag: String,
        waypoint: String,
        same_list: bool,
        started: Instant,
    },
    GameLoad {
        request_id: Option<u64>,
        cosave_path: Option<PathBuf>,
        target: PendingLoad,
    },
    NewGame,
}

/// Unified phase state machine shared across area transitions, save loads, and new game loads.
pub(super) enum LoadStep {
    WaitForScreen {
        rendered_frames: u8,
    },
    OpenSave {
        task: Task<Result<LoadedGame, String>>,
    },
    BackgroundPrep {
        task: Task<Result<PreparedAreaLoad, String>>,
    },
    NewGameModuleAndPlayer,
    NewGameAreaListAndFinish,
}

/// Holds the remote `LoadGate` for an active load (zero-sized without the `remote` feature).
pub(super) struct ActiveLoadGate {
    #[cfg(feature = "remote")]
    gate: Option<crate::remote::status::LoadGate>,
}

impl ActiveLoadGate {
    #[cfg(feature = "remote")]
    pub(super) fn open(world: &mut World) -> Self {
        Self {
            gate: crate::remote::status::LoadGate::open(world),
        }
    }

    #[cfg(not(feature = "remote"))]
    pub(super) fn open(_world: &World) -> Self {
        Self {}
    }

    pub(super) fn close(gate: Self, world: &mut World) {
        #[cfg(feature = "remote")]
        if let Some(gate) = gate.gate {
            gate.close(world);
        }
        #[cfg(not(feature = "remote"))]
        let _ = (gate, world);
        super::purge_allocator();
    }
}

/// Multi-frame phased world load state machine.
///
/// While this resource exists in the ECS world:
/// - the area's load steps are not begun, so `GameMode::Loading` is not left early;
/// - `WorldLiveSet` systems are paused at the schedule level;
/// - `world_frame` skips world updates and script event draining (while still taking stacked requests when
///   `Interface::loading.interruptible` is set during `LoadPhase::NewSave`);
/// - remote `LoadGate` remains open until final completion, error, or interruption.
#[derive(Resource)]
pub(crate) struct ActiveLoad {
    pub(super) job: LoadJob,
    pub(super) step: LoadStep,
    pub(super) gate: ActiveLoadGate,
}

impl ActiveLoad {
    #[cfg(test)]
    pub(crate) fn stage(&self) -> LoadStage {
        match &self.step {
            LoadStep::WaitForScreen { .. } => LoadStage::WaitForScreen,
            LoadStep::OpenSave { .. } => LoadStage::OpenSave,
            LoadStep::BackgroundPrep { .. } => LoadStage::BackgroundPrep,
            LoadStep::NewGameModuleAndPlayer => LoadStage::NewGameModuleAndPlayer,
            LoadStep::NewGameAreaListAndFinish => LoadStage::NewGameAreaListAndFinish,
        }
    }

    #[cfg(test)]
    #[cfg(feature = "remote")]
    pub(crate) fn has_gate(&self) -> bool {
        self.gate.gate.is_some()
    }
}

/// Classifies an area transition as same-list (`Light` load screen) vs list-swap (`Town` load screen).
pub(super) fn classify_area_transition(
    module_lists: Option<&ModuleLists>,
    area_list_index: Option<&AreaListIndex>,
    tag: &str,
) -> (bool, LoadScreenKind) {
    let current_list = module_lists.and_then(|lists| lists.current_list.as_deref());
    let next_list = area_list_index
        .and_then(|index| index.0.get(&tag.to_ascii_lowercase()))
        .map(String::as_str);
    let same_list = paragon_core::world::transition::same_list(current_list, next_list);
    let kind = if same_list {
        LoadScreenKind::Light
    } else {
        LoadScreenKind::Town
    };
    (same_list, kind)
}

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
            classify_area_transition(prep.module_lists.as_deref(), prep.area_list_index.as_deref(), tag).1
        }
        Some(LoadKind::GameLoad | LoadKind::NewGame) => LoadScreenKind::Town,
        _ => return,
    };
    screen.reborrow().map_unchanged(|s| &mut s.next).set_if_neq(next);
    screen.request_show();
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

/// The area transition's routine (`GameModeLoading::UpdateAreaTransition` 0x006C7380, core's
/// [`paragon_core::world::World::update_area_transition`]) over the arrival the host found: `same_list` is the
/// arrival's list against the current one (`ReadArrivalPoint` 0x006C7080 sets the light loading's kind or the list
/// swap's), none where the area is the current one (no arrival read, the load ended). A load failed for an empty tag
/// answers its failure (`FailLoad` 0x006C5A60).
pub(super) fn accept_arrival(world: &mut World, tag: &str, same_list: Option<bool>) -> Option<LoadFailure> {
    paragon_core::world::World::from_ecs_mut(world).update_area_transition(tag, |rules| {
        let Some(same_list) = same_list else {
            return false;
        };
        // `ReadArrivalPoint` (0x006C7080) sets the kind through the loading mode's slot +0x38 (`SetLoadKind`).
        rules.set_load_kind(paragon_core::world::transition::arrival_load_kind(same_list) as i32);
        true
    })
}

pub(super) fn finish_load(interface: &mut Interface, kind: i32) {
    interface.loading_kind = kind;
    interface.loading.active = false;
    interface.loading.interruptible = false;
}
