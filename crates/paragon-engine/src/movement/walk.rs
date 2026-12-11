//! Walking a level, its beginnings (dev/FEASIBILITY.md's milestone 4): the walk
//! grid read at start-up, an overlay of its walkable cells (Ctrl+F3), and paths over
//! it from clicks (a left click sets the start, the next the goal; the path is
//! drawn until the next pair). Bevy's space throughout but where the grid is asked,
//! the game's (x, y, z) being Bevy's (x, z, -y).

use crate::movement::transition::{ClipMotions, MvmtLock, SetOffset, SetTransition};
use crate::movement::walk::grid_overlay::{
    Route, click_route, draw_route, overlay_cells, read_grid, refresh_overlay, toggle_overlay,
};
use crate::movement::walk::start_stop::{set_locks, set_offsets, set_transitions};
use crate::movement::walk::walk_system::{route_to_walker, step_move_weights, walk};
use crate::world::level::ShownArea;
use bevy::prelude::*;
use paragon_core::ai::pathfinding::area_grids::AreaGrids;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use std::sync::{Arc, RwLock};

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
                    keep_current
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
            // (`OnAnimEvent` 0x00A6BFA0 cases 0x19 and 0x1A) are delivered at V3b (`DispatchAnimationEvents`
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
                    (set_transitions, set_offsets, set_locks)
                        .after(crate::creature::clip_events::hand_out)
                        .in_set(crate::frame::ClipEventSet),
                ),
            )
            // The player's steering gives its orders in the mode's update (`GameModeExplore::Update` 0x00712F90).
            .add_systems(
                Update,
                crate::movement::steer::drive_leader.in_set(crate::frame::ModeUpdateSet),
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
    sync_current(Some(world.area_grids()), Some(&ShownArea(area)));
}

fn grid_for_area<'w>(grids: &'w AreaGrids, shown: Option<&ShownArea>) -> Option<&'w WalkGrid> {
    grids.get(
        shown
            .and_then(|s| s.0)
            .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
    )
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
    let ground = crate::movement::ground::walk_scene();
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
    let ground = crate::movement::ground::walk_scene()?;
    let obj_room = ground.room_of(world, object)?;
    let seen = ground.rooms_seen(world, world.hero());
    Some(seen.intersects(paragon_core::world::rooms::RoomMask::from_index(obj_room)))
}

/// The walk grid of the area shown in the app's world (the remote control's and a transition's readers).
pub fn shown_grid_in(world: &World) -> Option<&WalkGrid> {
    grid_for_area(world.get_resource::<AreaGrids>()?, world.get_resource::<ShownArea>())
}

/// Key uniquely identifying a cached walk grid across world replacements, area switches, and stamp revisions.
#[derive(Clone, Copy, PartialEq, Eq)]
struct GridKey {
    instance_id: u64,
    revision: u64,
    area: u32,
}

/// The walk grid of the area shown, for the script host and the readers of the layout's static cells (a `Data` is made
/// in many places): the world's as it was when a placeable's, a trap's or an area effect's stamp last changed it.
static CURRENT: RwLock<Option<(GridKey, Arc<WalkGrid>)>> = RwLock::new(None);

/// The walk grid of the area shown, where it has one.
pub fn current() -> Option<Arc<WalkGrid>> {
    CURRENT.read().ok().and_then(|g| g.as_ref().map(|(_, g)| g.clone()))
}

/// Drops the process-wide cached walk grid (e.g. during level teardown).
pub(crate) fn clear_current() {
    if let Ok(mut current) = CURRENT.write() {
        *current = None;
    }
}

/// Synchronizes [`current`] with `grids` and `shown`, clearing the cache whenever no grid exists.
pub(crate) fn sync_current(grids: Option<&AreaGrids>, shown: Option<&ShownArea>) {
    let Some(grids) = grids else {
        if CURRENT.read().ok().is_some_and(|c| c.is_some()) {
            clear_current();
        }
        return;
    };
    let area = shown
        .and_then(|s| s.0)
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    let key = GridKey {
        instance_id: grids.instance_id(),
        revision: grids.revision(),
        area,
    };
    let grid = grids.get(area);
    if let Ok(current) = CURRENT.read() {
        match (&*current, grid) {
            (Some((k, _)), Some(_)) if *k == key => return,
            (None, None) => return,
            _ => {}
        }
    }
    let Ok(mut current) = CURRENT.write() else { return };
    match grid {
        Some(grid) if current.as_ref().is_none_or(|(k, _)| *k != key) => {
            *current = Some((key, Arc::new(grid.clone())));
        }
        Some(_) => {}
        None => *current = None,
    }
}

