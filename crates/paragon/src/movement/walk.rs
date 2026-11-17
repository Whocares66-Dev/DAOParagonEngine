//! Walking a level, its beginnings (dev/FEASIBILITY.md's milestone 4): the walk
//! grid read at start-up, an overlay of its walkable cells (Ctrl+F3), and paths over
//! it from clicks (a left click sets the start, the next the goal; the path is
//! drawn until the next pair). Bevy's space throughout but where the grid is asked,
//! the game's (x, y, z) being Bevy's (x, z, -y).

use crate::movement::transition::{ClipMotions, MvmtLock, SetOffset, SetTransition};
use crate::movement::walk::grid_overlay::{Route, click_route, draw_route, read_grid, toggle_overlay};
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
            .init_resource::<ClipMotions>()
            .add_message::<SetTransition>()
            .add_message::<SetOffset>()
            .add_message::<MvmtLock>()
            .add_systems(
                Startup,
                (
                    read_grid.after(crate::world::level::spawn_level),
                    crate::world::level::spawn_character.run_if(|| std::env::var_os("PARAGON_NO_CHARACTER").is_none()),
                    route_to_walker,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    toggle_overlay,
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

/// The level's walk grid, where its layout has one.
#[derive(Resource)]
pub struct Grid(pub WalkGrid);

/// The walk grid of the area shown, for the script host (a `Data` is made in many places): the
/// [`Grid`] resource as it was when it last changed.
static CURRENT: RwLock<Option<Arc<WalkGrid>>> = RwLock::new(None);

/// The walk grid of the area shown, where it has one.
pub fn current() -> Option<Arc<WalkGrid>> {
    CURRENT.read().ok().and_then(|g| g.clone())
}

/// [`current`] kept as the [`Grid`] resource is: copied when it changes (a level read, a door's or a
/// placeable's stamp), cleared when there is none.
fn keep_current(grid: Option<Res<Grid>>) {
    let Ok(mut current) = CURRENT.write() else { return };
    match grid {
        Some(grid) if grid.is_changed() || current.is_none() => *current = Some(Arc::new(grid.0.clone())),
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
