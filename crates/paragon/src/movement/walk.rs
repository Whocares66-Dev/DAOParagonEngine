//! Walking a level, its beginnings (dev/FEASIBILITY.md's milestone 4): the walk
//! grid read at start-up, an overlay of its walkable cells (Ctrl+F3), and paths over
//! it from clicks (a left click sets the start, the next the goal; the path is
//! drawn until the next pair). Bevy's space throughout but where the grid is asked,
//! the game's (x, y, z) being Bevy's (x, z, -y).

use crate::movement::transition::{ClipMotions, MvmtLock, SetOffset, SetTransition};
use crate::movement::walk::grid_overlay::{Route, click_route, draw_route, read_grid, refresh_overlay, toggle_overlay};
use crate::movement::walk::start_stop::{set_locks, set_offsets, set_transitions};
use crate::movement::walk::walk_system::{route_to_walker, step_move_weights, walk};
use bevy::prelude::*;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use std::sync::{Arc, RwLock};

pub(crate) mod grid_overlay;
pub(crate) mod safe_location;
mod start_stop;
pub(crate) mod walk_system;

pub struct WalkPlugin;

impl Plugin for WalkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Route>()
            .init_resource::<LevelGrid>()
            .init_resource::<ClipMotions>()
            .add_message::<SetTransition>()
            .add_message::<SetOffset>()
            .add_message::<MvmtLock>()
            .add_systems(
                Startup,
                (
                    read_grid
                        .after(crate::world::level::spawn_level)
                        .before(crate::world::level::area_contents::spawn_area),
                    crate::world::level::spawn_character
                        .run_if(|| std::env::var_os("PARAGON_NO_CHARACTER").is_none())
                        .after(crate::world::level::area_contents::spawn_area),
                    route_to_walker,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    toggle_overlay,
                    refresh_overlay,
                    // The click's move order (`HandleMessage_MoveCharacterToLocationMessage` 0x0070C9A0 -> `GameModeExplore::MoveTo`
                    // 0x0070BE80 -> `PlayerSteering::MoveToPoint` 0x00764020) is sent in `DispatchInput` (0x00412EB0:
                    // `Messages::Send` 0x004D20C0 calls the handler at once, the input mapper's own call), before `FrameUpdate`, so
                    // the command it queues is stepped in this same frame's world pass and the movement controller moves the creature
                    // in the next. The steering (`UpdatePlayerSteering`, `drive_leader`) gives its orders in the mode's update,
                    // after the world pass.
                    click_route.in_set(crate::frame::InputDispatchSet),
                    draw_route,
                    // The movement controller is the client pass's (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160's
                    // `UpdateMovement`), which `GameModeController::Update` (0x00641F90) runs before `World_Update` (the events,
                    // then each creature's update and its commands' step): so before `run_scripts` and the commands, which give
                    // it the moves and turns it carries out from the next frame on, as the exe's controller first steps a
                    // command's move in the frame after the step that set it. The root motion of its clips places the
                    // creatures after it (creature/root_motion.rs, `UpdateMovement`'s own). And before a line's cut starts
                    // (`follow_dialogue`): the mode's update, which binds the cut's actors and `HardStop`s them (0x007F2460),
                    // follows the creatures' updates.
                    (crate::movement::command_end::apply_command_ends, walk)
                        .chain()
                        .before(crate::scripting::run_scripts)
                        .after(crate::creature::update_gate::UpdateGateSet)
                        .before(crate::conversation::cutscene::loading::load)
                        .before(crate::creature::root_motion::RootMotionSet)
                        .in_set(crate::frame::WorldPassSet),
                    // The movement controller's clip events (`OnAnimEvent` 0x00A6BFA0 cases 0x19 and 0x1A), delivered at V3b
                    // (`DispatchAnimationEvents` 0x0069A600) before the controller (V3c) and before the AI of the frame: in
                    // front of the whole world pass, where they once ran after the commands.
                    (set_transitions, set_offsets, set_locks)
                        .after(crate::creature::clip_events::hand_out)
                        .in_set(crate::frame::ClipEventSet),
                    crate::movement::ground::placeable_shapes,
                    keep_current,
                ),
            )
            // After the placeables' clips have posed their nodes and the transforms are propagated.
            .add_systems(
                PostUpdate,
                (
                    crate::movement::ground::kinematic_shapes.after(bevy::transform::TransformSystems::Propagate),
                    // The movement tree's weights stepped with the animation, before the clip set weighs its clips.
                    step_move_weights.before(crate::creature::clipset::advance),
                ),
            );
    }
}