#[cfg(test)]
static CURRENT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) fn with_test_grid<R>(grid: WalkGrid, body: impl FnOnce() -> R) -> R {
    let _guard = CURRENT_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let previous = CURRENT.write().ok().map(|mut slot| {
        slot.replace((
            GridKey {
                instance_id: u64::MAX,
                revision: u64::MAX,
                area: u32::MAX,
            },
            Arc::new(grid),
        ))
    });
    let out = body();
    if let (Some(previous), Ok(mut slot)) = (previous, CURRENT.write()) {
        *slot = previous;
    }
    out
}

/// [`current`] kept as the world's grid of the area shown is: copied when its world identity, area, or revision moves
/// (a grid read, a placeable's or a trap's or an area effect's stamp), and cleared when `AreaGrids` or the shown
/// area's grid is absent. A creature's stamp moves no revision: the copy is of the level's and the placeables' ground,
/// which the safe-place searches read. Read over the rules (the grids are the world's).
fn keep_current(grids: Option<Res<AreaGrids>>, shown: Option<Res<ShownArea>>) {
    sync_current(grids.as_deref(), shown.as_deref());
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
        ) -> Option<Arc<Vec<paragon_core::ai::pathfinding::patch_stamp::WalkPatch>>> {
            None
        }

        fn removed_when_dead(&self, _appearance: i32) -> bool {
            false
        }
    }

    /// Two successive rules worlds can both have `AreaGrids::revision() == 1` with different walk grids.
    /// `keep_current` must distinguish them by world-unique grid identity and clear the cache when
    /// `AreaGrids` is absent.
    #[test]
    fn keep_current_distinguishes_equal_revision_worlds_and_clears_when_absent() {
        let _guard = CURRENT_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let saved = CURRENT.write().unwrap().take();

        let area = 42u32;
        let spot = paragon_core::math::Vec3::new(16.0, 16.0, 0.0);
        let toward = paragon_core::math::Vec3::new(15.0, 15.0, 0.0);

        let mut app_world = World::new();
        let mut schedule = Schedule::new(Update);
        schedule.add_systems(keep_current);

        // World 1: all cells walkable (kind 1), revision 1.
        let mut world1 = paragon_core::world::World::default();
        let open_grid = crate::movement::walkgrid::tests::test_grid(vec![1; 64 * 64], 64);
        world1.set_walk_grid(area, open_grid, Arc::new(NoPlaceableTypes));
        assert_eq!(world1.area_grids().revision(), 1);
        let id1 = world1.area_grids().instance_id();
        crate::scripting::rules::rules_into(&mut app_world, world1);
        app_world.insert_resource(ShownArea(Some(area)));
        schedule.run(&mut app_world);

        let grid1 = current().expect("world 1 grid cached");
        assert_eq!(grid1.bytes[0], 1);
        assert!(
            crate::movement::follow::free_toward(&grid1, spot, toward).is_some(),
            "world 1 open grid allows formation spot"
        );

        // World 2: brand-new rules world, ALL cells blocked (kind 8), ALSO at revision 1!
        let mut world2 = paragon_core::world::World::default();
        let blocked_grid = crate::movement::walkgrid::tests::test_grid(vec![8; 64 * 64], 64);
        world2.set_walk_grid(area, blocked_grid, Arc::new(NoPlaceableTypes));
        assert_eq!(world2.area_grids().revision(), 1);
        let id2 = world2.area_grids().instance_id();
        assert_ne!(id1, id2, "distinct worlds must have distinct AreaGrids identities");
        crate::scripting::rules::unload_module(&mut app_world, world2);
        schedule.run(&mut app_world);

        let grid2 = current().expect("world 2 grid cached");
        assert_eq!(grid2.bytes[0], 8);
        assert!(
            crate::movement::follow::free_toward(&grid2, spot, toward).is_none(),
            "world 2 blocked grid must replace world 1's cached grid even at the same revision"
        );

        // World with no AreaGrids resource must clear the cached grid instead of keeping stale data.
        app_world.remove_resource::<AreaGrids>();
        schedule.run(&mut app_world);
        assert!(current().is_none(), "absent AreaGrids must clear walk::current()");

        *CURRENT.write().unwrap() = saved;
    }
}
