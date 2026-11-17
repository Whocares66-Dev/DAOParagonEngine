//! Walking a level, its beginnings (dev/FEASIBILITY.md's milestone 4): the walk
//! grid read at start-up, an overlay of its walkable cells (Ctrl+F3), and paths over
//! it from clicks (a left click sets the start, the next the goal; the path is
//! drawn until the next pair). Bevy's space throughout but where the grid is asked,
//! the game's (x, y, z) being Bevy's (x, z, -y).

use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::{GadTotals, RootMotion};
use crate::movement::transition::{
    ClipMotions, MvmtLock, SetOffset, SetTransition, stop_clip_travel_left, stop_trigger_guard,
};
use crate::render::frame_space::as_stored;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{ClipTree, Install, LevelName, Walker};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use paragon_core::ai::movement::transition::{
    EndsIn, Held, Kind, NoMotion, TurnClip, end_transition, enter_turn_in_place, fast_turn, restarts_start, start_row,
    start_translation_scale, stop_translation_scale, turn_row, turns_left,
};
use paragon_core::ai::movement::{
    FollowPathInput, Motion, MoveFlags, MoveShare, aim_along_path, compute_move_flags, controller_ms, follow_path,
    move_rate, ms_seconds, step_length, step_position,
};
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::world::placement::SafeSearch;
use std::sync::{Arc, RwLock};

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
                        .before(crate::conversation::cutscene::load)
                        .before(crate::creature::root_motion::RootMotionSet)
                        .in_set(crate::frame::WorldPassSet),
                    // The movement controller's clip events (`OnAnimEvent` 0x00A6BFA0 cases 0x19 and 0x1A), delivered at V3b
                    // (`DispatchAnimationEvents` 0x0069A600) before the controller (V3c) and before the AI of the frame: in
                    // front of the whole world pass, where they once ran after the commands.
                    (set_transitions, set_offsets, set_locks).in_set(crate::frame::ClipEventSet),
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

/// `toward` is NearestFree's direction, for the snap of a moving creature (placement.rs).
/// `reachable` is GetSafeLocation's flag: a safe SetPosition and a jump ask 1, the snap's search (0x006B18E0) 0.
/// GetSafeLocation (0x0073E370) as a creature placed at run time asks it (a safe SetPosition, a jump;
/// DAOLib dev/PATHFINDING.md, "A. SetPosition" and "B. CommandJumpToObject"): the point itself if it is safe, else the first
/// safe point of the rings about it within `max_radius`, reachable from it; none where nothing is.
/// Safe is IsLocationSafe (0x0073DE70, `probe`): the grid's IsFree and the one ray across the creature's footprint
/// (0x0073DEA1..0x0073DF06, 0x0067CFA0; `ray_clear`). Its z is the ground's: the centre's GroundHeight (0x00685430) of the
/// given z, a ring point's that of the grid's cell height it is seeded with (0x0073DE20); without collision, those seeds.
pub fn safe_spot(
    grid: &WalkGrid,
    at: [f32; 3],
    max_radius: f32,
    reachable: bool,
    toward: Option<Vec2>,
    probe: &paragon_core::world::placement::SafeProbe,
) -> Option<[f32; 3]> {
    safe_spot_of(
        grid,
        at,
        max_radius,
        reachable,
        toward,
        probe,
        paragon_core::ai::pathfinding::Mover::default(),
    )
}

/// [`safe_spot`] for a creature whose mover is known: IsLocationSafe's IsFree (0x0073DEA1) is its own controller's, with its
/// personal space (`PlainApproachGoal` 0x007A31C0 passes `CCCreature::Movement`).
pub fn safe_spot_of(
    grid: &WalkGrid,
    at: [f32; 3],
    max_radius: f32,
    reachable: bool,
    toward: Option<Vec2>,
    probe: &paragon_core::world::placement::SafeProbe,
    mover: paragon_core::ai::pathfinding::Mover,
) -> Option<[f32; 3]> {
    // The snap's search for a moving creature is NearestFree (0x006B18A9), which has no reachable flag (it ends in
    // GetSafeLocation with 0).
    match toward {
        Some(dir) => {
            let centre = Vec2::new(at[0], at[1]).core();
            let ground = crate::movement::ground::current();
            let [_, _, given_z] = at;
            let ray = |p: paragon_core::math::Vec2| {
                let z = if p == centre { given_z } else { grid.grid_height_at(p) }; // CALL 0x0073E9C5
                ray_clear(ground.as_ref(), probe, [p.x, p.y, z])
            };
            let found = grid.nearest_free_with(centre, dir.core(), max_radius, mover, &ray)?;
            let seed = if found == centre {
                given_z
            } else {
                grid.grid_height_at(found)
            }; // CALL 0x0073E9C5
            let z = ground.map_or(seed, |g| g.height([found.x, found.y, seed]));
            Some([found.x, found.y, z])
        }
        None => match get_safe_location(grid, at, max_radius, mover.stamp_radius(), reachable, probe) {
            SafeSearch::Found(spot) => Some(spot.to_array()),
            SafeSearch::Stopped(_) | SafeSearch::Nothing => None,
        },
    }
}

/// The mask of the sphere test GetSafeLocation makes at a blocked point under the reachable flag (0x0073E447).
const SAFE_SPHERE_MASK: u32 = 0x0201_1124;
/// The sphere's radius at most (the double at 0x00B1B7D0 is compared with, the float at 0x00ADEEA8 taken instead: 0.15).
const SAFE_SPHERE_RADIUS: f32 = 0.15;

/// `CCArea::GetSafeLocation` (0x0073E370) with snap 1, creatureCheck 0 and a minimum radius of 0, as every caller here asks
/// it, and what it wrote: [`SafeSearch`]. In its order: the point put on the ground (`GroundHeight` 0x0073D520, the
/// ground's height at the given z), and returned if it is safe (0x0073E3DE); under the reachable flag, with the level's
/// collision, a sphere of min(the probe's half, 0.15) half a metre and a hair above the ground (0x0073E433..0x0073E481,
/// `OverlapSphereNearest` 0x006493E0, mask 0x2011124) that touches a shape stops the search there (0x0073E496: answer 0,
/// the point as `out`); a grid of no cell size ends it likewise (0x0073E4C1..0x0073E4D1); else the rings
/// ([`WalkGrid::get_safe_location_with`]), a found ring point's z the ground's (0x0073E75B). `stamp_radius` is the IsFree
/// radius times two: the path's +4 (0x00A62A90).
pub fn get_safe_location(
    grid: &WalkGrid,
    at: [f32; 3],
    max_radius: f32,
    stamp_radius: f32,
    reachable: bool,
    probe: &paragon_core::world::placement::SafeProbe,
) -> SafeSearch {
    get_safe_location_from(grid, at, 0.0, max_radius, stamp_radius, reachable, true, probe)
}

/// [`get_safe_location`] with GetSafeLocation's minimum radius (its 9th argument) and snap flag (its 7th) as given, as
/// `PartyFollow::SlotLocation` asks it (0x007607CD: snap 0, a minimum radius of both personal spaces): with snap 0 the
/// point keeps its z (no `GetGroundHeight`); a minimum radius other than 0 skips the test of the point itself
/// (`param_9 == 0.0` before `IsLocationSafe`) and starts the rings there.
pub fn get_safe_location_from(
    grid: &WalkGrid,
    at: [f32; 3],
    min_radius: f32,
    max_radius: f32,
    stamp_radius: f32,
    reachable: bool,
    snap: bool,
    probe: &paragon_core::world::placement::SafeProbe,
) -> SafeSearch {
    let centre = Vec2::new(at[0], at[1]).core();
    let ground = crate::movement::ground::current();
    let [x, y, given_z] = at;
    let snapped = if snap {
        ground.as_ref().map_or(given_z, |g| g.height(at))
    } else {
        given_z
    };
    let ray = |p: paragon_core::math::Vec2| {
        let z = if p == centre { snapped } else { grid.grid_height_at(p) }; // CALL 0x0073E5CC
        ray_clear(ground.as_ref(), probe, [p.x, p.y, z])
    };
    let point = paragon_core::math::Vec3::new(x, y, snapped);
    if min_radius == 0.0 && grid.is_free(centre, stamp_radius) && ray(centre) {
        return SafeSearch::Found(point);
    }
    if reachable && let Some(g) = ground.as_ref() {
        let radius = probe.half.min(SAFE_SPHERE_RADIUS);
        // The centre is lifted by the radius, 0.5 (0x00AE70F8, 0x0073E451) and 1e-6 (0x00AE09B0, 0x0073E465).
        let height = radius + 0.5 + 1e-6;
        if !g.sphere_clear([x, y, snapped + height], radius, SAFE_SPHERE_MASK) {
            return SafeSearch::Stopped(point);
        }
    }
    // Half a cell (0x00AE70F8, 0x0073E4A8), the rings' step.
    if grid.cell * 0.5 <= 0.0 {
        return SafeSearch::Stopped(point);
    }
    // The reachable flag's line from the point as given (GetSafeLocation's `at`, 0x0073E5A0..0x0073E5A8) to each candidate on the
    // ground (0x0073E575), `IsSegmentClearExceptMover` 0x0067CFA0 with its creatures-excluded flag (the push at 0x0073E59D).
    let scene = crate::movement::ground::sight();
    let reach = |p: paragon_core::math::Vec2| {
        scene
            .as_ref()
            .is_none_or(|g| g.segment_clear_except_creatures([x, y, given_z], [p.x, p.y, grid.grid_height_at(p)])) // CALL 0x0073E575
    };
    let reach: Option<&dyn Fn(paragon_core::math::Vec2) -> bool> = reachable.then_some(&reach);
    match grid.get_safe_location_with(centre, min_radius, max_radius, stamp_radius, reach, &ray) {
        Some(found) => {
            let seed = grid.grid_height_at(found); // CALL 0x0073E675
            let z = ground.map_or(seed, |g| g.height([found.x, found.y, seed]));
            SafeSearch::Found(found.extend(z))
        }
        None => SafeSearch::Nothing,
    }
}

/// IsLocationSafe's ray at a candidate (DAOLib dev/PATHFINDING.md :61, :409, :415, 266466d, 0x0073DEA1..0x0073DF06 and 0x0067CFA0, mask 0x02011134): from
/// (x - s, y - s, z) to (x + s, y + s, z + 2 s), both ends lifted 0.500001 (0xB0DAA0), s the probe's half. The closest hit
/// alone decides: it passes when nothing is hit, or the closest is the mover's own controller (flag 0x10 and the mover's id,
/// 0x0067D0C9); the creatures' controllers, the mover's own among them, are tested here as capsules in the scene's order
/// (INFERRED: a creature shape's flags byte is 0x10 and its id is the creature's).
pub(crate) fn ray_clear(
    ground: Option<&crate::movement::ground::Ground>,
    probe: &paragon_core::world::placement::SafeProbe,
    at: [f32; 3],
) -> bool {
    const LIFT: f32 = paragon_core::world::placement::RAY_LIFT;
    let s = probe.half;
    let from = [at[0] - s, at[1] - s, at[2] + LIFT];
    let to = [at[0] + s, at[1] + s, at[2] + 2.0 * s + LIFT];
    let direction = Vec3::from_array(to) - Vec3::from_array(from);
    let reach = direction.length();
    let along = |c: paragon_core::world::placement::Placed| {
        crate::movement::ground::controller_geometry(c).raycast(from, direction.to_array(), reach)
    };
    // The closest hit alone decides (0x0067D0A9: the scene's closest-hit ray): the segment passes where nothing is hit, or
    // the hit has the controller flag 0x10 and the mover's id (0x0067D0C9, 0x0067D0D7), the mover's own controller.
    let level = ground.and_then(|g| g.segment_hit_distance(from, to));
    let others = probe.others.iter().filter_map(|&c| along(c)).min_by(f32::total_cmp);
    let mover = probe.mover.and_then(along);
    let blocked_by = [level, others].into_iter().flatten().min_by(f32::total_cmp);
    let passes = match (blocked_by, mover) {
        (None, _) => true,
        (Some(blocker), Some(own)) => own <= blocker,
        (Some(_), None) => false,
    };
    passes && probe.creatures_clear(Vec2::new(at[0], at[1]).core())
}

/// Part of `ScriptCommand::ISLOCATIONSAFE`: `ISLOCATIONSAFE`'s test (0x0065AF40 over `CCArea::IsLocationSafe` 0x0073DE70, creatureCheck 0): the grid's IsFree at the
/// spot with the path's radius 0.5 halved ([`WalkGrid::is_free_with`], no stamps), and the one ray ([`ray_clear`]) over the
/// level and the probe's controllers.
pub fn is_location_safe(grid: &WalkGrid, at: [f32; 3], probe: &paragon_core::world::placement::SafeProbe) -> bool {
    // `WalkGrid::is_location_safe_in`: IsFree at the half radius (0x0073DE94), then the one ray (0x0073DF06, [`ray_clear`]).
    let ground = crate::movement::ground::current();
    let scene = crate::movement::walkgrid::SceneOf(ground.as_ref());
    grid.is_location_safe_in(Some(&scene), paragon_core::math::Vec3::from_array(at), probe)
}

/// The overlay of walkable cells.
#[derive(Component)]
struct Overlay;

/// The clicked ends and the path between them, in the level's space.
#[derive(Resource, Default)]
pub struct Route {
    start: Option<Vec2>,
    path: Vec<Vec3>,
}

fn bevy_space(p: Vec3) -> Vec3 {
    crate::coords::to_bevy(p)
}