/// The level's walk grid as its layout was read, until the area's load hands it to the world
/// ([`install_level_grid`]).
#[derive(Resource, Default)]
pub struct LevelGrid(pub Option<WalkGrid>);

/// The level's walk grid handed to the world as the grid of `area` (`AreaGridMap::AddAreaGrid` 0x00A48E30), with the
/// install's placeable types: the area's objects stamp it then ([`paragon_core::world::World::set_walk_grid`]). A level
/// shown with no area has its grid under no area, where the objects of no area find it.
pub fn install_level_grid(
    world: &mut paragon_core::world::World,
    level: &mut LevelGrid,
    install: &std::sync::Arc<daolib_sys::Index>,
    area: Option<u32>,
) {
    let Some(grid) = level.0.take() else { return };
    let types = std::sync::Arc::new(paragon_data::placeable_types::InstallPlaceableTypes::new(
        install.clone(),
    ));
    world.set_walk_grid(
        area.unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
        grid,
        types,
    );
}

/// The walk grid of the area shown, as the world holds it.
pub fn shown_grid<'w>(
    world: &'w paragon_core::world::World,
    shown: Option<&crate::world::level::ShownArea>,
) -> Option<&'w WalkGrid> {
    world.walk_grid(
        shown
            .and_then(|s| s.0)
            .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
    )
}

/// The walk grid of the area shown in the app's world (the remote control's and a transition's readers).
pub fn shown_grid_in(world: &World) -> Option<&WalkGrid> {
    let script = world.get_resource::<crate::scripting::ScriptWorld>()?;
    shown_grid(&script.0, world.get_resource::<crate::world::level::ShownArea>())
}

/// The walk grid of the area shown, to write.
pub fn shown_grid_mut<'w>(
    world: &'w mut paragon_core::world::World,
    shown: Option<&crate::world::level::ShownArea>,
) -> Option<&'w mut WalkGrid> {
    world.walk_grid_mut(
        shown
            .and_then(|s| s.0)
            .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
    )
}

/// The walk grid of the area shown, for the script host and the readers of the layout's static cells (a `Data` is made in
/// many places): the world's as it was when a placeable's, a trap's or an area effect's stamp last changed it.
static CURRENT: RwLock<Option<(u64, Arc<WalkGrid>)>> = RwLock::new(None);

/// The walk grid of the area shown, where it has one.
pub fn current() -> Option<Arc<WalkGrid>> {
    CURRENT.read().ok().and_then(|g| g.as_ref().map(|(_, g)| g.clone()))
}

/// [`current`] kept as the world's grid of the area shown is: copied when its revision moves (a grid read, a placeable's or
/// a trap's or an area effect's stamp), cleared when there is none. A creature's stamp moves no revision: the copy is of the
/// level's and the placeables' ground, which the safe-place searches read.
fn keep_current(world: Res<crate::scripting::ScriptWorld>, shown: Option<Res<crate::world::level::ShownArea>>) {
    let Ok(mut current) = CURRENT.write() else { return };
    let revision = world.0.walk_grid_revision();
    match shown_grid(&world.0, shown.as_deref()) {
        Some(grid) if current.as_ref().is_none_or(|(r, _)| *r != revision) => {
            *current = Some((revision, Arc::new(grid.clone())));
        }
        Some(_) => {}
        None => *current = None,
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;
    use bevy::ecs::schedule::Schedules;

    /// The click's move order is sent in `DispatchInput` (0x00412EB0, `Messages::Send` 0x004D20C0 calling
    /// `HandleMessage_MoveCharacterToLocationMessage` 0x0070C9A0 at once), before the world pass: the command it queues is stepped
    /// in the same frame's world pass and the controller moves the creature in the next, one frame, as the exe's. The order is
    /// in the input dispatch set, before the world pass's.
    #[test]
    fn the_click_route_is_sent_in_the_input_dispatch_before_the_world_pass() {
        let mut app = App::new();
        app.add_plugins(crate::frame::FrameOrderPlugin).add_plugins(WalkPlugin);
        let world = app.world_mut();
        let mut schedules = world.remove_resource::<Schedules>().unwrap();
        let update = schedules.get_mut(Update).unwrap();
        update.initialize(world).unwrap();
        let keys = update
            .graph()
            .systems_in_set(crate::frame::InputDispatchSet.intern())
            .unwrap();
        // The walk plugin's one system of the set is the click's; the schedule hides names without Bevy's debug feature.
        assert_eq!(
            keys.len(),
            1,
            "click_route is the walk plugin's system in the input dispatch set"
        );
    }
}
