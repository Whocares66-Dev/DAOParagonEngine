//! Walking a level, its beginnings (dev/FEASIBILITY.md's milestone 4): the walk
//! grid read at start-up, an overlay of its walkable cells (Ctrl+F3), and paths over
//! it from clicks (a left click sets the start, the next the goal; the path is
//! drawn until the next pair). Bevy's space throughout but where the grid is asked,
//! the game's (x, y, z) being Bevy's (x, z, -y).

use crate::movement::transition::{ClipMotions, MovementAnimEvent};
use crate::movement::walk::grid_overlay::{
    Route, click_route, draw_route, overlay_cells, read_grid, refresh_overlay, toggle_overlay,
};
use crate::movement::walk::start_stop::hear_anim_events;
use crate::movement::walk::walk_system::{route_to_walker, step_move_weights, walk};
use crate::world::level::ShownArea;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::ai::pathfinding::grid::WalkGrid;

pub(crate) mod grid_overlay;
pub(crate) mod safe_location;
mod start_stop;
pub(crate) mod walk_system;

pub struct WalkPlugin;

impl Plugin for WalkPlugin {
    fn build(&self, app: &mut App) {
        let spawn_hero = !crate::settings::Settings::in_world(app.world()).no_character;
        app.init_resource::<Route>()
            .init_resource::<LevelGrid>()
            .init_resource::<ClipMotions>()
            .add_message::<MovementAnimEvent>()
            .add_systems(
                Startup,
                (
                    read_grid
                        .after(crate::world::level::spawn_level)
                        .before(crate::world::level::area_contents::spawn_area),
                    crate::world::level::spawn_character
                        .run_if(move || spawn_hero)
                        .after(crate::world::level::area_contents::spawn_area),
                    route_to_walker,
                )
                    .chain(),
            )
            .add_systems(
                Update,
                (
                    // Toggle before refresh so enabling builds the overlay mesh lazily on the same frame and hiding
                    // releases it; show the grid after the world's door, placeable and trap updates.
                    (toggle_overlay, overlay_cells.pipe(refresh_overlay))
                        .chain()
                        .after(crate::frame::WorldPassSet),
                    // The click's move order (`HandleMessage_MoveCharacterToLocationMessage` 0x0070C9A0 ->
                    // `GameModeExplore::MoveTo` 0x0070BE80 -> `PlayerSteering::MoveToPoint` 0x00764020) is sent in
                    // `DispatchInput` (0x00412EB0: `Messages::Send` 0x004D20C0 calls the handler at once, the input
                    // mapper's own call), before `FrameUpdate`, so the command it queues is stepped in this same
                    // frame's world pass and the movement controller moves the creature in the next. The steering
                    // (`UpdatePlayerSteering`, `drive_leader`) gives its orders in the mode's update, after the world
                    // pass.
                    click_route.in_set(crate::frame::InputDispatchSet),
                    draw_route,
                    crate::movement::ground::placeable_shapes
                        .in_set(crate::frame::WorldLiveSet)
                        .after(crate::frame::WorldPassSet)
                        .before(crate::frame::ModeUpdateSet),
                ),
            )
            // The movement controller is the client pass's (`ClientAIMaster::Update` 0x0064A2D0, slot 0x160's
            // `UpdateMovement`), which `GameModeController::Update` (0x00641F90) runs before `World_Update` (the
            // events, then each creature's update and its commands' step): so before the drain and the commands, which
            // give it the moves and turns it carries out from the next frame on, as the exe's controller first steps a
            // command's move in the frame after the step that set it. The root motion of its clips places the creatures
            // after it (creature/root_motion.rs, `UpdateMovement`'s own). The movement controller's clip events
            // (`OnAnimEvent` 0x00A6BFA0) are delivered at V3b (`DispatchAnimationEvents`
            // 0x0069A600) before the controller (V3c). `UpdateMovement` 0x006BB890 counts the creature's in-the-way
            // wait at its head (0x006BB8C6-0x006BB909, `carry_out_frame`), before it asks `IsMoving` 0x00A630E0
            // (0x006BB911) and updates the controller (0x006BB9CA): a wait set in the last world update drops the walk
            // before the controller is asked, and the creature stands this frame (#574). The controller's ends the
            // commands asked for come first, as in core's contract stage (`move_drawn`).
            .add_systems(
                crate::scripting::world_pass::ClientPass,
                (
                    (
                        crate::movement::command_end::apply_command_ends,
                        crate::scripting::commands::carry_out_frame,
                        walk,
                    )
                        .chain()
                        .after(crate::creature::update_gate::UpdateGateSet)
                        .before(crate::creature::root_motion::RootMotionSet),
                    hear_anim_events
                        .after(crate::creature::clip_events::hand_out)
                        .in_set(crate::frame::ClipEventSet),
                ),
            )
            // The player's steering gives its orders in the mode's update (`GameModeExplore::Update` 0x00712F90).
            .init_resource::<crate::movement::steer::SteeringLocals>()
            .add_observer(crate::movement::steer::stop_on_unpause)
            .add_systems(
                Update,
                crate::movement::steer::drive_leader.in_set(crate::frame::ModeUpdateSet),
            )
            // `CSSubActionHandler::Drive` (0x007A8C20) for any creature not currently steered by `drive_leader`
            // (a companion control left mid-drive, or one loaded from a save with a live `DRIVE` command): without
            // stepping its sub-action here, `SubAction::Drive` stays `GoingOn` indefinitely and blocks party follow.
            .add_systems(
                crate::scripting::world_pass::CreatureStep,
                crate::movement::steer::step_uncontrolled_drive.after(crate::scripting::commands::carry_out),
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
    install: &std::sync::Arc<paragon_assets::Index>,
    area: Option<u32>,
) {
    let Some(grid) = level.0.take() else { return };
    let types = std::sync::Arc::new(paragon_data::placeable_types::InstallPlaceableTypes::new(
        install.clone(),
    ));
    let area_id = area.unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    world.set_walk_grid(area_id, grid, types);
}

pub(crate) fn grid_for_area<'w>(grids: &'w AreaGrids, shown: Option<&ShownArea>) -> Option<&'w WalkGrid> {
    grids.get(
        shown
            .and_then(|s| s.0)
            .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
    )
}