pub fn read_grid(
    mut commands: Commands,
    mut route: ResMut<Route>,
    install: Res<Install>,
    level: Res<LevelName>,
    trees: Option<Res<crate::render::trees::TreeActors>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let _phase = daolib_sys::profile::phase("read_grid (self)");
    // The level's collision, for the ground under a creature (issue #72).
    // The trees' actors, which vanilla makes as each tree is placed (render/trees.rs), go in the area's scene unless its
    // static physics is loaded (`attach_to_physics_scene`, 0x00531E90): so not in a level's own scene.
    use crate::movement::ground::{Ground, PlaceablesOnly, attach_to_physics_scene};
    match Ground::read(&install.0, &level.0) {
        Some(ground) => {
            if let Some(trees) = &trees {
                attach_to_physics_scene(Some(&ground), &trees.0);
            }
            commands.remove_resource::<PlaceablesOnly>();
            commands.insert_resource(ground)
        }
        None => {
            commands.remove_resource::<Ground>();
            match Ground::placeables_only() {
                Some(only) => {
                    if let Some(trees) = &trees {
                        attach_to_physics_scene(Some(&only.0), &trees.0);
                    }
                    commands.insert_resource(only)
                }
                None => commands.remove_resource::<PlaceablesOnly>(),
            }
        }
    }
    let grid = match install
        .0
        .read(&format!("{}.arl", level.0))
        .and_then(|b| crate::movement::walkgrid::read(&b))
    {
        Ok(grid) => grid,
        Err(e) => {
            warn!("{}: no walk grid: {e}", level.0);
            return;
        }
    };
    info!(
        "walk grid: {} x {} cells of {} m, {} walkable; coarse levels {:?}",
        grid.columns,
        grid.rows,
        grid.cell,
        grid.walkable_count(),
        grid.levels
            .iter()
            .map(|l| (l.columns, l.rows, l.blocks.iter().map(Vec::len).sum::<usize>()))
            .collect::<Vec<_>>()
    );
    commands.spawn((
        Name::new("walk grid overlay"),
        Mesh3d(meshes.add(overlay_mesh(&grid))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: as_stored(Color::srgba(0.2, 0.9, 0.3, 0.35)),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        })),
        Transform::default(),
        // PARAGON_OVERLAY shows it from the start.
        if std::env::var_os("PARAGON_OVERLAY").is_some() {
            Visibility::Visible
        } else {
            Visibility::Hidden
        },
        Overlay,
    ));
    // PARAGON_ROUTE="x1,y1,x2,y2": a route between two points of the level, found at the start, for
    // a look without clicking.
    let ends: Vec<f32> = std::env::var("PARAGON_ROUTE")
        .ok()
        .map(|s| s.split(',').filter_map(|v| v.trim().parse().ok()).collect())
        .unwrap_or_default();
    if let [x1, y1, x2, y2] = ends[..] {
        let (from, to) = (Vec2::new(x1, y1), Vec2::new(x2, y2));
        let ground = crate::movement::ground::current();
        match grid.find_path(
            from.core(),
            to.core(),
            Some(&crate::movement::walkgrid::SceneOf(ground.as_ref())),
            &mut paragon_core::random::Randoms::default(),
        ) {
            Some(path) => {
                let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
                info!("route {from:?} to {to:?}: {} waypoints, {length:.1} m", path.len());
                route.path = path.glam();
            }
            None => warn!("no route {from:?} to {to:?}"),
        }
    }
    commands.insert_resource(Grid(grid));
}

/// A quad a walkable cell, a little above its height so it shows over the floor.
fn overlay_mesh(grid: &WalkGrid) -> Mesh {
    let (mut positions, mut indices) = (Vec::new(), Vec::new());
    let half = grid.cell * 0.45;
    for row in 0..grid.rows {
        for column in 0..grid.columns {
            if !grid.walkable(row, column) {
                continue;
            }
            let c = grid.centre(row, column).glam() + Vec3::Z * 0.04;
            let first = positions.len() as u32;
            for (dx, dy) in [(-half, -half), (half, -half), (half, half), (-half, half)] {
                positions.push(bevy_space(c + Vec3::new(dx, dy, 0.0)).to_array());
            }
            indices.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
        }
    }
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_indices(Indices::U32(indices))
}

fn toggle_overlay(keys: Res<ButtonInput<KeyCode>>, mut overlay: Query<&mut Visibility, With<Overlay>>) {
    // Control with it: the game binds F3 alone to SelectPartyMember3 (keymap.gda), Paragon's own key must not take it.
    if keys.just_pressed(KeyCode::F3) && keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        for mut shown in &mut overlay {
            *shown = match *shown {
                Visibility::Hidden => Visibility::Visible,
                _ => Visibility::Hidden,
            };
        }
    }
}

pub(crate) fn click_route(
    ground_click: Res<crate::input::controls::GroundClick>,
    grid: Option<Res<Grid>>,
    mut route: ResMut<Route>,
    // #34: the controlled creature (follow.rs), the hero unless control was switched.
    mut walkers: Query<
        (&Transform, &mut Walker, Option<&crate::scripting::ScriptObject>),
        With<crate::movement::follow::Controlled>,
    >,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    (install, mut cache, talks): (
        Option<Res<Install>>,
        ResMut<crate::scripting::ScriptCache>,
        Option<Res<crate::conversation::dialogue::Talks>>,
    ),
) {
    let Some(grid) = grid else { return };
    // The act button's release on no object (controls.rs): the ground walked to, the pick's point
    // (`MoveCharacterToLocationMessage` 0x0070C9A0 moves only to a non-null record with the can-move flag set).
    let Some(crate::input::controls::Clicked::At(at)) = ground_click.0 else {
        return;
    };
    let (hit, height) = (at.truncate(), Some(at.z));
    // With a creature in the level, a click is where it walks to: as the game's, a move order to the
    // controlled creature, carried out as the scripts' are; none for a dead one. #34: the party's
    // group move (paragon-core's group_move, 0x006389F0): the player's order (the follow leaves
    // it), the other selected members each to its slot about the point, a move under way
    // retargeted in place; what else they were doing hard-cleared by the new move's add behaviour (a cast cut short;
    // commands.gda row 20, issue_move).
    if let Ok((at, mut walker, object)) = walkers.single_mut() {
        if let Some(object) = object {
            if world.0.creature_dead(object.0) {
                return;
            }
            // PlayerSteering::MoveToPoint's two filters (0x00764020: the repeat within 1000 ms and 0.1 m, and the walk's own
            // goal, B+0x30, within 0.1 m) are the core's `group_move`; the click's order received (90) and its training
            // event (1073) the core's `move_click` (0x0070C9A0, 0x0070BE80).
            let ground = |spot: paragon_core::math::Vec3, toward: paragon_core::math::Vec3| {
                crate::movement::follow::free_toward(&grid.0, spot, toward)
            };
            // The group move is asked with run 1 (`move_click`, 0x00764122); whether the walk then runs is the move update's,
            // on a long path only (`runs`, 0x007A9130).
            let point = Vec3::new(hit.x, hit.y, height.unwrap_or(at.translation.z)).core();
            match install.as_ref() {
                Some(install) => {
                    crate::input::controls::order_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                        paragon_core::game::party::follow::move_click(f, point, Some(&ground))
                    })
                }
                // A level shown with no install's scripts: the move alone, its events left to the dispatcher.
                None => paragon_core::game::party::follow::move_click(
                    &mut paragon_core::scripting::commands::Functions::new(&mut world.0),
                    point,
                    Some(&ground),
                ),
            }
            route.start = None;
            return;
        }
        let ground = crate::movement::ground::current();
        match grid.0.find_path(
            at.translation.truncate().core(),
            hit.core(),
            Some(&crate::movement::walkgrid::SceneOf(ground.as_ref())),
            &mut world.0.random,
        ) {
            Some(path) => {
                route.path = path.clone().glam();
                route.start = None;
                walker.path = path;
                walker.next = 1;
            }
            None => info!("no route to {hit:?}"),
        }
        return;
    }
    match route.start.take() {
        None => {
            route.start = Some(hit);
            route.path.clear();
            info!("route from {hit:?}");
        }
        Some(start) => match grid.0.find_path(
            start.core(),
            hit.core(),
            Some(&crate::movement::walkgrid::SceneOf(
                crate::movement::ground::current().as_ref(),
            )),
            &mut world.0.random,
        ) {
            Some(path) => {
                let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
                info!("route to {hit:?}: {} waypoints, {length:.1} m", path.len());
                route.path = path.glam();
            }
            None => info!("no route to {hit:?}"),
        },
    }
}

fn draw_route(route: Res<Route>, mut gizmos: Gizmos) {
    let lift = Vec3::Z * 0.15;
    if let Some(start) = route.start {
        gizmos.sphere(
            Isometry3d::from_translation(bevy_space(start.extend(0.0) + lift)),
            0.25,
            as_stored(Color::srgb(1.0, 0.8, 0.1)),
        );
    }
    gizmos.linestrip(
        route.path.iter().map(|p| bevy_space(*p + lift)),
        as_stored(Color::srgb(1.0, 0.6, 0.1)),
    );
}

/// A transition row's clip for a creature (its node in its graph, its `.gad` and the root motion's totals): none in
/// combat (the combat tree's `Transition` node is empty), none where its trees have no node for the row
/// (`PlayTransition` 0x00A6A300 falls back, `EndTransition` 0x00A6BF70), and none for a clip whose `.gad` moves nothing.
/// INFERRED (#169): such a clip would play without root motion in the game; none of the human tree's ten does.
fn transition_clip(
    motions: &mut ClipMotions,
    install: Option<&Install>,
    performer: Option<&crate::scripting::performer::Performer>,
    tree: Option<&ClipTree>,
    row: i32,
) -> Option<(AnimationNodeIndex, Arc<daolib_sys::Gad>, GadTotals)> {
    let performer = performer.filter(|p| !p.in_combat())?;
    let &(node, _) = performer.clips.get(&row)?;
    let tree = tree?;
    let (gad, totals) = motions.of(&install?.0, tree.appearance, tree.gender, row)?;
    Some((node, gad, totals))
}

/// A transition clip found for a creature: its node, its `.gad` and its totals.
type TransitionClip = (AnimationNodeIndex, Arc<daolib_sys::Gad>, GadTotals);

/// The straight distance from a creature to its path's last point ([`paragon_core::ai::movement::movement_controller::MovementController::distance_to_end`]).
fn distance_to_end(walker: &Walker, at: Vec3) -> f32 {
    walker.distance_to_end(at.core())
}

/// The nodes the move plays as the main clip or beside it: the walk and run cycles, the run's lean pair and the transition
/// clip that ended this frame (a start whose path ended under it, with no stop clip named, leaves it the main clip, played
/// out and held on its last pose).
fn move_nodes(walker: &Walker, ended: Option<AnimationNodeIndex>) -> Vec<AnimationNodeIndex> {
    let lean = walker.run_lean.into_iter().flat_map(|(l, r)| [l, r]);
    [walker.walk, walker.run]
        .into_iter()
        .chain([ended])
        .flatten()
        .chain(lean)
        .collect()
}

/// Whether a move that has ended with no clip held leaves the pause to be played: the main clip is one of the move's own
/// (a cycle that is no longer played, so that the pose would stay where it was), not the pause already nor a clip a command
/// plays (a cast, a scripted animation), which the creature's commands hand back from.
fn hands_back_to_pause(
    main: Option<AnimationNodeIndex>,
    pause: AnimationNodeIndex,
    moves: &[AnimationNodeIndex],
) -> bool {
    main.is_some_and(|m| m != pause && moves.contains(&m))
}

/// `MovementAnimController::ClearTransition` (0x00A6A2B0) for the clip held: with none held (+0x5C 0) nothing is done
/// (0x00A6A2B8). The root motion is reset only when its clip is the held row (0x00A6A2CA; a root motion of another clip, a
/// swing's or a victim's, is left to run), and the held clip's weight fades to 0 over the blend (`AnimBase::SetWeightById`
/// 0x00A5C840 with the blend time +0x50, [`MOVE_BLEND`](crate::scripting::performer::MOVE_BLEND)), by [`ClipSet::let_go`].
/// The clip that is the main one is faded by the play that follows each call here (`PlayTransition` 0x00A6A300, `EnterStop`:
/// [`ClipSet::play_transition`] lets the clip before it go, over the same blend or the left animation's), so `let_go`, which
/// leaves the main clip to that play, is all the fade the other clips need.
fn clear_transition(
    commands: &mut Commands,
    entity: Entity,
    walker: &mut Walker,
    root: &mut Option<Mut<RootMotion>>,
    player: Option<&AnimationPlayer>,
    transitions: Option<&mut ClipSet>,
) {
    let Some(held) = walker.held.take() else {
        return;
    };
    // The root motion's clip is the held row (0x00A6A2C7 loads the animation set's +0xC0, 0x00A6A2CA compares its +0xC with
    // the held row +0x5C: not equal jumps past the reset to the fade).
    if root.as_deref().is_some_and(|r| r.clip_row() == Some(held.row)) {
        commands.entity(entity).remove::<RootMotion>();
        *root = None;
    }
    if let (Some(player), Some(transitions)) = (player, transitions) {
        transitions.let_go(player, held.node, crate::scripting::performer::MOVE_BLEND);
    }
}

/// The clip of a creature's next animation (AnimBase +0x140), whose weight `PlayTransition` (0x00A6A300) reads at 0x00A6A3A9
/// and sets to 0 at 0x00A6A6CE ([`ClipSet::play_transition`]): none for a row the creature has no clip of.
fn next_animation_clip(
    transitions: &ClipSet,
    performer: Option<&crate::scripting::performer::Performer>,
) -> Option<AnimationNodeIndex> {
    let row = transitions.next_animation()?;
    performer?.clips.get(&row).map(|&(node, _)| node)
}

/// The stop clip's row the chooser gives (`GetTransitionClipId` 0x00A69BA0), 0 for none.
fn stop_row_of(walker: &Walker) -> i32 {
    paragon_core::ai::movement::transition::stop_row(walker.stop_row).unwrap_or(0)
}

/// The stop's clip begun (`EnterStop` 0x00A6AD50, mode 8): the clip named, its translation made the distance left (a
/// quarter of its travel at least), at rate 1, with its root motion; the clip named forgotten. With none, the stop ends
/// at once and the pause fades in (`EndTransition`, mode 1). Whether a clip was begun.
fn enter_stop(
    commands: &mut Commands,
    entity: Entity,
    walker: &mut Walker,
    at: &Transform,
    stop: Option<(TransitionClip, f32)>,
    performer: Option<&crate::scripting::performer::Performer>,
    player: Option<&mut AnimationPlayer>,
    transitions: Option<&mut ClipSet>,
) -> bool {
    let row = stop_row_of(walker);
    walker.stop_row = 0;
    let (Some(((node, gad, totals), remaining)), Some(player), Some(transitions)) = (stop, player, transitions) else {
        return false;
    };
    let scale = stop_translation_scale(remaining, totals.travel);
    debug!(
        "stop at {:.3?}: {remaining:.3} m left, travel {:.4}, translation x{scale:.3}",
        at.translation, totals.travel
    );
    commands
        .entity(entity)
        .insert(RootMotion::start(gad, at.translation, walker.orientation, scale, 1.0, 1.0).of_row(row));
    let next = next_animation_clip(transitions, performer);
    transitions.play_transition(player, node, crate::scripting::performer::MOVE_BLEND, next);
    walker.held = Some(Held {
        kind: Kind::Stop,
        row,
        node,
    });
    true
}

/// How far a clip has played, seconds (`AnimBase::GetAnimationTime` 0x00A5F1E0 asks the animation for it): none for a
/// clip the player is not playing.
fn played_seconds(player: Option<&AnimationPlayer>, node: AnimationNodeIndex) -> Option<f32> {
    player?.animation(node).map(|a| a.seek_time())
}

/// The way a start is chosen by: the move direction after this frame's `FollowPath` (the anim input's +0xF0 is the
/// controller's +0x80, `EnterStart` 0x00A6AE30), whose first call on a path takes its aim whole (the waypoint, or the one after
/// it within half a metre), not the raw vector to the next point; the drive's direction where the keys drive it.
fn start_aim(
    walker: &Walker,
    drive: Option<Vec2>,
    here: Vec2,
    points: &[paragon_core::math::Vec2],
    pace: f32,
    ms: i32,
) -> paragon_core::math::Vec3 {
    let aimed = drive.unwrap_or_else(|| {
        aim_along_path(
            here.core(),
            points,
            walker.next,
            0.0,
            pace * ms_seconds(ms),
            walker.move_dir,
        )
        .direction
        .glam()
    });
    aimed.extend(0.0).core()
}

/// The start entered (`EnterStart` 0x00A6AE30, mode 4) toward `aimed` ([`start_aim`]): the clip of the angle between the move
/// direction and the facing (`Vector3::AngleBetween` 0x004D4C90, with no test for a zero one), its side the turn bit
/// (`ComputeMoveFlags` 0x00A6A0B0), played with its root motion, its translation shortened to the distance left; with no clip
/// (a walk, a fight: `PlayTransition` 0x00A6A300 falls to `EndTransition` 0x00A6BF70, mode 2) the cycle, taken up where a
/// clip's `MvmtSetOffset` said. The run's start or the walk's by `IsRunSpeed` (0x00A69C70, called at 0x00A6AEA4) of
/// `target_speed`, the frame's target speed the anim controller's input holds (+0x138: the pace, a follower's catch-up
/// included), not by the run flag. Whether a clip was begun.
fn enter_start(
    commands: &mut Commands,
    entity: Entity,
    walker: &mut Walker,
    at: &Transform,
    aimed: paragon_core::math::Vec3,
    target_speed: f32,
    clip_of: &mut impl FnMut(i32) -> Option<TransitionClip>,
    performer: Option<&crate::scripting::performer::Performer>,
    player: Option<&mut AnimationPlayer>,
    transitions: Option<&mut ClipSet>,
) -> bool {
    let angle = walker.orientation.angle_between(aimed);
    let running = paragon_core::ai::movement::is_run_speed(target_speed, walker.run_speed);
    let (row, yaw_scale) = start_row(angle, turns_left(walker.orientation, aimed), running);
    match (clip_of(row), player, transitions) {
        (Some((node, gad, totals)), Some(player), Some(transitions)) => {
            let scale = start_translation_scale(distance_to_end(walker, at.translation), totals.travel);
            debug!(
                "start row {row} at {:.3?}: angle {angle:.1}, translation x{scale:.3}, yaw x{yaw_scale:.3}",
                at.translation,
            );
            commands
                .entity(entity)
                .insert(RootMotion::start(gad, at.translation, walker.orientation, scale, yaw_scale, 1.0).of_row(row));
            let next = next_animation_clip(transitions, performer);
            transitions.play_transition(player, node, crate::scripting::performer::MOVE_BLEND, next);
            walker.held = Some(Held {
                kind: Kind::Start,
                row,
                node,
            });
            true
        }
        (None, Some(player), Some(transitions)) => {
            if let Some((cycle, rate)) = performer.and_then(|p| p.cycle(walker.running)) {
                let phase = walker.leaf_phase.restart(false, 0.0, 0.0).unwrap_or(0.0);
                transitions
                    .play_movement(player, cycle, crate::scripting::performer::MOVE_BLEND)
                    .repeat()
                    .set_speed(rate)
                    .set_seek_time(phase);
            }
            false
        }
        _ => false,
    }
}

/// The walkers a clip event reaches, with the creature each is.
type EventWalkers<'w, 's> = Query<'w, 's, (&'static mut Walker, Option<&'static crate::scripting::ScriptObject>)>;

/// The walker of the creature raising a clip event, where the event reaches its anim controller
/// (`MovementController::OnAnimEvent` 0x00A631F0, [`paragon_core::ai::movement::on_anim_event`]): a creature not drawn drops it.
fn reached_walker<'a>(
    walkers: &'a mut EventWalkers,
    world: &crate::scripting::ScriptWorld,
    entity: Entity,
) -> Option<Mut<'a, Walker>> {
    let (walker, object) = walkers.get_mut(entity).ok()?;
    object
        .is_some_and(|o| paragon_core::ai::movement::on_anim_event(&world.0, o.0))
        .then_some(walker)
}

/// Each clip's event 25 (`MvmtSetTransition`, `OnAnimEvent` 0x00A6BFA0 case 0x19) names the stop clip to play next
/// (`MovementAnimController` +0x60), as core's `MovementController::on_set_transition` lets the clip raising it: its row
/// found in the creature's trees ([`super::transition::raising_row`], kept once found), 0 for a creature with no tree.
fn set_transitions(
    mut reached: MessageReader<SetTransition>,
    mut walkers: EventWalkers,
    trees: Query<&ClipTree>,
    install: Option<Res<Install>>,
    world: Res<crate::scripting::ScriptWorld>,
    mut rows: Local<std::collections::HashMap<(i32, i32, Arc<str>), i32>>,
) {
    for e in reached.read() {
        let Some(mut walker) = reached_walker(&mut walkers, &world, e.entity) else {
            continue;
        };
        let raising = match (trees.get(e.entity).ok(), install.as_deref()) {
            (Some(tree), Some(install)) => *rows
                .entry((tree.appearance, tree.gender, e.clip.clone()))
                .or_insert_with(|| super::transition::raising_row(&install.0, tree, &e.clip)),
            _ => 0,
        };
        walker.on_set_transition(raising, e.row);
    }
}

/// A start clip's event 23 or 24 (`MvmtLock`, `MvmtUnlock`) sets whether the start is locked (`OnAnimEvent` 0x00A6BFA0,
/// core's `MovementController::on_mvmt_lock`): only as the clip held, the raising clip's file the one the creature's trees
/// give the row held (the transition clips' own lookup, `ClipMotions::of`).
fn set_locks(
    mut reached: MessageReader<MvmtLock>,
    mut walkers: EventWalkers,
    trees: Query<&ClipTree>,
    install: Option<Res<Install>>,
    world: Res<crate::scripting::ScriptWorld>,
) {
    for e in reached.read() {
        let Some(mut walker) = reached_walker(&mut walkers, &world, e.entity) else {
            continue;
        };
        let (Ok(tree), Some(install)) = (trees.get(e.entity), install.as_deref()) else {
            continue;
        };
        walker.on_mvmt_lock(e.locked, |row| {
            install
                .0
                .anim_clip(tree.appearance, tree.gender, row)
                .is_some_and(|file| file.eq_ignore_ascii_case(&e.clip))
        });
    }
}

/// Each clip's event 26 (`MvmtSetOffset`, `OnAnimEvent` 0x00A6BFA0 case 0x1A) sets the phase the walk and run loops next
/// restart at (`MovementAnimController` +0x64), whichever clip raises it.
fn set_offsets(
    mut reached: MessageReader<SetOffset>,
    mut walkers: EventWalkers,
    world: Res<crate::scripting::ScriptWorld>,
) {
    for e in reached.read() {
        if let Some(mut walker) = reached_walker(&mut walkers, &world, e.entity) {
            walker.leaf_phase.set_from_text(&e.text);
        }
    }
}