pub(crate) fn grid_for_area_opt<'w>(grids: Option<&'w AreaGrids>, shown: Option<&ShownArea>) -> Option<&'w WalkGrid> {
    grid_for_area(grids?, shown)
}

/// Result of a walkmesh pathfinding query via [`find_path`].
#[derive(Clone, Debug, Default)]
pub struct PathResult {
    pub reachable: bool,
    pub waypoints: Vec<paragon_core::math::Vec3>,
    pub length: f32,
    pub blocked_by_door: Option<u32>,
}

/// Finds a smoothed walkmesh path in the active area from `from` to `to`, sampling terrain heights along each waypoint.
pub fn find_path(
    world: &paragon_core::world::World,
    install: &paragon_assets::Index,
    from: paragon_core::math::Vec3,
    to: paragon_core::math::Vec3,
) -> PathResult {
    use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
    use paragon_core::world::game::Data;

    let area = world.place(world.hero()).map_or(0, |p| p.area);
    let Some(grid) = world.ecs().get_resource::<AreaGrids>().and_then(|g| g.get(area)) else {
        let len = CoreVec2::new(from.x, from.y).distance(CoreVec2::new(to.x, to.y));
        return PathResult {
            reachable: true,
            waypoints: vec![from, to],
            length: len,
            blocked_by_door: None,
        };
    };
    let ground = crate::movement::ground::current();
    let mut rng = paragon_core::random::Randoms::default();
    let from2 = CoreVec2::new(from.x, from.y);
    let to2 = CoreVec2::new(to.x, to.y);
    if let Some(path) = grid.find_path(
        from2,
        to2,
        Some(&crate::movement::walkgrid::SceneOf(ground.as_ref())),
        &mut rng,
    ) {
        let data = crate::scripting::install_data::InstallData::new(install, None);
        let mut waypoints = Vec::with_capacity(path.len());
        let mut length = 0.0_f32;
        for (idx, pt) in path.iter().enumerate() {
            if idx > 0 {
                length += path[idx - 1].distance(*pt);
            }
            let probe = CoreVec3::new(pt.x, pt.y, from.z.max(to.z) + 1.0);
            let z = data.ground_height(probe).unwrap_or_else(|| {
                let t = if path.len() > 1 {
                    idx as f32 / (path.len() - 1) as f32
                } else {
                    1.0
                };
                from.z + (to.z - from.z) * t
            });
            waypoints.push(CoreVec3::new(pt.x, pt.y, z));
        }
        PathResult {
            reachable: !waypoints.is_empty(),
            waypoints,
            length,
            blocked_by_door: None,
        }
    } else {
        PathResult::default()
    }
}

/// Whether `object`'s room is currently visible from the hero's room in the active area's room graph.
pub fn room_shown(world: &paragon_core::world::World, object: u32) -> Option<bool> {
    let ground = crate::movement::ground::current()?;
    let obj_room = ground.room_of(world, object)?;
    let seen = ground.rooms_seen(world, world.hero());
    Some(seen.intersects(paragon_core::world::rooms::RoomMask::from_index(obj_room)))
}

/// The walk grid of the area shown in the app's world (the remote control's and a transition's readers).
pub fn shown_grid_in(world: &World) -> Option<&WalkGrid> {
    grid_for_area(world.get_resource::<AreaGrids>()?, world.get_resource::<ShownArea>())
}

#[cfg(test)]
mod order_tests {
    use super::*;
    use bevy::ecs::schedule::Schedules;

    /// The click's move order is sent in `DispatchInput` (0x00412EB0, `Messages::Send` 0x004D20C0 calling
    /// `HandleMessage_MoveCharacterToLocationMessage` 0x0070C9A0 at once), before the world pass: the command it queues
    /// is stepped in the same frame's world pass and the controller moves the creature in the next, one frame, as the
    /// exe's. The order is in the input dispatch set, before the world pass's.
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
        // The walk plugin's one system of the set is the click's; the schedule hides names without Bevy's debug
        // feature.
        assert_eq!(
            keys.len(),
            1,
            "click_route is the walk plugin's system in the input dispatch set"
        );
    }

    /// The one system of `system`'s own set in the built `pass`.
    fn only_system<M>(pass: &Schedule, system: impl IntoSystemSet<M>) -> bevy::ecs::schedule::SystemKey {
        let mut keys = pass
            .graph()
            .systems_in_set(system.into_system_set().intern())
            .unwrap()
            .iter();
        let key = *keys.next().expect("the system is in the client pass");
        assert!(keys.next().is_none(), "the system is added once");
        key
    }

    /// When a frame's client pass runs, a creature's in-the-way wait shall be counted before its movement controller is
    /// updated, as `CCCreature::UpdateMovement` (0x006BB890) counts it at its head (0x006BB8C6-0x006BB909) before it
    /// asks `IsMoving` (0x006BB911) and updates the controller (0x006BB9CA): a walker set waiting in the last world
    /// update has its walk dropped before the walk runs, and so does not step that frame (#574).
    #[test]
    fn a_walker_set_waiting_has_its_walk_dropped_before_the_walk_steps_it() {
        let mut app = App::new();
        app.add_plugins((
            crate::frame::FrameOrderPlugin,
            crate::scripting::ScriptPlugin,
            WalkPlugin,
            crate::creature::root_motion::RootMotionPlugin,
            crate::creature::clip_events::ClipEventsPlugin,
        ));
        let (tick_at, walk_at) =
            app.world_mut()
                .schedule_scope(crate::scripting::world_pass::ClientPass, |world, pass| {
                    pass.initialize(world).unwrap();
                    let tick = only_system(pass, crate::scripting::commands::carry_out_frame);
                    let walked = only_system(pass, walk);
                    // The built pass's systems in their run order: every system after each it is ordered after.
                    let order: Vec<_> = pass.systems().unwrap().map(|(key, _)| key).collect();
                    let at = |key: bevy::ecs::schedule::SystemKey| order.iter().position(|&k| k == key).unwrap();
                    (at(tick), at(walked))
                });
        assert!(
            tick_at < walk_at,
            "the in-the-way tick runs before the walk: {tick_at} against {walk_at}"
        );
    }

    struct NoPlaceableTypes;
    impl paragon_core::world::objects::walk_patch::PlaceableTypes for NoPlaceableTypes {
        fn walk_patches(
            &self,
            _appearance: i32,
        ) -> Option<std::sync::Arc<Vec<paragon_core::ai::pathfinding::patch_stamp::WalkPatch>>> {
            None
        }

        fn removed_when_dead(&self, _appearance: i32) -> bool {
            false
        }
    }

    /// The next world pass must see the final feet from the client pass, including root motion.
    #[test]
    fn the_client_pass_moves_obstacles_before_the_next_command() {
        use crate::scripting::world_pass::ClientPass;
        use paragon_core::math::Vec3 as Position;
        use paragon_core::world::{World as Rules, state::object::ObjectType};
        let mut app = App::new();
        app.add_plugins(crate::scripting::ScriptPlugin);
        let grid = crate::movement::walkgrid::tests::test_grid(vec![1; 64 * 64], 64);
        let (start, end) = (grid.centre(32, 15), grid.centre(32, 33));
        let rules = Rules::from_ecs_mut(app.world_mut());
        let area = rules.add(ObjectType::Area, "area", "", rules.module(), Position::ZERO);
        let id = rules.add(ObjectType::Creature, "walker", "", area, start);
        paragon_core::world::objects::script_commands::set_health(
            &mut paragon_core::scripting::delivery::functions(rules).game,
            id,
            5,
        );
        rules.set_walk_grid(area, grid, std::sync::Arc::new(NoPlaceableTypes));
        let index = paragon_assets::Index::build(&std::env::temp_dir().join("ecs-proof"), None, None).unwrap();
        app.insert_resource(crate::world::level::Install(index.into()))
            .insert_resource(ShownArea(Some(area)));
        crate::scripting::objects::spawn_drawing(app.world_mut(), id, crate::world::level::hero::Walker::default());
        let move_feet = move |world: &mut World| Rules::from_ecs_mut(world).place_mut(id).unwrap().position = end;
        app.add_systems(
            ClientPass,
            move_feet.in_set(crate::creature::root_motion::RootMotionSet),
        );
        app.world_mut().run_schedule(ClientPass);
        let grid = shown_grid_in(app.world()).unwrap();
        assert_eq!(grid.creature_stamp(id).map(|s| s.position), Some(end.xy()));
    }

    /// Live creature stamps mutate `WalkGrid` cells without bumping `AreaGrids::revision()`. Borrowing `&WalkGrid`
    /// directly from `AreaGrids` (with no process-wide snapshot copy) ensures stamps and un-stamps are immediately
    /// visible to grid queries (`straight_walk` / `is_location_safe` / `shown_grid_in`) without stale ghosts.
    #[test]
    fn live_grid_sees_stamps_without_revision_bump_and_clears_across_worlds() {
        let area = 42u32;
        let from = paragon_core::math::Vec3::new(10.0, 16.0, 0.0);
        let mid = paragon_core::math::Vec3::new(16.0, 16.0, 0.0);
        let to = paragon_core::math::Vec3::new(22.0, 16.0, 0.0);

        let mut app_world = World::new();

        // World 1: all cells walkable (kind 1), revision 1.
        let mut world1 = paragon_core::world::World::default();
        let open_grid = crate::movement::walkgrid::tests::test_grid(vec![1; 64 * 64], 64);
        world1.set_walk_grid(area, open_grid, std::sync::Arc::new(NoPlaceableTypes));
        let rev_before = world1.area_grids().revision();
        assert_eq!(rev_before, 1);

        crate::scripting::rules::rules_into(&mut app_world, world1);
        app_world.insert_resource(ShownArea(Some(area)));

        let grid = shown_grid_in(&app_world).expect("world 1 grid visible");
        assert!(grid.straight_walk(from, to, 0.25, 0, false, true));
        assert!(crate::movement::walk::safe_location::is_location_safe(
            grid,
            mid.to_array(),
            &paragon_core::world::placement::SafeProbe::default(),
        ));

        // Stamp a creature (kind 6 = KIND_STANDING) directly onto the grid WITHOUT bumping revision.
        {
            let mut grids = app_world.resource_mut::<AreaGrids>();
            let grid_mut = grids.get_mut(area).unwrap();
            let (row, col) = grid_mut.point_cell(mid.xy());
            for dr in -1..=1 {
                for dc in -1..=1 {
                    let idx = ((row + dr) * grid_mut.columns + (col + dc)) as usize;
                    grid_mut.bytes[idx] = (grid_mut.bytes[idx] & !0x0F) | 6;
                }
            }
            assert_eq!(grids.revision(), rev_before, "creature stamp must not bump revision");
        }
        let grid = shown_grid_in(&app_world).expect("world 1 grid still visible");
        assert!(
            !grid.straight_walk(from, to, 0.25, 0, false, true),
            "creature stamp added without revision bump must be immediately visible to straight_walk"
        );
        assert!(
            !grid.is_free_with(mid.xy(), 0.25, true, false),
            "creature stamp added without revision bump must be immediately visible to is_free_with"
        );

        // Removing the stamp (returning cells to walkable kind 1) is also immediately visible (no frozen ghost).
        {
            let mut grids = app_world.resource_mut::<AreaGrids>();
            let grid_mut = grids.get_mut(area).unwrap();
            let (row, col) = grid_mut.point_cell(mid.xy());
            for dr in -1..=1 {
                for dc in -1..=1 {
                    let idx = ((row + dr) * grid_mut.columns + (col + dc)) as usize;
                    grid_mut.bytes[idx] = (grid_mut.bytes[idx] & !0x0F) | 1;
                }
            }
            assert_eq!(grids.revision(), rev_before);
        }
        let grid = shown_grid_in(&app_world).expect("world 1 grid still visible");
        assert!(
            grid.straight_walk(from, to, 0.25, 0, false, true),
            "cleared creature stamp must immediately vanish (no frozen ghost)"
        );

        // World 2: brand-new rules world, ALL cells blocked (kind 8), also at revision 1.
        let mut world2 = paragon_core::world::World::default();
        let blocked_grid = crate::movement::walkgrid::tests::test_grid(vec![8; 64 * 64], 64);
        world2.set_walk_grid(area, blocked_grid, std::sync::Arc::new(NoPlaceableTypes));
        assert_eq!(world2.area_grids().revision(), 1);
        crate::scripting::rules::unload_module(&mut app_world, world2);

        let grid2 = shown_grid_in(&app_world).expect("world 2 grid visible");
        assert_eq!(grid2.bytes[0], 8);
        assert!(
            !crate::movement::walk::safe_location::is_location_safe(
                grid2,
                mid.to_array(),
                &paragon_core::world::placement::SafeProbe::default(),
            ),
            "world 2 blocked grid must be immediately visible to location_safe"
        );

        // Removing AreaGrids makes shown_grid_in return None immediately.
        app_world.remove_resource::<AreaGrids>();
        assert!(shown_grid_in(&app_world).is_none());
    }
}