/// A creature along its path as the engine's movement controller takes one (`MovementController::Update` 0x00A644E0,
/// from `CCCreature::UpdateMovement` 0x006BB890; DAOLib dev/ANIMATION.md, "Movement animation" and "Transition clips"):
/// - its state ([`Motion`]): moving while it has a path, stopping (3) as its path ends, turning (4) when it stands with a
///   facing to turn to, else idle;
/// - its speed eases toward its walking or running speed (apr_base's Game_WalkSpeed, Game_RunSpeed) at 8 m/s², jumps to
///   it when the way turns against the way it was going, and while a start clip plays (`UpdateSpeed` 0x00A635D0); it is
///   0 at once when it stops;
/// - its facing turns by the fast turn (`TurnTowardMovement` 0x00A63B20, [`fast_turn`]) in every state but idle: toward
///   its way, toward the way it was going while it stops, toward the facing asked while it stands turning; a model looks
///   along its +y at a facing of 0;
/// - a run set off from a standstill out of combat plays its start clip (`EnterStart` 0x00A6AE30), begun again for the
///   run's when the target speed turns to a run's in the clip's first quarter second (`UpdateMotion` 0x00A6BD80); a run's
///   path ending plays the stop clip its clips last named (`FollowPath` 0x00A64350, `EnterStop` 0x00A6AD50), forgotten
///   when the move turns between forward and backward (`UpdateMotion`'s head); a standing turn over 30 degrees out of
///   combat plays the turn clip (`EnterTurnInPlace` 0x00A6AFF0): each carried by its root motion
///   (creature/root_motion.rs), which alone places and turns the creature while it holds (0x006BB9CA..0x006BBB55: the
///   controller's place is dropped, and its turn too unless the clip has no turn of its own); a new move cuts a stop or a
///   turn at once (`UpdateMotion` 0x00A6BD80). A walk has none: it sets off with its cycle and stops dead, the pause fading
///   in;
/// - its walk cycle plays at its speed over the speed the cycle covers at its own rate (Game_WalkSpeed over
///   Anim_WalkSpeed, 1 for the humanoids), and stops with it;
/// - its place is its capsule controller's (0x006B6880, 0x006B2220: `Ground::controller_step`, core's movement/controller.rs):
///   the step taken toward its way, stopped or turned by walls, placeables and other creatures, its z the floor the
///   capsule stands on; the grid's height only where the level has no collision; a creature standing with no move or
///   turn is not moved, its z kept (#177);
/// - no creature moves while the world is held (a cutscene): the mover is the creature update's
///   (0x006BB9CA), which the held world does not run (`World::update_held`); a cut's actors move by its tracks.
fn walk(
    mut commands: Commands,
    time: Res<Time>,
    grid: Option<Res<Grid>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut walkers: Query<
        (
            Entity,
            &mut Transform,
            &mut Walker,
            Option<&mut AnimationPlayer>,
            Option<&mut ClipSet>,
            Option<&crate::scripting::performer::Performer>,
            Option<&crate::scripting::ScriptObject>,
            Option<&mut RootMotion>,
            Option<&ClipTree>,
            Option<&crate::creature::update_gate::UpdateGate>,
            Has<crate::movement::follow::Controlled>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
    mut script: ResMut<crate::scripting::ScriptWorld>,
    install: Option<Res<Install>>,
    mut motions: ResMut<ClipMotions>,
    mut camera: Option<ResMut<crate::camera::GameCamera>>,
) {
    let Some(grid) = grid else { return };
    if script.0.world_held() {
        return;
    }
    let data = install
        .as_deref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    let frame_dt = time.delta_secs();
    // Where each drawn creature stands this frame, kept as each walker moves: the obstacles of the walkers after it.
    let mut positions: std::collections::HashMap<u32, paragon_core::math::Vec3> = walkers
        .iter()
        .filter_map(|(_, at, _, _, _, _, object, _, _, _, _)| object.map(|o| (o.0, at.translation.core())))
        .collect();
    for (
        entity,
        mut at,
        mut walker,
        mut player,
        mut transitions,
        performer,
        object,
        mut root,
        tree,
        gate,
        controlled_here,
    ) in &mut walkers
    {
        // `CCCreature::ThrottleUpdate` (0x006A5200): a throttled frame skips the movement controller (slot 0x110 of slot
        // 0x160), a passing one is given all the time since the last (creature/update_gate.rs).
        let Some(gated_dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame_dt) else {
            continue;
        };
        // The controller's time is whole milliseconds, the fraction lost (`CCCreature::UpdateMovement` 0x006BB890, 0x006BB8B0:
        // `ftol(dt x 1000)`): its speed, its turn and its lean take this and no other.
        let ms = controller_ms(gated_dt);
        // The byte +0x74 (`CCCreature::SetVisible`) `SetDesiredFacing` 0x00A638B0 reads with the root-motion clip held.
        let drawn = object.is_some_and(|o| paragon_core::world::objects::scene::controller_drawn(&script.0, o.0));
        // A driven controller steps along its desired direction (`MovementController::Update` 0x00A644E0: `StepPosition` where
        // +0xF4 is set, `FollowPath` where not); the drive has no path.
        let drive = walker.driving().glam();
        let mut moving = walker.next < walker.path.len() || drive.is_some();
        let here = at.translation.truncate();
        // The path's points over the ground, for the follower (`AdvanceAlongPath` 0x00A63F40).
        let points: Vec<paragon_core::math::Vec2> = if drive.is_some() {
            Vec::new()
        } else {
            walker.path.iter().map(|p| p.xy()).collect()
        };
        // #34: its run (speed and cycle) where its move runs and it has one, else its walk.
        let run = walker.running && walker.run.is_some();
        // With a move target in combat (`GetSpeed` 0x00A63120: the combat flag +0xF9 and hasMoveTarget +0xF8) the speed is
        // apr_base's Game_CbtStrFSpeed, else the combat or the exploring one.
        let in_combat = performer.is_some_and(|p| p.in_combat());
        let strafe = if in_combat && walker.move_target.is_some() {
            walker.strafe
        } else {
            None
        };
        let table_speed = match strafe {
            Some(set) => set.speed,
            None if run => walker.run_speed,
            None => walker.walk_speed,
        };
        // The speed wanted (`GetSpeed` 0x00A63120): the table's plus the follow's catch-up (the offset +0xDC, for a follower
        // out of the camera's view, `PartyFollow::SetCatchUp`), times the movement rate effects' multiplier (+0xD4).
        let pace = object.map_or(table_speed, |o| {
            paragon_core::ai::movement::get_speed(&script.0, o.0, table_speed)
        });
        let mut clip_of = |row: i32| transition_clip(&mut motions, install.as_deref(), performer, tree, row);
        // A clip played this frame: its root motion starts from where the creature is now, and the controller's step is
        // dropped (the anim update runs inside the controller's, before the creature update places it: 0x006BBA30).
        let mut began = false;
        // The clip a held transition played, when it ended this frame: the main clip a creature may be left on.
        let mut ended_clip = None;

        // The clip held ended: run out, or cut by a stop of its own (the anim controller's Done, `EndTransition`).
        if let Some(held) = walker.held
            && root.is_none()
        {
            walker.held = None;
            ended_clip = Some(held.node);
            debug!(
                "transition {:?} row {} ended at {:.3?}, facing {:.1}",
                held.kind,
                held.row,
                at.translation,
                walker.facing()
            );
            // The mode the transition ends into (`EndTransition` 0x00A6BF70): a start's the loops, a stop's or a turn's the pause.
            match end_transition(held.kind) {
                // Its run takes up where a clip's MvmtSetOffset said (`StartLeafClips` 0x00A69AD0).
                EndsIn::Motion if walker.motion == Motion::Moving => {
                    if let (Some(p), Some(player), Some(transitions)) =
                        (performer, player.as_deref_mut(), transitions.as_deref_mut())
                        && let Some((cycle, rate)) = p.cycle(walker.running)
                    {
                        let phase = walker.leaf_phase.restart(false, 0.0, 0.0).unwrap_or(0.0);
                        transitions
                            .play_movement(player, cycle, crate::scripting::performer::MOVE_BLEND)
                            .repeat()
                            .set_speed(rate)
                            .set_seek_time(phase);
                    }
                }
                // A path that ended under the start stops now (mode 2 with state 3: mode 8).
                EndsIn::Motion => {
                    if walker.motion == Motion::Stopping {
                        let remaining = distance_to_end(&walker, at.translation);
                        let stop = clip_of(stop_row_of(&walker)).map(|s| (s, remaining));
                        began = enter_stop(
                            &mut commands,
                            entity,
                            &mut walker,
                            &at,
                            stop,
                            performer,
                            player.as_deref_mut(),
                            transitions.as_deref_mut(),
                        );
                    }
                }
                // Back to the pause, unless something else has taken the creature's clip meanwhile.
                EndsIn::Idle => {
                    if walker.motion == Motion::Stopping {
                        walker.end_stop(drawn, false);
                    }
                    if let (Some(p), Some(player), Some(transitions)) =
                        (performer, player.as_deref_mut(), transitions.as_deref_mut())
                        && transitions.main() == Some(held.node)
                    {
                        // `EnterIdle` (0x00A6ABF0): the pause over the movement tree (+0x13C 0, 0x00A6AC81).
                        if let Some(pause) =
                            transitions.enter_idle(player, p.pause, crate::scripting::performer::MOVE_BLEND)
                        {
                            pause.repeat();
                        }
                    }
                }
            }
        }

        // A stop asked from outside ([`Walker::stop`]): the stop clip the last Update named plays now, its distance the -1 of
        // Update's head and so its scale 1 (the controller's remaining distance is not read to reach the anim: INFERRED, #169).
        if std::mem::take(&mut walker.stop_pending) && walker.motion == Motion::Stopping && walker.held.is_none() {
            let stop = clip_of(stop_row_of(&walker)).map(|s| (s, -1.0));
            began |= enter_stop(
                &mut commands,
                entity,
                &mut walker,
                &at,
                stop,
                performer,
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            );
        }

        // A new move cuts a stop or a turn at once: its clip and its root motion (`UpdateMotion` from mode 8 or 0x10 to
        // the start, `PlayTransition`'s reset of the clip held, 0x00A6A2B0).
        if moving && matches!(walker.motion, Motion::Stopping | Motion::Turning) {
            clear_transition(
                &mut commands,
                entity,
                &mut walker,
                &mut root,
                player.as_deref(),
                transitions.as_deref_mut(),
            );
            walker.set_state(Motion::Idle);
        }

        // The anim controller in mode 4, a start clip held from an earlier frame, as `UpdateMotion` (0x00A6BD80) finds it this
        // frame: only from that mode is the start begun again below (a start set off this frame took the mode-1 branch).
        let start_held = walker.motion == Motion::Moving && walker.held.is_some_and(|h| h.kind == Kind::Start);

        // Setting off (`UpdateMotion`'s mode 4, `EnterStart`): the stop clip named is forgotten; a run out of combat plays
        // its start by the angle to its way, the creature's speed at once at its run's; else (a walk, a fight) its cycle.
        if moving && walker.motion == Motion::Idle {
            walker.set_off();
            let aimed = start_aim(&walker, drive, here, &points, pace, ms);
            began |= enter_start(
                &mut commands,
                entity,
                &mut walker,
                &at,
                aimed,
                pace,
                &mut clip_of,
                performer,
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            );
        }

        // A standing turn (state 4, `SetDesiredFacing` 0x00A638B0, `paragon_core::ai::movement::set_desired_facing`: the angle
        // over 0.999999 degrees, the controller idle and not drawn with a root-motion clip held): out of combat, over 30
        // degrees, its turn clip at a rate that makes it last angle / 120 s, its turn made the angle. The facing asked is
        // held until the controller is idle and free to take it (the walker asks again each frame where the exe's callers
        // ask on their own steps); once faced it is dropped.
        if !moving && walker.motion == Motion::Idle {
            let held_clip = root.as_deref().is_some_and(RootMotion::is_root_motion_clip_held);
            // `EnterTurnInPlace` (0x00A6AFF0): the angle and side of the desired facing the ask wrote.
            if let Some(turn) = walker.ask_turn(drawn, held_clip) {
                let degrees = turn.degrees;
                if let Some(row) = turn_row(degrees, turn.left)
                    && let (Some((node, gad, _)), Some(player), Some(transitions)) =
                        (clip_of(row), player.as_deref_mut(), transitions.as_deref_mut())
                {
                    // The rate and yaw scale core's `enter_turn_in_place` gives of the clip's gob track; the combat byte
                    // (+0x6C) the combat tree's, as the anim controller's input below takes it.
                    let TurnClip { rate, yaw_scale } = enter_turn_in_place(
                        &crate::creature::root_motion::GadClip(gad.clone()),
                        degrees,
                        in_combat && walker.strafe.is_some(),
                    );
                    debug!("turn row {row}: {degrees:.1} degrees, rate {rate:.3}, yaw x{yaw_scale:.3}");
                    commands.entity(entity).insert(
                        RootMotion::start(gad, at.translation, walker.orientation, 1.0, yaw_scale, rate).of_row(row),
                    );
                    let next = next_animation_clip(transitions, performer);
                    transitions
                        .play_transition(player, node, crate::scripting::performer::MOVE_BLEND, next)
                        .set_speed(rate);
                    walker.held = Some(Held {
                        kind: Kind::Turn,
                        row,
                        node,
                    });
                    began = true;
                }
            }
        }

        // The speed: toward the walking (or running) speed while there is a way to go; at once while a start clip plays;
        // 0 at once when it stops or stands. A mover in state 1 whose path was dropped by a retarget (`StopMovement(false)`,
        // 0x006A9430, flag 3 of the move update 0x007A9130) has no way to go for the updates its new search takes: the
        // controller's Update (0x00A644E0) calls FollowPath, which calls UpdateSpeed (0x00A635D0), only with a path
        // point, so the speed it had is kept and the new path goes on from it, not from a standstill.
        let starting = walker.held.is_some_and(|h| h.kind == Kind::Start);
        // `FollowPath` (0x00A64350) asks its anim controller (+0x74: a creature with an animation player) for the stop's guard
        // (`StopTriggerGuard` 0x00A6ACF0) and the stop clip's travel left (`StopClipTravelLeft` 0x00A636B0) before it calls
        // `UpdateSpeed`, so with the speed the last frame left.
        let following = moving && walker.motion == Motion::Moving && drive.is_none();
        let (guard, travel_left) = match (following, install.as_deref(), player.as_deref()) {
            (true, Some(install), Some(anim)) => (
                Some(stop_trigger_guard(&install.0, tree, in_combat, &walker)),
                stop_clip_travel_left(&install.0, tree, in_combat, &walker, Some(anim)),
            ),
            _ => (None, 0.0),
        };
        // `UpdateSpeed` (0x00A635D0), before this frame's step sets the move direction and the desired facing: the dot of last
        // frame's two, which the drive and the follower give one vector, is 1, so a reversal (W then S) changes no speed.
        walker.step_speed(moving, pace, ms, starting);
        // The target speed given to the anim controller (`PushAnimInput` 0x00A63520 -> `SetInput` 0x00A6B180), last frame's
        // kept beside it.
        let previous_target = walker.push_anim_target();
        // A start under way begun again for a run (`UpdateMotion` 0x00A6BD80, 0x00A6BDB1..0x00A6BDF5): the start clip played
        // less than a quarter second and the target speed a run's this frame but not the last, as a walk set off and turned
        // to a run at once. `UpdateMotion` runs only with a motion bit in the flags (`Update` 0x00A6BF00): with the start held
        // in state 1 or 2 the speed is the target at once (`UpdateSpeed` 0x00A635D0 in mode 4), a run's above 0, and the slope
        // factor at least 0.35 (`slope_factor`), so `ComputeMoveFlags` (0x00A6A0B0) sets the forward or backward bit (a strafe,
        // +0x6F, holds no start: `EnterStart` ends it at once). `SetMode(4, 0)` from mode 4: `PlayTransition` (0x00A6A300)
        // clears the clip held (`ClearTransition` 0x00A6A2B0), `OnEnterStartMode` (0x00A6B710) forgets the stop clip named
        // and the loops' phase, and `EnterStart` (0x00A6AE30) takes the run's start by this frame's way.
        if start_held
            && let Some(held) = walker.held.filter(|h| h.kind == Kind::Start)
            && restarts_start(
                paragon_core::animation::animation_time_ms(played_seconds(player.as_deref(), held.node)),
                previous_target,
                walker.anim_target_speed,
                walker.run_speed,
            )
        {
            debug!("start row {} begun again for a run at {:.3?}", held.row, at.translation);
            clear_transition(
                &mut commands,
                entity,
                &mut walker,
                &mut root,
                player.as_deref(),
                transitions.as_deref_mut(),
            );
            walker.enter_start_mode();
            let aimed = start_aim(&walker, drive, here, &points, pace, ms);
            began |= enter_start(
                &mut commands,
                entity,
                &mut walker,
                &at,
                aimed,
                pace,
                &mut clip_of,
                performer,
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            );
        }
        // A run out of combat climbs slower: `MovementController::SlopeFactor` 0x00A63450 (from `FollowPath` 0x00A64350, or
        // `StepPosition` 0x00A63D50) is the ground's slope under its facing, its step and the speed the animation is given times
        // it (core's `MovementController::slope_factor`: reset to 1 at each call and cut only in state 2 out of combat); a frame
        // the controller does not step in leaves the last (`PushAnimInput` 0x00A63520 multiplies the speed by it whatever the
        // state).
        let slope_kept = walker.slope;
        // `StepLength` (0x00A63100) of the speed `UpdateSpeed` has just set, and `SlopeFactor`'s answer for it: the step.
        let length = step_length(walker.speed, ms);
        let step = if moving && walker.motion == Motion::Moving {
            let normal = ground
                .as_deref()
                .and_then(|g| g.ground_height(at.translation.to_array()))
                .map_or(Vec3::Z, |hit| Vec3::from_array(hit.normal));
            // `FollowPath`'s heading is the creature's facing; `StepPosition`'s the desired direction it steps along.
            let heading = drive.unwrap_or_else(|| walker.orientation.xy().glam());
            walker.slope_factor(length, normal.core(), heading.extend(0.0).core(), in_combat)
        } else {
            length
        };
        let slope = walker.slope.unwrap_or(1.0);
        // The combat tree's (the anim controller's combat byte +0x6C): its run is not the exploring tree's.
        let combat =
            performer.is_some_and(|p| p.exploring.as_ref().and_then(|s| s.run).map(|(node, _)| node) != walker.run);

        // The step along the way, toward its next waypoint: the movement controller's target for the frame, which the
        // creature's controller then moves it toward (0x006B6880); the stop's band tested first (`FollowPath`), against
        // the straight distance left before the step.
        let mut stopped = false;
        let (next, reaches) = if moving && walker.motion == Motion::Moving {
            match drive {
                // `StepPosition` (0x00A63D50, core's `step_position`): the position moves by `StepLength` (0x00A63100: speed x
                // the frame's ms x 0.001) times `SlopeFactor` (0x00A63450, `slope_factor`, called with the desired direction,
                // +0x80, as its heading) along the desired direction; no waypoint is reached, and what the step meets (a wall,
                // a creature) is the capsule controller's below. With a move target the desired facing is `SetDesiredFacing`'s
                // (0x00A638B0) of the direction to it from the position stepped to (`DirectionToTarget` 0x00A63770).
                Some(direction) => {
                    let z = at.translation.z;
                    let move_target = walker.move_target;
                    let stepped = step_position(here.core(), direction.core(), step, |position| {
                        move_target.map(|target| {
                            let from = position.extend(z);
                            let f = paragon_core::scripting::commands::Functions::new(
                                &mut script.bypass_change_detection().0,
                            );
                            paragon_core::ai::strafe::direction_to_target(
                                from,
                                paragon_core::ai::strafe::aim_point(&f, target, from),
                            )
                        })
                    });
                    if let Some(facing) = stepped.desired_facing {
                        walker.desired_facing = facing.extend(0.0);
                    }
                    (stepped.position.glam(), false)
                }
                // `FollowPath` (0x00A64350, core's `follow_path`): the stop's band first; then, while there is a distance left,
                // `AdvanceAlongPath` (0x00A63F40) steps along the path by `StepLength` times the slope factor and gives the
                // direction, blended into the last one; its normalised copy is the move direction (+0x80), and the desired
                // facing is `SetDesiredFacing`'s (0x00A638B0) of the direction to the move target where the controller has one
                // (`DirectionToTarget` 0x00A63770), else of the direction. A path new to the follower (its first call, which
                // only a frame that steps makes) takes its aim whole.
                None => {
                    let first = walker.path.first().copied();
                    let fresh = walker.followed != first;
                    let from = at.translation.core();
                    let target_direction = walker.move_target.map(|target| {
                        let f =
                            paragon_core::scripting::commands::Functions::new(&mut script.bypass_change_detection().0);
                        paragon_core::ai::strafe::direction_to_target(
                            from,
                            paragon_core::ai::strafe::aim_point(&f, target, from),
                        )
                    });
                    let follow = follow_path(FollowPathInput {
                        remaining: distance_to_end(&walker, at.translation),
                        guard,
                        travel_left,
                        here: here.core(),
                        path: &points,
                        next: walker.next,
                        // The path's stop radius (`MovementPath` +0x90): no writer is known, the exe's object is not cleared
                        // (core's `aim_along_path`).
                        stop_radius: 0.0,
                        step: length,
                        slope,
                        previous: walker.move_dir,
                        fresh: fresh || walker.move_dir == paragon_core::math::Vec2::ZERO,
                        target_direction,
                    });
                    stopped = follow.stop;
                    match follow.step {
                        Some(followed) => {
                            walker.followed = first;
                            walker.move_dir = followed.move_dir;
                            walker.desired_facing = followed.desired_facing.extend(0.0);
                            // `SlopeFactor` (0x00A63450) leaves 1 on the frame the band stopped the controller.
                            walker.slope = Some(followed.slope);
                            (followed.position.glam(), followed.passed)
                        }
                        // `SlopeFactor` is not called: the factor of the last frame that stepped stays.
                        None => {
                            walker.slope = slope_kept;
                            (here, false)
                        }
                    }
                }
            }
        } else {
            (here, false)
        };
        if moving && walker.motion == Motion::Moving && drive.is_none() {
            let remaining = distance_to_end(&walker, at.translation);
            let stop = clip_of(stop_row_of(&walker));
            // `SetState(3)`: by the stop's band (0x00A643E6) or by `AdvanceAlongPath`'s done (0x00A644B4), whether or not a
            // waypoint was passed.
            if stopped {
                // State 3: the path done, speed 0, the heading kept for the fast turn. A start clip under way is let end
                // first while it is locked (its event 23, `MvmtLock`, until its 24 keeps mode 4 from the stop, `UpdateNoMotion`
                // 0x00A6BCC0); one not locked is cut for the stop below.
                walker.stop_at_end();
                if !starting {
                    began |= enter_stop(
                        &mut commands,
                        entity,
                        &mut walker,
                        &at,
                        stop.map(|s| (s, remaining)),
                        performer,
                        player.as_deref_mut(),
                        transitions.as_deref_mut(),
                    );
                }
                // With a clip its root motion carries the creature the rest of the way; without one the controller's
                // own step puts it at the path's end (`AdvanceAlongPath` 0x00A63F40).
                if began || starting {
                    walker.finish_path();
                }
                moving = walker.next < walker.path.len();
            }
        }

        // The anim controller's `UpdateNoMotion` (0x00A6BCC0, core's `MovementController::update_no_motion`) where its `Update`
        // (0x00A6BF00) finds no motion bit: in states 0 and 3, which give no move flags (`anim_move_flags`), with an anim
        // controller (an animation player, as `update_anim_controller` asks). Its standing turn is the ask above, its fade
        // `set_move_weights` below and its stop from the loops the stop entered above; the transitions it ends are here.
        let no_motion = (player.is_some() && matches!(walker.motion, Motion::Idle | Motion::Stopping))
            .then(|| walker.update_no_motion(in_combat && walker.strafe.is_some(), &MoveFlags::NONE));
        let cut = walker.held;
        // A start clip (mode 4) the controller no longer moves under falls to a stop unless the clip has locked it (`+0x6E`
        // set by event 23 until event 24): the start is cut where the creature is and the stop clip played (`SetMode(8)` ->
        // `EnterStop` 0x00A6AD50, from mode 4). A tap of a key shorter than the clip's first moments is a stop, not a whole
        // start.
        if no_motion == Some(NoMotion::Stop) && cut.is_some_and(|h| h.kind == Kind::Start) && root.is_some() {
            clear_transition(
                &mut commands,
                entity,
                &mut walker,
                &mut root,
                player.as_deref(),
                transitions.as_deref_mut(),
            );
            let remaining = distance_to_end(&walker, at.translation);
            let stop = clip_of(stop_row_of(&walker)).map(|s| (s, remaining));
            began |= enter_stop(
                &mut commands,
                entity,
                &mut walker,
                &at,
                stop,
                performer,
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            );
            walker.finish_path();
            moving = false;
        }
        // A stop or turn clip (mode 8 or 0x10) held while the controller has gone to state 0 (a walk dropped, a turn's command
        // ended, a creature not drawn that ended its stop or turn at once) is let go for the pause (`SetMode(1)`:
        // `OnEnterIdleMode` 0x00A6B6C0, `ClearTransition` 0x00A6A2B0 then `EnterIdle` 0x00A6ABF0, whose pause plays only over
        // the movement's own clip).
        if no_motion == Some(NoMotion::Idle)
            && let Some(held) = cut.filter(|h| matches!(h.kind, Kind::Stop | Kind::Turn))
        {
            clear_transition(
                &mut commands,
                entity,
                &mut walker,
                &mut root,
                player.as_deref(),
                transitions.as_deref_mut(),
            );
            if let (Some(p), Some(player), Some(transitions)) =
                (performer, player.as_deref_mut(), transitions.as_deref_mut())
                && transitions.main() == Some(held.node)
                && let Some(pause) = transitions.enter_idle(player, p.pause, crate::scripting::performer::MOVE_BLEND)
            {
                pause.repeat();
            }
        }

        // The facing, by the fast turn in every state but idle: toward the way, toward the way it was going while it
        // stops, toward the facing asked while it turns. While a clip holds the creature, the turn is handed to its root
        // motion (used where the clip has no turn of its own).
        let aim = walker.move_target.filter(|_| strafe.is_some()).map(|target| {
            let f = paragon_core::scripting::commands::Functions::new(&mut script.bypass_change_detection().0);
            // The frame's position, which the step has written its target to before the turn is called with the frame
            // (`StepPosition` 0x00A63DD1 then 0x00A63DF4, `FollowPath` 0x00A64476 then 0x00A644C4); a frame with no step has
            // the creature's.
            let from = next.extend(at.translation.z).core();
            paragon_core::ai::strafe::direction_to_target(from, paragon_core::ai::strafe::aim_point(&f, target, from))
        });
        // `TurnTowardMovement` (0x00A63B20) with a move target faces `DirectionToTarget` (0x00A63770: the target's strike point
        // from the frame's position), whichever way it steps; else the desired facing (+0x8C), which `FollowPath` set from the
        // blended heading, the drive from its facing and the standing ask from the facing asked.
        let toward = walker.turn_target(aim);
        let held_now = root.is_some() || began;
        if let Some(target) = toward {
            let turned = fast_turn(walker.orientation, target, ms);
            match root.as_deref_mut().filter(|r| r.is_root_motion_clip_held()) {
                // `UpdateMovement` (0x006BB890): with a root-motion clip held (0x006BBA22) the controller's turn goes to the
                // root motion where the clip has no turn of its own (`HasGobYaw` 0x006BBA83, `AddRotation` 0x006BBB2A), the turn
                // as an angle, the shorter way.
                Some(root) => root.turn_by(paragon_core::math::angle::wrap_degrees(
                    turned.to_angle() - walker.facing(),
                    -paragon_core::math::angle::HALF_TURN,
                    paragon_core::math::angle::HALF_TURN,
                )),
                // None held (none, or a lunge's): the controller's frame is the creature's orientation (`SetOrientation`
                // 0x00694CE0, called at 0x006BBA45).
                None if !began => {
                    walker.orientation = turned;
                    at.rotation = crate::vector::yaw_rotation(walker.orientation);
                }
                None => {}
            }
        } else if !moving
            && matches!(walker.motion, Motion::Idle | Motion::Moving)
            && !held_now
            && object.is_some_and(|o| !script.0.is_frozen(o.0))
        {
            // A facing set at once while it stands, or while its walk is done and the state not yet (an attacker's turn to its
            // target, attack.rs), is drawn too.
            let facing = crate::vector::yaw_rotation(walker.orientation);
            if at.rotation.angle_between(facing) > 1e-3 {
                at.rotation = facing;
            }
        }
        // A standing turn ends once faced, its clip done or the creature not drawn (`MovementController::Update`,
        // 0x00A645B3..0x00A645FD). A clip begun this frame holds its root motion from the next.
        let root_clip_held = began || root.as_deref().is_some_and(RootMotion::is_root_motion_clip_held);
        walker.end_turn_when_faced(drawn, root_clip_held);
        // A stop ends once the anim controller has left its stop (mode 8, state 3 to 0), at once for a creature not drawn
        // (`MovementController::Update` 0x00A64575..0x00A645A1). Its `SetDesiredFacing` (0x00A645A1) makes its own test of the
        // root-motion clip held (0x00A6397A..0x00A63987): another clip's (a swing's) holds the turn off.
        let transition_held = walker.held.is_some() || began;
        if walker.stop_over(drawn, transition_held) {
            walker.end_stop(drawn, root_clip_held);
            // The controller's mode 1 (`EndTransition` 0x00A6BF70, `0xA6BCC0`: a stop with no clip is a crossfade to the idle,
            // the Motion tree to 0 and the base idle back to 1) is the controller's own, whoever moved the creature: a
            // follower's follow has no command whose arrival would play the pause.
            if let (Some(pause), Some(player), Some(clips)) = (
                performer.map(|p| p.pause).or(walker.pause),
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            ) && hands_back_to_pause(clips.main(), pause, &move_nodes(&walker, ended_clip))
            {
                // `EnterIdle` (0x00A6ABF0): the pause over the movement tree (+0x13C 0, 0x00A6AC81).
                if let Some(pause) = clips.enter_idle(player, pause, crate::scripting::performer::MOVE_BLEND) {
                    pause.repeat();
                }
            }
        }

        // Entering idle or stop resets the run's lean controller (0x00A6ABF0, 0x00A6AD50 call 0x00A6E200).
        if matches!(walker.motion, Motion::Idle | Motion::Stopping) {
            walker.lean.reset();
        }

        // The capsule is moved only while the movement controller has a state (#177): the creature
        // update calls the controller 0x00A644E0 (at 0x006BB9CA) and moves the capsule (0x006B6880, at
        // 0x006BBA39) only when it answers true, and it answers false in state 0 (its +0xF0), a
        // creature with no move or turn. A creature standing so keeps its z as placed or loaded.
        let controlled = walker.controlled(moving);
        // `CCCreature::UpdateMovement` (0x006BB890) tells the camera rig of the controlled creature's walk: the controller
        // answering false (state 0 with its anim controller still active) clears the trail, answering true with path points
        // and not driven (+0xB24) starts its half second's countdown (camera trail, `paragon_core::camera::Trail`).
        if controlled_here && let Some(camera) = camera.as_deref_mut() {
            if controlled {
                if !walker.path.is_empty() && !walker.driven {
                    camera.rig.trail.arm();
                }
            } else if walker.held.is_some() {
                camera.rig.trail.clear();
            }
        }
        // What the snap's search reads (`MovementController::IsMoving` 0x00A630E0, World::moving): kept without waking what
        // watches the world. A way given and not yet stepped counts, as it does for `controlled`: the exe's state is set
        // as the way is given.
        if let Some(object) = object {
            let world = &mut script.bypass_change_detection().0;
            if moving || walker.is_moving(world.movement_enabled(object.0), drawn) {
                world.moving.insert(object.0);
            } else {
                world.moving.remove(&object.0);
                world.move_direction.remove(&object.0);
            }
        }
        let cycle = if run { walker.run } else { walker.walk };

        // The move flags (`ComputeMoveFlags` 0x00A6A0B0) of the anim controller's input (`PushAnimInput` 0x00A63520, each frame
        // after the controller's step, whatever clip plays): the turn bits are on while the desired facing is not the facing;
        // the strafe's bits and weight come with a move target in combat (+0x6F). The input's height is kept for the next
        // frame's (`SetInput` 0x00A6B180). The input pushed and the anim controller's `Update` (0x00A6BF00) run by core's
        // `update_anim_controller` (`UpdateAnimController` 0x00A63CE0): a creature with no animation player has no anim
        // controller, and nothing is pushed or updated. The anim controller's combat byte (+0x6C) is the combat tree's: in
        // combat with the strafe clips.
        let combat_tree = in_combat && walker.strafe.is_some();
        let input = walker.update_anim_controller(player.is_some(), at.translation.z, combat_tree);
        let flags = input.as_ref().map(compute_move_flags);

        // The walk and run cycles (animmove, the engine's movement tree): both play at one rate
        // from the speed, and weigh in by it: the run as speed over Game_RunSpeed once the speed is
        // past the walk speed, the walk as the rest, so a creature accelerating passes through the
        // two. The pause stops while they play; a start clip holds them back until it ends. The cycles weighed by the tree's
        // weights are recorded afresh each frame the controller runs.
        walker.move_shares.clear();
        if let (Some(mut player), Some((input, flags))) = (
            player.filter(|_| !walker.held.is_some_and(|h| h.kind == Kind::Start)),
            input.zip(flags),
        ) {
            // The speed the anim controller's readers take is the input's (+0x134, as `PushAnimInput` 0x00A63520 gave it
            // after the controller's step: the speed and the slope factor as the step left them).
            let anim_speed = input.speed;
            // The combat movement tree's strafe leaves weigh by the angle between the move direction and the facing while a
            // move target holds (`ComputeMoveFlags` 0x00A6A0B0, `UpdateStrafeWeights` 0x00A6B9B0, `UpdatePlayRate` 0x00A6B5D0:
            // the rate is the speed over Anim_CbtStrFSpeed); the run and walk cycles are let go.
            let strafing = strafe.is_some() && walker.speed > 0.01;
            let walking = walker.speed > 0.01 && cycle.is_some() && strafe.is_none();
            let rate = move_rate(
                anim_speed,
                (walker.walk_speed, walker.clip_speed),
                (walker.run_speed, walker.run_clip_speed),
            );
            // A cycle the set is fading out (the main clip a transition clip took over from, `ClipSet::play`) is left to fade over
            // the blend, not stopped with the speed: the controller fades `Motion` out at its blend while the `Transition` clip
            // fades in (0x00A6B6C0, DAOLib dev/ANIMATION.md "Movement animation"), so a stop clip's first frames are drawn over
            // the stride, not over a bare pose.
            let fading =
                |node: AnimationNodeIndex, clips: Option<&ClipSet>| clips.is_some_and(|c| c.is_releasing(node));
            // The weights follow the speed, not the run flag (`UpdateMotionWeights` 0x00A6B7A0: Run = `ComputeRunBlend` of the
            // speed, Walk the rest): a run that drops to a walk (state 2 to 1) slows at 8 m/s^2 and its run cycle fades out over
            // the slowdown, the walk's fading in, not a pop. In combat the tree's one run leaf takes all (blend 1) whatever the
            // flag, which the old rule kept.
            // `UpdateMotionWeights` (0x00A6B7A0, `paragon_core::ai::movement::motion::update_motion_weights`): `paramRun` the run blend of
            // the speed and the flags (0 while backward); for a forward move out of combat `walkf` and `runf` 1 - |lean| and the
            // lean's sides, each set by name beside `paramRun` (Paragon's shares weigh the lean's by the run's weight).
            // `ComputeRunLean` (0x00A6A9A0, core's `compute_run_lean`) answers with the lean controller only out of combat, with
            // both lean clips, at the run speed (`IsRunSpeed` 0x00A69C70 of the animation's speed, the slope's cut included) and
            // with no strafe bit, else 0; the lean is also reset on entering idle and stop (EnterIdle 0x00A6ABF0, 0x00A6AD50).
            let lean_clips = walker.run_lean.is_some();
            let (walk_speed, run_speed) = (walker.walk_speed, walker.run_speed);
            let heading = walker.orientation.xy();
            let lean = &mut walker.lean;
            let set = paragon_core::ai::movement::motion::update_motion_weights(
                &flags,
                combat,
                anim_speed,
                walk_speed,
                run_speed,
                || {
                    paragon_core::ai::movement::motion::compute_run_lean(
                        lean,
                        lean_clips,
                        combat,
                        &flags,
                        (anim_speed, run_speed),
                        ms,
                        heading,
                    )
                },
            );
            if set.reset_lean {
                walker.lean.reset();
            }
            // In combat the tree's one run leaf takes all (blend 1) whatever the flag; a creature with a walk alone walks.
            let blended =
                walker.walk.is_some() && walker.run.is_some() && walker.walk != walker.run && (run || !combat);
            let run_target = if flags.backward || blended || run { set.run } else { 1.0 };
            // The controller's `SetNodeWeight`s at 4 a second (blend 4.0, 0x00ADEF1C; core's `MoveTweens`), each a tween the
            // tree steps every frame (`step_move_weights`): a lean collapsing or a run dropping to a walk fades over the quarter
            // second, its clip playing on while it has weight. A weight not set this frame (a move not forward sets no `runf`;
            // one in combat no lean) goes on to the target it last had. A creature not walking sets none (a stop, mode 8); idle
            // with the tree faded zeroes them (`DeactivateWhenFaded` 0x00A69DF0), and the next walk begins at its targets.
            walker.set_move_weights(walking, run_target, set.run_forward, set.run_lean);
            // The weights as the tree has them now, before this frame's step: a clip is played while its weight or the one
            // it was just given is above 0.
            let now = walker
                .weights
                .as_ref()
                .map(paragon_core::ai::movement::MoveTweens::weights)
                .unwrap_or_default();
            let (left_target, right_target) = set.run_lean.unwrap_or((0.0, 0.0));
            // The cycles' shares (they total 1 while leaning) are the tree's weights after its step, which
            // `step_move_weights` gives the clip set from what is recorded here. The clip set weighs the others relative to
            // the main clip's, which the fades leave what they leave (ClipSet::set_shares; the exe's own weights are
            // absolute; review of #368, finding 2). The strafe's leaves are not the tree's tweens and go in as they are.
            let mut shares: Vec<(AnimationNodeIndex, f32)> = Vec::new();
            let mut phase: Option<f32> = None;
            // The loops still playing when the creature no longer walks: the group `StopLeafClips` (0x00A69AA0) stops. A loop
            // out of weight while the creature walks on is only stopped: the exe plays it on at no weight and calls no
            // `StopClipGroup`, so its sounds are kept.
            let mut leaves: Vec<AnimationNodeIndex> = Vec::new();
            if let Some((left_node, right_node)) = walker.run_lean {
                for (node, weight, share) in [
                    (left_node, now.left.max(left_target), MoveShare::LeanLeft),
                    (right_node, now.right.max(right_target), MoveShare::LeanRight),
                ] {
                    if walking && weight > 0.0 {
                        if !player.is_playing_animation(node) {
                            player.play(node).repeat();
                        }
                        if let Some(active) = player.animation_mut(node) {
                            active.set_speed(rate);
                            walker.move_shares.push((node, share));
                        }
                    } else if player.is_playing_animation(node) && !fading(node, transitions.as_deref()) {
                        if walking {
                            player.stop(node);
                        } else if !leaves.contains(&node) {
                            leaves.push(node);
                        }
                    }
                }
            }
            let run_weight = now.run.max(run_target);
            for (node, share) in [(walker.walk, MoveShare::Walk { blended }), (walker.run, MoveShare::Run)] {
                let Some(node) = node else { continue };
                let wanted = walking
                    && (Some(node) == cycle || (blended && (Some(node) != walker.run || run || run_weight > 0.0)));
                if wanted {
                    if !player.is_playing_animation(node) {
                        // The loops restart together, at the phase a clip's event 26 left (`StartLeafClips` 0x00A69AD0).
                        let at =
                            *phase.get_or_insert_with(|| walker.leaf_phase.restart(false, 0.0, 0.0).unwrap_or(0.0));
                        player.play(node).repeat().set_seek_time(at);
                    }
                    if let Some(active) = player.animation_mut(node) {
                        active.set_speed(rate);
                        walker.move_shares.push((node, share));
                    }
                } else if player.is_playing_animation(node) && !fading(node, transitions.as_deref()) {
                    if walking {
                        player.stop(node);
                    } else if !leaves.contains(&node) {
                        leaves.push(node);
                    }
                }
            }
            // The movement over, its loops stop together as `StopLeafClips` (0x00A69AA0) stops the tree's leaves, the sounds
            // their events kept let go (`StopClipGroup` 0x00A60740).
            if !leaves.is_empty() {
                match transitions.as_deref_mut() {
                    Some(clips) => clips.stop_clip_group(&mut player, &leaves),
                    None => {
                        for &node in &leaves {
                            player.stop(node);
                        }
                    }
                }
            }
            if let Some(set) = walker.strafe {
                // `UpdateStrafeWeights` (0x00A6B9B0) reads the flags' strafe bits and weight (`ComputeMoveFlags` 0x00A6A0B0: the
                // angle between the move direction, +0xF0, and the facing).
                let weights = paragon_core::ai::strafe::weights(flags.strafe());
                // `UpdatePlayRate` (0x00A6B5D0) with the strafe byte set: `ComputePlayRate` (0x00A6AA70) of the input's speed
                // over Anim_CbtStrFSpeed (+0x28, 0x00A6AA7F), its two speeds the one combat speed (+0x38) and so no span.
                let strafe_pair = (set.speed, set.clip_speed);
                let strafe_rate = move_rate(anim_speed, strafe_pair, strafe_pair);
                if strafing && let Some(clips) = transitions.as_deref_mut() {
                    // The first leaf is the main clip: the others weigh against it (`ClipSet`'s shares).
                    if clips.main() != Some(set.nodes[0]) {
                        clips
                            .play_movement(&mut player, set.nodes[0], crate::scripting::performer::MOVE_BLEND)
                            .repeat();
                    }
                }
                for (i, (&node, weight)) in set.nodes.iter().zip(weights).enumerate() {
                    if strafing && (weight > 0.0 || i == 0) {
                        if !player.is_playing_animation(node) {
                            player.play(node).repeat();
                        }
                        if let Some(active) = player.animation_mut(node) {
                            active.set_speed(strafe_rate);
                            shares.push((node, weight));
                        }
                    } else if player.is_playing_animation(node) && !fading(node, transitions.as_deref()) {
                        // Out of the strafe: the controller fades the tree's leaves out at its blend as the movement
                        // tree's are (0x00A6B6C0; `ClipSet::let_go`, as a stop clip's play lets the stride go), the main
                        // clip back to the cycle that moves it, the others let go beside it.
                        if let Some(clips) = transitions.as_deref_mut() {
                            if i == 0
                                && clips.main() == Some(node)
                                && let Some(cycle) = cycle
                            {
                                clips
                                    .play_movement(&mut player, cycle, crate::scripting::performer::MOVE_BLEND)
                                    .repeat()
                                    .set_speed(rate);
                            } else {
                                clips.let_go(&player, node, crate::scripting::performer::MOVE_BLEND);
                            }
                        } else {
                            player.stop(node);
                        }
                    }
                }
            }
            // The pause stops while walking. A creature that carries out commands (the hero) has
            // its pause back from them, not from here: its cast, its swing, its stance are not to be
            // stood over by the pause.
            if let Some(pause) = walker.pause {
                if walking || strafing {
                    player.stop(pause);
                } else if performer.is_none() && !player.is_playing_animation(pause) {
                    player.play(pause).repeat();
                }
            }
            if let Some(clips) = transitions.as_deref_mut() {
                clips.set_shares(&shares);
            }
        }

        // Passed where [`follow`] says, whatever the controller made of the step (a clip's root motion too).
        // `AdvanceWaypoint` (0x00A63E10) moves the index on and at the last waypoint refuses (0x00A63E4A); the refusal is the
        // path's end (`AdvanceAlongPath` answers `done` at the last waypoint), which this walker marks by its index
        // past the path.
        if reaches {
            walker.pass_waypoint();
        }
        // A clip holds the creature: its root motion places it, not the controller.
        if !controlled || held_now {
            continue;
        }
        let feet = match (&ground, object) {
            // Its controller (0x006B1ED0's capsule, by its appearance and whether it is in the active party): walls,
            // placeables and the other creatures stop it or turn it along them, and its place is the capsule's.
            (Some(g), Some(o)) => controller_move(
                g,
                script.bypass_change_detection(),
                data.as_ref().map(|d| d as &dyn paragon_core::world::game::Data),
                o.0,
                &positions,
                at.translation,
                next,
                &mut walker,
                gated_dt,
            ),
            // A walker outside the script world (a level shown alone) takes the ray.
            (Some(g), None) => next.extend(g.walk_height([here.x, here.y, at.translation.z], [next.x, next.y])),
            (None, _) => {
                let (row, column) = grid.0.cell_of(next.core());
                next.extend(grid.0.height(row, column))
            }
        };
        // The controller's move direction (+0x80, creature+0xAB0), which the snap's NearestFree search negates: the step just
        // taken, kept when the creature did not move.
        let stepped = (feet - at.translation).truncate();
        at.translation = feet;
        if let Some(o) = object {
            positions.insert(o.0, feet.core());
            if stepped.length_squared() > 1e-10 {
                script
                    .bypass_change_detection()
                    .0
                    .move_direction
                    .insert(o.0, stepped.core());
            }
        }
    }
}

/// A creature's step to `next` by its controller (0x006B6880, from the creature update 0x006BBA30; the move of
/// PATHFINDING.md, "How a walking creature gets its z"): walls, placeables and the other creatures stop it or turn it
/// along them, and its place is the capsule's, its z the floor the capsule stands on. The walk's step is this, and so is a
/// root motion's for a victim (creature/root_motion.rs, `ApplyRootMotion` 0x006A3150's vtable 0x11c).
pub(crate) fn controller_move(
    ground: &crate::movement::ground::Ground,
    script: &mut crate::scripting::ScriptWorld,
    data: Option<&dyn paragon_core::world::game::Data>,
    object: u32,
    positions: &std::collections::HashMap<u32, paragon_core::math::Vec3>,
    at: Vec3,
    next: Vec2,
    walker: &mut Walker,
    dt: f32,
) -> Vec3 {
    let mut f = paragon_core::scripting::commands::Functions::new(&mut script.0);
    f.data = data;
    let capsule = f.controller_of(object);
    let others = paragon_core::ai::movement::obstacles(&f, object, positions, next.core());
    // A step that found no ground left the capsule apart from the creature: it starts from there.
    let start = walker
        .capsule
        .take()
        .filter(|(was, _)| was.glam() == at)
        .map_or(at, |(_, c)| c.glam());
    let mut slide = walker.slide;
    let stepped = ground.controller_step(start.to_array(), [next.x, next.y], capsule, &others, &mut slide, dt);
    walker.slide = slide;
    // `CCCreature::SyncPositionFromController` (0x006B2220) reads nothing back while the creature's manual placement is set
    // (+0x420, the JNZ at 0x006B2240): `UpdateController` (0x006B6880) has moved the capsule all the same (it tests only
    // +0x770), so the creature stays where it is and its capsule where it went.
    let manual = f.world.get(object).is_some_and(|o| {
        o.state
            .get(paragon_core::ai::movement::MANUAL_PLACEMENT)
            .is_some_and(|v| *v != 0)
    });
    if manual {
        walker.capsule = Some((at.core(), stepped.feet));
        return at;
    }
    if stepped.grounded {
        stepped.feet.glam()
    } else {
        // 0x006B2220's airborne branch (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y and
        // keeps its z, and the snap (0x006B1790 with 0) puts the capsule on the ground there, or at the
        // nearest safe place where it overlaps something, which the creature then takes too.
        let kept = Vec3::new(stepped.feet.x, stepped.feet.y, at.z);
        let snapped = f.snap_placement(object, kept.core()).glam();
        let creature = if snapped.truncate().distance(kept.truncate()) > 1e-3 {
            snapped
        } else {
            kept
        };
        walker.capsule = Some((creature.core(), snapped.core()));
        creature
    }
}

/// A route found at the start (PARAGON_ROUTE) is the creature's to walk, where there is one.
fn route_to_walker(route: Res<Route>, mut walkers: Query<&mut Walker, With<crate::world::level::Player>>) {
    if route.path.len() < 2 {
        return;
    }
    if let Ok(mut walker) = walkers.single_mut() {
        walker.path = route.path.clone().core();
        walker.next = 1;
    }
}

/// `ModelAnimationTree::UpdateWeights` (0x00814340) of the movement tree: every frame, whether or not the controller ran (a
/// throttled frame, `CCCreature::ThrottleUpdate` 0x006A5200; a stop; a held world), the tree's weight tweens step by the
/// creature's frame delta, and the cycles the controller last chose are weighed by what the weights come to. It runs with the
/// animation's update, after the frame's time scale is taken (`EclipseGame::FrameStep` 0x004025C0 runs
/// `AnimationManager::Update` 0x0080E280 after `FrameUpdate`), before the clip set weighs its clips.
///
/// The delta is `Object::GetFrameDelta` (0x005502D0, core's `scene_object::frame_delta`): a world creature's object never
/// has the real clock's flag 0x2000, which only the paperdoll's and character creation's figures are given
/// (`GUIPaperdoll::RefreshPaperCreature` 0x007B8600, `GUIPaperdoll::CommandCreateCreature::Execute` 0x007C0BF0,
/// `ScriptBackend::ForScript_PreloadCharGen` 0x007C0480), and no function changes its speed from its constructor's 1.0, so
/// its delta is the animation clock's game step ([`crate::frame::AnimationStep`]): none while the game is paused, and slowed
/// with the time scale in the frame the scale is set.
pub fn step_move_weights(
    step: Res<crate::frame::AnimationStep>,
    mut walkers: Query<(&mut Walker, Option<&mut ClipSet>), Without<crate::conversation::cutscene::Acting>>,
) {
    let dt = step.0.max(0.0);
    for (mut walker, set) in &mut walkers {
        let Some(tweens) = walker.weights.as_mut() else {
            continue;
        };
        let weights = tweens.update(dt);
        if let Some(mut set) = set {
            set.add_shares(
                walker
                    .move_shares
                    .iter()
                    .map(|&(node, share)| (node, share.of(weights))),
            );
        }
    }
}

#[cfg(test)]
mod physics_tests {
    use super::*;

    /// A move that ends with its cycle the main clip hands to the pause; a pause already, a command's clip or no clip do not.
    #[test]
    fn a_move_ending_on_its_cycle_hands_back_to_the_pause() {
        let n = AnimationNodeIndex::new;
        let (pause, walk, run, lean, cast) = (n(1), n(2), n(3), n(4), n(5));
        let moves = [walk, run, lean];
        assert!(hands_back_to_pause(Some(walk), pause, &moves));
        assert!(hands_back_to_pause(Some(lean), pause, &moves));
        assert!(!hands_back_to_pause(Some(pause), pause, &moves));
        assert!(!hands_back_to_pause(Some(cast), pause, &moves));
        assert!(!hands_back_to_pause(None, pause, &moves));
        // A start clip whose path ended under it, no stop clip named: the clip that ended is the main one, held on its last pose.
        let start = n(6);
        let walker = Walker::default();
        assert!(move_nodes(&walker, Some(start)).contains(&start));
        assert!(hands_back_to_pause(
            Some(start),
            pause,
            &move_nodes(&walker, Some(start))
        ));
        assert!(!hands_back_to_pause(Some(start), pause, &move_nodes(&walker, None)));
    }

    #[test]
    fn safety_rays_meet_controllers_at_the_correct_height() {
        let controller = paragon_core::world::placement::Controller::new(1.7, 0.5);
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.3,
            others: vec![paragon_core::world::placement::Placed {
                controller,
                feet: Vec3::ZERO.core(),
            }],
            mover: None,
            discs: vec![],
            contact: Default::default(),
        };
        assert!(!ray_clear(None, &probe, [0.0; 3]));
        assert!(ray_clear(None, &probe, [2.0, 0.0, 0.0]));
        assert!(ray_clear(None, &probe, [0.0, 0.0, 3.0]));
        let point_probe = paragon_core::world::placement::SafeProbe { half: 0.0, ..probe };
        assert!(!ray_clear(None, &point_probe, [0.0; 3]));
    }

    /// Fixture: a test controller's cylinder height.
    const BODY_HEIGHT: f32 = 1.0;
    /// Fixture: its radius.
    const BODY_RADIUS: f32 = 0.1;
    /// Fixture: its centre's height over the feet.
    const BODY_ABOVE: f32 = 0.9;
    /// Fixture: the feet of the nearer of two controllers along the ray's diagonal.
    const NEAR_FEET: paragon_core::math::Vec3 = paragon_core::math::Vec3::new(-0.1, -0.1, 0.0);
    /// Fixture: the feet of the farther.
    const FAR_FEET: paragon_core::math::Vec3 = paragon_core::math::Vec3::new(0.25, 0.25, 0.0);
    /// Fixture: the probe's half size.
    const PROBE_HALF: f32 = 0.35;

    /// `IsSegmentClearExceptMover` 0x0067CFA0: the closest hit alone decides, and the mover's own controller is the one hit
    /// that passes (the flag test 0x0067D0C9 and the id test 0x0067D0D7), wherever the others stand behind it.
    #[test]
    fn is_segment_clear_except_mover_lets_only_the_closest_hit_decide() {
        let body = |feet| paragon_core::world::placement::Placed {
            controller: paragon_core::world::placement::Controller {
                radius: BODY_RADIUS,
                height: BODY_HEIGHT,
                above: BODY_ABOVE,
            },
            feet,
        };
        let probe = |mover: Option<paragon_core::math::Vec3>, other: Option<paragon_core::math::Vec3>| {
            paragon_core::world::placement::SafeProbe {
                half: PROBE_HALF,
                others: other.map(body).into_iter().collect(),
                mover: mover.map(body),
                ..Default::default()
            }
        };
        let at = [0.0; 3];
        assert!(ray_clear(None, &probe(None, None), at), "nothing is hit");
        assert!(
            ray_clear(None, &probe(Some(NEAR_FEET), Some(FAR_FEET)), at),
            "the mover first"
        );
        assert!(
            !ray_clear(None, &probe(Some(FAR_FEET), Some(NEAR_FEET)), at),
            "another first"
        );
        assert!(
            !ray_clear(None, &probe(None, Some(NEAR_FEET)), at),
            "another, and no mover"
        );
        assert!(ray_clear(None, &probe(Some(NEAR_FEET), None), at), "the mover alone");
    }

    /// Fixture: the radius of the level's ball a test's ray meets.
    const BALL_RADIUS: f32 = 0.05;
    /// Fixture: a ball on the footprint's diagonal ahead of the near controller (the ray at x = y = -0.25 is at z 0.6).
    const BALL_BEFORE: [f32; 3] = [-0.25, -0.25, 0.6];
    /// Fixture: a ball on the diagonal behind both controllers (the ray at x = y = 0.25 is at z 1.1).
    const BALL_BEHIND: [f32; 3] = [0.25, 0.25, 1.1];

    /// `IsSegmentClearExceptMover` 0x0067CFA0 with the flag clear, as IsLocationSafe casts it: the level's shapes and the
    /// controllers are one closest-hit ray (0x0067D0A9). A level shape behind the mover's own controller lets it pass
    /// (0x0067D0C4..0x0067D0D7); one ahead of it, or with no mover hit, blocks it.
    #[test]
    fn is_segment_clear_except_mover_weighs_the_level_against_the_mover() {
        let ball = |at: [f32; 3]| {
            let g = crate::movement::ground::Ground::empty();
            let added = g.add_trees(&[daolib_sys::TreeActor {
                objects: std::sync::Arc::new(vec![daolib_sys::TreeObject {
                    kind: 0,
                    position: [0.0; 3],
                    dimensions: [BALL_RADIUS, 0.0, 0.0],
                    angles: [0.0; 3],
                }]),
                at,
                yaw: 0.0,
                scale: 1.0,
            }]);
            assert_eq!(added, 1);
            g
        };
        let probe = |mover: Option<paragon_core::math::Vec3>| paragon_core::world::placement::SafeProbe {
            half: PROBE_HALF,
            mover: mover.map(|feet| paragon_core::world::placement::Placed {
                controller: paragon_core::world::placement::Controller {
                    radius: BODY_RADIUS,
                    height: BODY_HEIGHT,
                    above: BODY_ABOVE,
                },
                feet,
            }),
            ..Default::default()
        };
        let at = [0.0; 3];
        let (before, behind) = (ball(BALL_BEFORE), ball(BALL_BEHIND));
        assert!(!ray_clear(Some(&behind), &probe(None), at), "the level's shape alone");
        assert!(
            ray_clear(Some(&behind), &probe(Some(NEAR_FEET)), at),
            "the mover first, the level behind"
        );
        assert!(
            !ray_clear(Some(&before), &probe(Some(NEAR_FEET)), at),
            "the level first, the mover behind"
        );
        let empty = crate::movement::ground::Ground::empty();
        assert!(ray_clear(Some(&empty), &probe(None), at), "nothing is hit");
    }

    /// `CCArea::IsLocationSafe` 0x0073DE70 with a scene: the footprint ray passing (0x0073DF0D), creatureCheck's discs still
    /// decide (0x0073DF0F..0x0073DF49, `IsSegmentClearOfCreatures` 0x0073D780): a disc on the footprint's xy segment answers
    /// 0 though nothing is hit, and one off it does not.
    #[test]
    fn is_location_safe_tests_creature_checks_discs_after_a_clear_ray() {
        let empty = crate::movement::ground::Ground::empty();
        let probe = |centre: paragon_core::math::Vec2| paragon_core::world::placement::SafeProbe {
            half: PROBE_HALF,
            discs: vec![paragon_core::world::placement::Disc {
                id: 1,
                centre,
                radius: BODY_RADIUS,
            }],
            ..Default::default()
        };
        let at = [0.0; 3];
        let on = paragon_core::math::Vec2::new(0.0, 0.0);
        let off = paragon_core::math::Vec2::new(3.0, -3.0);
        assert!(!ray_clear(Some(&empty), &probe(on), at), "a disc on the footprint");
        assert!(ray_clear(Some(&empty), &probe(off), at), "a disc off it");
    }

    /// Fixture: how far a test's step goes along x.
    const STEP: f32 = 0.3;
    /// Fixture: a test's frame.
    const FRAME: f32 = 1.0 / 30.0;
    /// Fixture: how high a falling creature starts.
    const START_Z: f32 = 5.0;
    /// Fixture: the ground's z the host answers.
    const GROUND_Z: f32 = 2.0;

    /// A scene with a floor whose top is z 0, 40 m square about the origin (a tree's box, which the walk's mask meets),
    /// or none.
    fn floor(with: bool) -> crate::movement::ground::Ground {
        let g = crate::movement::ground::Ground::empty();
        if with {
            let added = g.add_trees(&[daolib_sys::TreeActor {
                objects: std::sync::Arc::new(vec![daolib_sys::TreeObject {
                    kind: 2,
                    position: [0.0, 0.0, -0.5],
                    dimensions: [20.0, 20.0, 0.5],
                    angles: [0.0; 3],
                }]),
                at: [0.0; 3],
                yaw: 0.0,
                scale: 1.0,
            }]);
            assert_eq!(added, 1);
        }
        g
    }

    /// A world with one creature in an area, at `at`.
    fn one_creature(at: [f32; 3]) -> (crate::scripting::ScriptWorld, u32) {
        let mut w = paragon_core::world::World::default();
        let area = w.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO.core(),
        );
        let id = w.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            paragon_core::math::Vec3::from_array(at),
        );
        (crate::scripting::ScriptWorld(w), id)
    }

    /// A host whose ground is at [`GROUND_Z`] everywhere, and nothing overlaps.
    struct Ground2;
    impl paragon_core::world::game::Data for Ground2 {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ground_height(&self, _: paragon_core::math::Vec3) -> Option<f32> {
            Some(GROUND_Z)
        }
    }

    /// `CCCreature::SyncPositionFromController` (0x006B2220): with its manual placement set (+0x420, 0x006B2240) the creature
    /// is not placed from its controller and stays exactly where it was, while `UpdateController` (0x006B6880, which tests only
    /// +0x770) has moved the capsule; the next step goes on from the capsule.
    #[test]
    fn sync_position_from_controller_leaves_a_manually_placed_creature() {
        let ground = floor(true);
        let at = Vec3::ZERO;
        let (mut script, id) = one_creature(at.to_array());
        script
            .0
            .get_mut(id)
            .unwrap()
            .state
            .insert(paragon_core::ai::movement::MANUAL_PLACEMENT, 1);
        let mut walker = Walker::default();
        let positions = std::collections::HashMap::new();
        let mut step = |to: f32, walker: &mut Walker| {
            controller_move(
                &ground,
                &mut script,
                None,
                id,
                &positions,
                at,
                Vec2::new(to, 0.0),
                walker,
                FRAME,
            )
        };
        assert_eq!(step(STEP, &mut walker), at, "the creature does not move");
        let (was, capsule) = walker
            .capsule
            .map(|(w, c)| (w.glam(), c.glam()))
            .expect("the capsule apart from the creature");
        assert_eq!(was, at);
        assert!((capsule.x - STEP).abs() < 0.01, "the capsule moved: {capsule:?}");
        assert_eq!(step(2.0 * STEP, &mut walker), at);
        let (_, capsule) = walker.capsule.map(|(w, c)| (w.glam(), c.glam())).expect("still apart");
        assert!(
            (capsule.x - 2.0 * STEP).abs() < 0.01,
            "on from where it was: {capsule:?}"
        );
    }

    /// 0x006B2220 where the capsule touched ground below (slot 0x38, IsCollidingDown: byte +0xC, flag bit 4 of `Move`
    /// 0x00838240): the creature takes the capsule's place, its feet the centre less +0x784, standing on the floor; nothing
    /// is kept apart.
    #[test]
    fn sync_position_from_controller_places_a_grounded_creature_at_its_capsule() {
        let ground = floor(true);
        let at = Vec3::ZERO;
        let (mut script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = controller_move(
            &ground,
            &mut script,
            None,
            id,
            &std::collections::HashMap::new(),
            at,
            Vec2::new(STEP, 0.0),
            &mut walker,
            FRAME,
        );
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert!(
            placed.z > -0.01 && placed.z < paragon_core::ai::movement::controller::SKIN + 0.01,
            "on the floor: {placed:?}"
        );
        assert!(walker.capsule.is_none());
    }

    /// 0x006B2220 where the capsule touched nothing below (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y
    /// with its own z (+0x128), not the capsule's, which fell; then `SnapToGround(0)` (0x006B1790) puts the capsule on the
    /// ground's z (its slot 0x1C) and the creature too only where its capsule overlaps something there, which nothing does.
    #[test]
    fn sync_position_from_controller_keeps_a_falling_creatures_z_and_snaps_its_capsule() {
        let ground = floor(false);
        let at = Vec3::new(0.0, 0.0, START_Z);
        let (mut script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = controller_move(
            &ground,
            &mut script,
            Some(&Ground2),
            id,
            &std::collections::HashMap::new(),
            at,
            Vec2::new(STEP, 0.0),
            &mut walker,
            FRAME,
        );
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert_eq!(placed.z, START_Z, "its own z, not the capsule's");
        let (was, capsule) = walker
            .capsule
            .map(|(w, c)| (w.glam(), c.glam()))
            .expect("the capsule snapped apart");
        assert_eq!(was, placed);
        assert_eq!(
            capsule,
            Vec3::new(placed.x, placed.y, GROUND_Z),
            "the capsule on the ground"
        );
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

#[cfg(test)]
mod clear_transition_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::ai::movement::transition::{Held, Kind};

    /// Fixture: the row of the transition clip held.
    const HELD_ROW: i32 = 7;
    /// Fixture: the row of a swing's clip, another clip's root motion.
    const OTHER_ROW: i32 = 9;
    /// Fixture: the node of the held clip.
    const HELD_NODE: u32 = 1;
    /// Fixture: the lunge's rate.
    const RATE: f32 = 1.0;

    /// What a `ClearTransition` left: whether the root motion runs, whether a clip is held, and whether the held clip's node
    /// is being faded out (let go over the blend).
    #[derive(Debug, PartialEq)]
    struct Cleared {
        root_motion: bool,
        held: bool,
        fading: bool,
    }

    /// Runs `clear_transition` on a walker holding `held`, with `motion` as its root motion (none for no root motion) and a
    /// player playing the held clip's node beside no main clip.
    fn clear(held: Option<Held<AnimationNodeIndex>>, motion: Option<RootMotion>) -> Cleared {
        let mut world = World::new();
        let mut player = AnimationPlayer::default();
        player.start(node());
        let walker = Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                held,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut spawned = world.spawn((walker, player, ClipSet::new()));
        if let Some(motion) = motion {
            spawned.insert(motion);
        }
        let entity = spawned.id();
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut walkers: Query<(
                    &mut Walker,
                    Option<Mut<RootMotion>>,
                    &AnimationPlayer,
                    &mut ClipSet,
                )>| {
                    let (mut walker, mut root, player, mut transitions) = walkers.get_mut(entity).unwrap();
                    clear_transition(
                        &mut commands,
                        entity,
                        &mut walker,
                        &mut root,
                        Some(player),
                        Some(&mut transitions),
                    );
                },
            )
            .unwrap();
        let entity = world.entity(entity);
        Cleared {
            root_motion: entity.contains::<RootMotion>(),
            held: entity.get::<Walker>().unwrap().held.is_some(),
            fading: entity.get::<ClipSet>().unwrap().is_releasing(node()),
        }
    }

    fn node() -> AnimationNodeIndex {
        AnimationNodeIndex::new(HELD_NODE as usize)
    }

    fn held() -> Held<AnimationNodeIndex> {
        Held {
            kind: Kind::Stop,
            row: HELD_ROW,
            node: node(),
        }
    }

    fn motion(row: Option<i32>) -> RootMotion {
        let lunge = RootMotion::lunge(
            Vec3::ZERO,
            paragon_core::math::Vec3::Y,
            Vec3::X,
            paragon_core::game::combat::attack::swing::LUNGE_MS,
            RATE,
        );
        match row {
            Some(row) => lunge.of_row(row),
            None => lunge,
        }
    }

    /// `MovementAnimController::ClearTransition` 0x00A6A2B0 with no clip held (+0x5C 0, the JZ at 0x00A6A2B8): nothing is
    /// done, not even to a root motion of the row, and no clip is faded.
    #[test]
    fn clear_transition_with_no_clip_held_does_nothing() {
        let left = clear(None, Some(motion(Some(HELD_ROW))));
        assert_eq!(
            left,
            Cleared {
                root_motion: true,
                held: false,
                fading: false
            }
        );
    }

    /// 0x00A6A2C7, 0x00A6A2CA: the root motion whose clip is the held row is reset (`RootMotion::Reset` at 0x00A6A2D2).
    #[test]
    fn clear_transition_resets_the_root_motion_of_the_held_row() {
        assert!(!clear(Some(held()), Some(motion(Some(HELD_ROW)))).root_motion);
    }

    /// 0x00A6A2CA: a root motion of another clip (a swing's), or one with no clip (a lunge's), is not the held row's and is
    /// left to run; with no root motion (+0xC0 null, 0x00A6A2C5) nothing is reset.
    #[test]
    fn clear_transition_leaves_another_clips_root_motion_running() {
        assert!(clear(Some(held()), Some(motion(Some(OTHER_ROW)))).root_motion);
        assert!(clear(Some(held()), Some(motion(None))).root_motion);
        assert!(!clear(Some(held()), None).root_motion);
    }

    /// 0x00A6A2EF, 0x00A6A2F4: the held clip's weight goes to 0 over the blend and +0x5C is zeroed, whether or not the root
    /// motion was reset.
    #[test]
    fn clear_transition_fades_the_held_clip_and_forgets_it() {
        let let_go = Cleared {
            root_motion: false,
            held: false,
            fading: true,
        };
        assert_eq!(clear(Some(held()), Some(motion(Some(HELD_ROW)))), let_go);
        assert_eq!(
            clear(Some(held()), Some(motion(Some(OTHER_ROW)))),
            Cleared {
                root_motion: true,
                ..let_go
            }
        );
        assert_eq!(clear(Some(held()), None), let_go);
    }
}

#[cfg(test)]
mod safe_location_tests {
    use super::*;

    /// `GetSafeLocation` 0x0073E370 as GETSAFELOCATION asks it: a safe point is the answer as it stands (0x0073E3E5), a blocked
    /// one gets the first safe ring point, and when none is within reach, nothing (the rings end 0x0073E750).
    #[test]
    fn get_safe_location_answers_the_point_a_ring_point_or_nothing() {
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        let mut g = crate::movement::walkgrid::tests::test_grid(vec![0u8; 400], 20);
        let at = g.centre(10, 10);
        // Not reachable: the grid's sight from the point would cross the box to any candidate.
        let search = |g: &WalkGrid, reach: f32| get_safe_location(g, at.to_array(), reach, 0.5, false, &probe);
        // The point itself; its z is the ground's, which another test's level may be giving, so the plane alone is compared.
        let SafeSearch::Found(own) = search(&g, 20.0) else {
            panic!("a safe point is found");
        };
        assert_eq!((own.x, own.y), (at.x, at.y));
        for r in 8..=12 {
            for c in 8..=12 {
                g.set_kind(r, c, 8);
            }
        }
        let SafeSearch::Found(spot) = search(&g, 20.0) else {
            panic!("free ground lies past the box");
        };
        assert!(g.is_free(spot.xy(), 0.5));
        assert_ne!((spot.x, spot.y), (at.x, at.y));
        assert_eq!(search(&g, 1.0), SafeSearch::Nothing);
    }

    /// Fixture: a z no level's ground is at.
    const GIVEN_Z: f32 = 7.0;

    /// With snap clear GetSafeLocation takes no `GetGroundHeight` (the `JZ` at 0x0073E3B6): a safe point is the answer with
    /// the z it was given (0x0073E7CB).
    #[test]
    fn get_safe_location_0x0073e370_without_snap_keeps_the_given_z() {
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        let g = crate::movement::walkgrid::tests::test_grid(vec![0u8; 400], 20);
        let at = g.centre(10, 10);
        let given = [at.x, at.y, GIVEN_Z];
        if crate::movement::ground::current().is_some() {
            // Another test's level is loaded: its shapes would be in IsLocationSafe's ray.
            return;
        }
        assert_eq!(
            get_safe_location_from(&g, given, 0.0, 20.0, 0.5, false, false, &probe),
            SafeSearch::Found(paragon_core::math::Vec3::from_array(given))
        );
    }

    /// A step (half a cell) of 0 stops GetSafeLocation before the rings with answer 0 and the point as out (0x0073E4BC..0x0073E4D9):
    /// `Stopped`, not `Nothing`.
    #[test]
    fn get_safe_location_0x0073e370_with_no_step_stops_at_the_point() {
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        let mut g = crate::movement::walkgrid::tests::test_grid(vec![0u8; 400], 20);
        let at = g.centre(10, 10);
        g.cell = 0.0;
        let given = [at.x, at.y, GIVEN_Z];
        // A minimum radius skips the point's own test, so the search reaches the step's.
        assert_eq!(
            get_safe_location_from(&g, given, 0.5, 20.0, 0.5, false, false, &probe),
            SafeSearch::Stopped(paragon_core::math::Vec3::from_array(given))
        );
    }

    /// The reachable flag's sphere is tested only where the physics world exists (0x0073E3F5..0x0073E407): with none, a
    /// blocked point under the flag goes on to the rings and is given a ring point.
    #[test]
    fn get_safe_location_0x0073e370_with_no_physics_world_searches_the_rings_under_the_reachable_flag() {
        let probe = paragon_core::world::placement::SafeProbe {
            half: 0.5,
            ..Default::default()
        };
        let mut g = crate::movement::walkgrid::tests::test_grid(vec![0u8; 400], 20);
        let at = g.centre(10, 10);
        g.set_kind(10, 10, 8);
        if crate::movement::ground::current().is_some() {
            // Another test's level is loaded: its world would be the one the sphere is tested in.
            return;
        }
        let SafeSearch::Found(spot) = get_safe_location_from(&g, at.to_array(), 0.0, 20.0, 0.5, true, false, &probe)
        else {
            panic!("no world, no sphere: the rings are searched");
        };
        assert_ne!((spot.x, spot.y), (at.x, at.y));
        assert!(g.is_free(spot.xy(), 0.5));
    }
}

#[cfg(test)]
mod tree_weight_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::ai::movement::{MoveTweens, MoveWeights, WEIGHT_RATE};

    /// Fixture: a frame of the animation clock, 50 Hz.
    const FRAME: f32 = 0.02;
    /// Fixture: the walk cycle's node.
    const WALK: usize = 2;
    /// Fixture: the run cycle's node.
    const RUN: usize = 3;

    /// A walker whose run is fading in from a walk: the controller set `paramRun` to 1 once and has not run since (a
    /// throttled frame), its walk and run cycles weighed by the tree.
    fn fading_to_a_run() -> Walker {
        let mut tweens = MoveTweens::at(MoveWeights {
            run: 0.0,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        });
        tweens.set(1.0, None, None);
        Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                weights: Some(tweens),
                move_shares: vec![
                    (AnimationNodeIndex::new(WALK), MoveShare::Walk { blended: true }),
                    (AnimationNodeIndex::new(RUN), MoveShare::Run),
                ],
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// One frame of the tree's step at the animation clock's `step`: the run's weight after it, and the shares the clip set
    /// was given.
    fn one_frame(step: f32) -> (f32, Vec<(AnimationNodeIndex, f32)>) {
        let mut world = World::new();
        world.insert_resource(crate::frame::AnimationStep(step));
        let walker = world.spawn((fading_to_a_run(), ClipSet::default())).id();
        world.run_system_once(step_move_weights).unwrap();
        let run = world.get::<Walker>(walker).unwrap().weights.unwrap().weights().run;
        let shares = world.get::<ClipSet>(walker).unwrap().shares().to_vec();
        (run, shares)
    }

    /// `UpdateWeights` (0x00814340) steps the tree's tweens every frame by the creature's frame delta, the animation clock's
    /// game step, whether or not the controller ran: the run fades in at 4 a second on a frame with no controller, and the
    /// cycles are weighed by the stepped weights.
    #[test]
    fn the_tree_steps_its_weights_by_the_animation_clock_without_the_controller() {
        let (run, shares) = one_frame(FRAME);
        assert!((run - WEIGHT_RATE * FRAME).abs() < 1e-6, "{run}");
        assert_eq!(
            shares,
            vec![
                (AnimationNodeIndex::new(WALK), 1.0 - run),
                (AnimationNodeIndex::new(RUN), run),
            ]
        );
    }

    /// The game clock's step is 0 while the game is paused (`AnimationManager::Update` 0x0080E280 leaves +0x88 at 0): the
    /// fade stands, and the cycles keep the weights they had.
    #[test]
    fn a_paused_game_holds_the_tree_weights() {
        let (run, shares) = one_frame(0.0);
        assert_eq!(run, 0.0);
        assert_eq!(
            shares,
            vec![
                (AnimationNodeIndex::new(WALK), 1.0),
                (AnimationNodeIndex::new(RUN), 0.0),
            ]
        );
    }

    /// The time scale slows the animation clock's step in the frame it is set (0x0080E280: `min(now - last, 0.1) x scale`),
    /// and the fade with it: at a quarter's scale the run fades in a quarter as far.
    #[test]
    fn the_time_scale_slows_the_tree_weights() {
        /// Fixture: a deathblow's slow motion, a quarter of the speed.
        const QUARTER: f32 = 0.25;
        let (full, _) = one_frame(FRAME);
        let (slowed, _) = one_frame(FRAME * QUARTER);
        assert!((slowed - full * QUARTER).abs() < 1e-6, "{slowed} against {full}");
    }
}

#[cfg(test)]
mod play_transition_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// What a transition entered with no clip left: whether it reports a clip begun, whether one is held, whether a root
    /// motion runs, and the clip set's main clip.
    #[derive(Debug, PartialEq)]
    struct Entered {
        began: bool,
        held: bool,
        root_motion: bool,
        main: Option<AnimationNodeIndex>,
    }

    /// Fixture: nothing begun, held, moved or played.
    const NOTHING: Entered = Entered {
        began: false,
        held: false,
        root_motion: false,
        main: None,
    };

    /// Enters a stop (`stop` true) or a start on a walker whose trees have no clip for the row, with a player and a clip set
    /// that have played nothing.
    fn enter_with_no_clip(stop: bool) -> Entered {
        let mut world = World::new();
        let entity = world
            .spawn((Walker::default(), AnimationPlayer::default(), ClipSet::new()))
            .id();
        let began = world
            .run_system_once(
                move |mut commands: Commands, mut walkers: Query<(&mut Walker, &mut AnimationPlayer, &mut ClipSet)>| {
                    let (mut walker, mut player, mut transitions) = walkers.get_mut(entity).unwrap();
                    let at = Transform::default();
                    if stop {
                        enter_stop(
                            &mut commands,
                            entity,
                            &mut walker,
                            &at,
                            None,
                            None,
                            Some(&mut player),
                            Some(&mut transitions),
                        )
                    } else {
                        enter_start(
                            &mut commands,
                            entity,
                            &mut walker,
                            &at,
                            paragon_core::math::Vec3::Y,
                            0.0,
                            &mut |_| None,
                            None,
                            Some(&mut player),
                            Some(&mut transitions),
                        )
                    }
                },
            )
            .unwrap();
        let entity = world.entity(entity);
        Entered {
            began,
            held: entity.get::<Walker>().unwrap().held.is_some(),
            root_motion: entity.contains::<RootMotion>(),
            main: entity.get::<ClipSet>().unwrap().main(),
        }
    }

    /// `PlayTransition` 0x00A6A300 with no clip of the row in the `Transition` tree (the `JNZ` at 0x00A6A359, or the play's
    /// false at 0x00A6A38C) goes to `EndTransition` (0x00A6A390): no row is held (+0x5C is stored only at 0x00A6A39D), no clip
    /// is played and row 0 is not made current. A stop's mode 8 falls to the idle.
    #[test]
    fn play_transition_0x00a6a300_with_no_stop_clip_holds_and_plays_nothing() {
        assert_eq!(enter_with_no_clip(true), NOTHING);
    }

    /// `EnterStop` 0x00A6AD50 forgets the stop row named (+0x60 0) with no clip too (0x00A6AE1F, after `EndTransition`),
    /// as it does after a clip is played (0x00A6AE0B).
    #[test]
    fn enter_stop_0x00a6ad50_forgets_the_stop_row_with_no_clip() {
        let mut world = World::new();
        let walker = Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                stop_row: 74,
                ..Default::default()
            },
            ..Default::default()
        };
        let entity = world.spawn((walker, AnimationPlayer::default(), ClipSet::new())).id();
        let began = world
            .run_system_once(
                move |mut commands: Commands, mut walkers: Query<(&mut Walker, &mut AnimationPlayer, &mut ClipSet)>| {
                    let (mut walker, mut player, mut transitions) = walkers.get_mut(entity).unwrap();
                    enter_stop(
                        &mut commands,
                        entity,
                        &mut walker,
                        &Transform::default(),
                        None,
                        None,
                        Some(&mut player),
                        Some(&mut transitions),
                    )
                },
            )
            .unwrap();
        assert!(!began);
        assert_eq!(world.entity(entity).get::<Walker>().unwrap().stop_row, 0);
    }

    /// The same from a start (mode 4, `EndTransition` 0x00A6BF70 to mode 2): nothing held, no root motion, no transition clip
    /// played.
    #[test]
    fn play_transition_0x00a6a300_with_no_start_clip_holds_and_plays_nothing() {
        assert_eq!(enter_with_no_clip(false), NOTHING);
    }
}
