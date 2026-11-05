//! Walking a level, its beginnings (dev/FEASIBILITY.md's milestone 4): the walk
//! grid read at start-up, an overlay of its walkable cells (Ctrl+F3), and paths over
//! it from clicks (a left click sets the start, the next the goal; the path is
//! drawn until the next pair). Bevy's space throughout but where the grid is asked,
//! the game's (x, y, z) being Bevy's (x, z, -y).

use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::{GadTotals, RootMotion};
use crate::movement::transition::{
    ClipMotions, Held, Kind, Motion, SetTransition, TURN_ANGLE, fast_turn, in_stop_band, start_row,
    start_translation_scale, stop_translation_scale, turn_between, turn_rate, turn_row, turn_yaw_scale,
};
use crate::movement::walkgrid::WalkGrid;
use crate::world::level::{ClipTree, Install, LevelName, Walker};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::sync::{Arc, RwLock};

pub struct WalkPlugin;

impl Plugin for WalkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Route>()
            .init_resource::<ClipMotions>()
            .add_message::<SetTransition>()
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
                    click_route,
                    draw_route,
                    // The movement controller after the commands have given this frame's moves and turns, before the root
                    // motion of its clips places the creatures (creature/root_motion.rs).
                    (set_transitions, walk)
                        .chain()
                        .after(crate::scripting::commands::carry_out)
                        .before(crate::creature::root_motion::RootMotionSet),
                    crate::movement::ground::placeable_shapes,
                    keep_current,
                ),
            )
            // After the placeables' clips have posed their nodes and the transforms are propagated.
            .add_systems(
                PostUpdate,
                crate::movement::ground::kinematic_shapes.after(bevy::transform::TransformSystems::Propagate),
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
/// lib-agent-2-jumpz.md, DAOLib dev/PATHFINDING.md): the point itself if it is safe, else the first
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
    probe: &paragon_script::SafeProbe,
) -> Option<[f32; 3]> {
    safe_spot_of(
        grid,
        at,
        max_radius,
        reachable,
        toward,
        probe,
        crate::movement::walkgrid::Mover::default(),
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
    probe: &paragon_script::SafeProbe,
    mover: crate::movement::walkgrid::Mover,
) -> Option<[f32; 3]> {
    let centre = Vec2::new(at[0], at[1]);
    let ground = crate::movement::ground::current();
    let ray = |p: Vec2| {
        let z = if p == centre { at[2] } else { grid.ground(p) };
        ray_clear(ground.as_ref(), probe, [p.x, p.y, z])
    };
    // The snap's search for a moving creature is NearestFree (0x006B18A9), which has no reachable flag (it ends in
    // GetSafeLocation with 0).
    let found = match toward {
        Some(dir) => grid.nearest_free_with(centre, dir, max_radius, mover, &ray)?,
        None => grid.get_safe_location_with(centre, 0.0, max_radius, mover, reachable, &ray)?,
    };
    let seed = if found == centre { at[2] } else { grid.ground(found) };
    let z = ground.map_or(seed, |g| g.height([found.x, found.y, seed]));
    Some([found.x, found.y, z])
}

/// IsLocationSafe's ray at a candidate (DAOLib dev/PATHFINDING.md :61, :409, :415, 266466d, 0x0073DEA1..0x0073DF06 and 0x0067CFA0, mask 0x02011134): from
/// (x - s, y - s, z) to (x + s, y + s, z + 2 s), both ends lifted 0.500001 (0xB0DAA0), s the probe's half. It passes when
/// nothing is hit; a hit on the mover's own controller passes too, and the creatures' controllers are tested here as
/// capsules (INFERRED: a creature shape's flags byte is 0x10 and its id is the creature's) with the mover's left out.
fn ray_clear(
    ground: Option<&crate::movement::ground::Ground>,
    probe: &paragon_script::SafeProbe,
    at: [f32; 3],
) -> bool {
    const LIFT: f32 = 0.500_001;
    let s = probe.half;
    let from = [at[0] - s, at[1] - s, at[2] + LIFT];
    let to = [at[0] + s, at[1] + s, at[2] + 2.0 * s + LIFT];
    let direction = Vec3::from_array(to) - Vec3::from_array(from);
    let reach = direction.length();
    !(ground.is_some_and(|g| g.segment_blocked(from, to))
        || probe.others.iter().any(|&c| {
            crate::movement::ground::controller_geometry(c)
                .raycast(from, direction.to_array(), reach)
                .is_some()
        })
        || !creatures_clear(probe, [at[0], at[1]]))
}

/// The existing inferred 2-D disc safety policy (0x0073D780, placement.rs), evaluated by PhysX.
/// A sphere against this flat capsule gives the same summed radii without a custom segment-distance kernel.
fn creatures_clear(probe: &paragon_script::SafeProbe, at: [f32; 2]) -> bool {
    let s = probe.half;
    let segment = daolib_sys::Geometry::Capsule {
        a: [at[0] - s, at[1] - s, 0.0],
        b: [at[0] + s, at[1] + s, 0.0],
        radius: s + 0.01,
    };
    probe
        .discs
        .iter()
        .all(|(centre, radius)| !segment.overlaps_sphere([centre[0], centre[1], 0.0], *radius))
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
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let _phase = daolib_sys::profile::phase("read_grid (self)");
    // The level's collision, for the ground under a creature (issue #72).
    match crate::movement::ground::Ground::read(&install.0, &level.0) {
        Some(ground) => commands.insert_resource(ground),
        None => commands.remove_resource::<crate::movement::ground::Ground>(),
    }
    let grid = match install
        .0
        .read(&format!("{}.arl", level.0))
        .and_then(|b| WalkGrid::read(&b))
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
            base_color: Color::srgba(0.2, 0.9, 0.3, 0.35),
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
        match grid.find_path(from, to, crate::movement::ground::current().as_ref()) {
            Some(path) => {
                let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
                info!("route {from:?} to {to:?}: {} waypoints, {length:.1} m", path.len());
                route.path = path;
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
            let c = grid.centre(row, column) + Vec3::Z * 0.04;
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

/// Where a ray from the eye first meets walkable ground, in the level's space: marched a quarter
/// of a cell at a time until it falls below a walkable cell's height.
fn ground_hit(grid: &WalkGrid, ray: Ray3d) -> Option<Vec2> {
    ground_along(grid, ray).map(|(at, _)| at)
}

/// The ground a ray first meets (`ground_hit`) and how far along the ray it is.
pub(crate) fn ground_along(grid: &WalkGrid, ray: Ray3d) -> Option<(Vec2, f32)> {
    let step = grid.cell * 0.25;
    let mut previous_above = true;
    for i in 0..4000 {
        let along = i as f32 * step;
        let p = ray.origin + *ray.direction * along;
        let game = crate::coords::to_game(p);
        let (row, column) = grid.cell_of(game.truncate());
        let above = game.z > grid.height(row, column);
        if previous_above && !above && grid.walkable(row, column) {
            return Some((game.truncate(), along));
        }
        previous_above = above;
    }
    None
}

pub(crate) fn click_route(
    ground_click: Res<crate::input::controls::GroundClick>,
    grid: Option<Res<Grid>>,
    // The game's camera only: the portraits' and the paperdoll's cameras (gui_portrait.rs, gui_paperdoll.rs) render
    // to images, and with them `single` found several and no click walked.
    camera: Query<(&Camera, &GlobalTransform), With<crate::render::render_path::PathCamera>>,
    mut route: ResMut<Route>,
    // #34: the controlled creature (follow.rs), the hero unless control was switched.
    mut walkers: Query<
        (&Transform, &mut Walker, Option<&crate::scripting::ScriptObject>),
        With<crate::movement::follow::Controlled>,
    >,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    taken: Res<crate::ui::hud::ClickTaken>,
    time: Res<Time<Real>>,
    // PlayerSteering's last accepted click: its point (+0x40) and tick in ms (+0x50).
    mut last_click: Local<Option<(Vec2, f64)>>,
) {
    let Some(grid) = grid else { return };
    // The act button's release on no object (controls.rs): the ground walked to, the pick's point where the level has
    // a collision scene, else the walk grid's ground under the cursor.
    let Some(clicked) = ground_click.0 else { return };
    let _ = &taken;
    let (hit, height) = match clicked {
        crate::input::controls::Clicked::At(at) => (at.truncate(), Some(at.z)),
        crate::input::controls::Clicked::Cursor(cursor) => {
            let Some((camera, eye)) = camera.iter().find(|(c, _)| c.is_active) else {
                return;
            };
            let Ok(ray) = camera.viewport_to_world(eye, cursor) else {
                return;
            };
            let Some(hit) = ground_hit(&grid.0, ray) else {
                info!("no walkable ground under the cursor");
                return;
            };
            (hit, None)
        }
    };
    // With a creature in the level, a click is where it walks to: as the game's, a move order to the
    // controlled creature, carried out as the scripts' are; none for a dead one. #34: the party's
    // group move (paragon-script's group_move, 0x006389F0): the player's order (the follow leaves
    // it), the other selected members each to its slot about the point, a move under way
    // retargeted in place; what else they were doing hard-cleared by the new move's add behaviour (a cast cut short;
    // commands.gda row 20, issue_move).
    if let Ok((at, mut walker, object)) = walkers.single_mut() {
        if let Some(object) = object {
            let w = &mut world.0;
            if w.creature_dead(object.0) {
                return;
            }
            // PlayerSteering::MoveToPoint (0x00764020): a click within 1000 ms of the last accepted one and within 0.1 m
            // of its point on the ground (squared distance under 0.01, 0x00AF7498) is dropped, its point and tick not
            // kept; else both are kept, and no move is ordered where the creature stands within 0.1 m of the point
            // (0x00AE7D70, in three dimensions). Two readings agree.
            let now = time.elapsed_secs_f64() * 1000.0;
            if let Some((point, tick)) = *last_click
                && now - tick < 1000.0
                && point.distance_squared(hit) < 0.01
            {
                return;
            }
            *last_click = Some((hit, now));
            let goal = hit.extend(height.unwrap_or(at.translation.z));
            if at.translation.distance_squared(goal) < 0.1 * 0.1 {
                return;
            }
            let ground = |spot: [f32; 3], toward: [f32; 3]| crate::movement::follow::free_toward(&grid.0, spot, toward);
            // The group move is asked with run 1, a literal (0x00764122): a click runs the party whatever the run/walk
            // toggle (+0x4A8), which only the steering reads (PlayerSteering::ReadInput 0x00763A00). Whether the walk then
            // runs is the move update's, on a long path only (`runs`, 0x007A9130).
            let run = true;
            paragon_script::group_move(
                w,
                [hit.x, hit.y, height.unwrap_or(at.translation.z)],
                run,
                Some(&ground),
            );
            route.start = None;
            return;
        }
        match grid.0.find_path(
            at.translation.truncate(),
            hit,
            crate::movement::ground::current().as_ref(),
        ) {
            Some(path) => {
                route.path = path.clone();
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
        Some(start) => match grid
            .0
            .find_path(start, hit, crate::movement::ground::current().as_ref())
        {
            Some(path) => {
                let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
                info!("route to {hit:?}: {} waypoints, {length:.1} m", path.len());
                route.path = path;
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
            Color::srgb(1.0, 0.8, 0.1),
        );
    }
    gizmos.linestrip(
        route.path.iter().map(|p| bevy_space(*p + lift)),
        Color::srgb(1.0, 0.6, 0.1),
    );
}

/// How fast a mover's speed eases toward the speed it wants, metres a second a second (0x00A635D0:
/// the frame's milliseconds times 0.001 times 8, up or down).
const ACCELERATION: f32 = 8.0;

/// A mover's speed after a frame of `dt` seconds (`UpdateSpeed` 0x00A635D0): toward the speed it wants by at most
/// [`ACCELERATION`] x `dt`, never past it. The set-off of a run with no start clip (a fight, or a row with no node) is this
/// alone: 0 to a human's run speed in about 0.44 s; a start clip's, which the rule below skips, is its root motion's.
fn eased_speed(speed: f32, pace: f32, dt: f32) -> f32 {
    let change = ACCELERATION * dt;
    speed + (pace - speed).clamp(-change, change)
}

/// The rate every leaf of the movement tree plays at for a speed (animmove, 0xA6AA70): below the walk
/// speed over what the walk cycle covers, between the walk and run speeds a line from walk speed over
/// walk cover to run speed over run cover, above the run speed over what the run covers. Each pair
/// is a speed and the speed its cycle was authored at.
fn move_rate(speed: f32, walk: (f32, f32), run: (f32, f32)) -> f32 {
    let ((game_walk, anim_walk), (game_run, anim_run)) = (walk, run);
    let (kw, kr) = (game_walk / anim_walk.max(0.01), game_run / anim_run.max(0.01));
    let span = game_run - game_walk;
    if span.abs() <= 1e-6 || speed > game_run - 1e-6 {
        speed / anim_run.max(0.01)
    } else if speed < game_walk - 1e-6 {
        speed / anim_walk.max(0.01)
    } else {
        kw + (kr - kw) * (speed - game_walk) / span
    }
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

/// The straight distance from a creature to its path's last point (`DistanceToEnd` 0x00A63E80), 0 with no path. The
/// engine's is in three dimensions, its path's points on the creature's ground; INFERRED (#169): Paragon's path points
/// have the walk grid's heights, which differ from the collision's the creature stands on (0.56 m on a dais in Eamon's
/// estate), so the distance here is across the ground only.
fn distance_to_end(walker: &Walker, at: Vec3) -> f32 {
    walker
        .path
        .last()
        .map_or(0.0, |end| end.truncate().distance(at.truncate()))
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

/// The stop clip's row the chooser gives (`GetTransitionClipId` 0x00A69BA0), 0 for none.
fn stop_row_of(walker: &Walker) -> i32 {
    crate::movement::transition::stop_row(walker.stop_row).unwrap_or(0)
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
        .insert(RootMotion::start(gad, at.translation, walker.facing, scale, 1.0, 1.0));
    transitions.play(player, node, crate::scripting::performer::MOVE_BLEND);
    walker.held = Some(Held {
        kind: Kind::Stop,
        row,
        node,
        offset: 0.0,
    });
    true
}

/// Each clip's event 25 (`MvmtSetTransition`, `OnAnimEvent` 0x00A6BFA0 case 0x19) names the stop clip to play next
/// (`MovementAnimController` +0x60): a movement loop's only while the controller moves with no transition held and its
/// run weighs at least its walk; a transition clip's at once.
fn set_transitions(mut reached: MessageReader<SetTransition>, mut walkers: Query<&mut Walker>) {
    for e in reached.read() {
        let Ok(mut walker) = walkers.get_mut(e.entity) else {
            continue;
        };
        if !e.from_loop || (walker.motion == Motion::Moving && walker.held.is_none() && walker.run_dominant) {
            walker.stop_row = e.row;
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
/// - a run set off from a standstill out of combat plays its start clip (`EnterStart` 0x00A6AE30), a run's path ending
///   plays the stop clip its clips last named (`FollowPath` 0x00A64350, `EnterStop` 0x00A6AD50), a standing turn over 30
///   degrees out of combat plays the turn clip (`EnterTurnInPlace` 0x00A6AFF0): each carried by its root motion
///   (creature/root_motion.rs), which alone places and turns the creature while it holds (0x006BB9CA..0x006BBB55: the
///   controller's place is dropped, and its turn too unless the clip has no turn of its own); a new move cuts a stop or a
///   turn at once (`UpdateMotion` 0x00A6BD80). A walk has none: it sets off with its cycle and stops dead, the pause fading
///   in;
/// - its walk cycle plays at its speed over the speed the cycle covers at its own rate (Game_WalkSpeed over
///   Anim_WalkSpeed, 1 for the humanoids), and stops with it;
/// - its place is its capsule controller's (0x006B6880, 0x006B2220: `Ground::controller_step`, ground/controller.rs):
///   the step taken toward its way, stopped or turned by walls, placeables and other creatures, its z the floor the
///   capsule stands on; the grid's height only where the level has no collision; a creature standing with no move or
///   turn is not moved, its z kept (#177);
/// - no creature moves while the world is held (a cutscene): the mover is the creature update's
///   (0x006BB9CA), which the held world does not run (`World::update_held`); a cut's actors move by its tracks.
#[allow(clippy::too_many_arguments)]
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
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
    mut script: ResMut<crate::scripting::ScriptWorld>,
    install: Option<Res<Install>>,
    mut motions: ResMut<ClipMotions>,
) {
    let Some(grid) = grid else { return };
    if script.0.world_held() {
        return;
    }
    let data = install
        .as_deref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    let dt = time.delta_secs();
    // Where each drawn creature stands this frame, kept as each walker moves: the obstacles of the walkers after it.
    let mut positions: std::collections::HashMap<u32, [f32; 3]> = walkers
        .iter()
        .filter_map(|(_, at, _, _, _, _, object, _, _)| object.map(|o| (o.0, at.translation.to_array())))
        .collect();
    for (entity, mut at, mut walker, mut player, mut transitions, performer, object, mut root, tree) in &mut walkers {
        // A driven controller steps along its desired direction (`MovementController::Update` 0x00A644E0: `StepPosition` where
        // +0xF4 is set, `FollowPath` where not); the drive has no path.
        let drive = walker.driving();
        let mut moving = walker.next < walker.path.len() || drive.is_some();
        // A clip's turn leaves the facing past a half turn: kept in -pi to pi once it is the controller's again.
        if root.is_none() {
            walker.facing = turn_between(0.0, walker.facing);
        }
        let here = at.translation.truncate();
        let way = drive.unwrap_or_else(|| {
            walker
                .path
                .get(walker.next)
                .map(|t| t.truncate() - here)
                .unwrap_or(Vec2::ZERO)
        });
        // #34: its run (speed and cycle) where its move runs and it has one, else its walk.
        let run = walker.running && walker.run.is_some();
        // The follow's catch-up adds to the speed wanted (`GetSpeed` 0x00A63120: (Game_RunSpeed + the offset +0xDC) x the
        // multiplier, the walk's the same), for a follower out of the camera's view (`PartyFollow::SetCatchUp`).
        let catch_up = object
            .and_then(|o| script.0.party_state.catch_up.get(&o.0))
            .copied()
            .unwrap_or(0.0);
        // With a move target in combat (`GetSpeed` 0x00A63120: the combat flag +0xF9 and hasMoveTarget +0xF8) the speed is
        // apr_base's Game_CbtStrFSpeed, else the combat or the exploring one.
        let in_combat = performer.is_some_and(|p| p.in_combat());
        let strafe = if in_combat && walker.move_target.is_some() {
            walker.strafe
        } else {
            None
        };
        let pace = match strafe {
            Some(set) => set.speed,
            None if run => walker.run_speed,
            None => walker.walk_speed,
        } + catch_up;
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
                walker.facing.to_degrees()
            );
            match held.kind {
                // Its run takes up where the start's MvmtSetOffset says.
                Kind::Start if walker.motion == Motion::Moving => {
                    if let (Some(p), Some(player), Some(transitions)) =
                        (performer, player.as_deref_mut(), transitions.as_deref_mut())
                        && let Some((cycle, rate)) = p.cycle(walker.running)
                    {
                        transitions
                            .play(player, cycle, crate::scripting::performer::MOVE_BLEND)
                            .repeat()
                            .set_speed(rate)
                            .set_seek_time(held.offset);
                    }
                }
                // A path that ended under the start stops now (mode 2 with state 3: mode 8).
                Kind::Start => {
                    if walker.motion == Motion::Stopping {
                        let remaining = distance_to_end(&walker, at.translation);
                        let stop = clip_of(stop_row_of(&walker)).map(|s| (s, remaining));
                        began = enter_stop(
                            &mut commands,
                            entity,
                            &mut walker,
                            &at,
                            stop,
                            player.as_deref_mut(),
                            transitions.as_deref_mut(),
                        );
                    }
                }
                // Back to the pause, unless something else has taken the creature's clip meanwhile.
                Kind::Stop | Kind::Turn => {
                    if walker.motion == Motion::Stopping {
                        walker.set_state(Motion::Idle);
                    }
                    if let (Some(p), Some(player), Some(transitions)) =
                        (performer, player.as_deref_mut(), transitions.as_deref_mut())
                        && transitions.main() == Some(held.node)
                    {
                        transitions
                            .play(player, p.pause, crate::scripting::performer::MOVE_BLEND)
                            .repeat();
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
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            );
        }

        // A new move cuts a stop or a turn at once: its clip and its root motion (`UpdateMotion` from mode 8 or 0x10 to
        // the start, `PlayTransition`'s reset of the clip held, 0x00A6A2B0).
        if moving && matches!(walker.motion, Motion::Stopping | Motion::Turning) {
            if walker.held.take().is_some() && root.is_some() {
                commands.entity(entity).remove::<RootMotion>();
                root = None;
            }
            walker.set_state(Motion::Idle);
        }

        // Setting off (`UpdateMotion`'s mode 4, `EnterStart`): the stop clip named is forgotten; a run out of combat plays
        // its start by the angle to its way, the creature's speed at once at its run's; else (a walk, a fight) its cycle.
        if moving && walker.motion == Motion::Idle {
            walker.set_state(Motion::Moving);
            walker.stop_row = 0;
            walker.turning = None;
            let angle = if way.length_squared() > 1e-6 {
                turn_between(walker.facing, f32::atan2(-way.x, way.y))
            } else {
                0.0
            };
            let (row, yaw_scale) = start_row(angle.abs().to_degrees(), angle > 0.0, run);
            match (clip_of(row), player.as_deref_mut(), transitions.as_deref_mut()) {
                (Some((node, gad, totals)), Some(player), Some(transitions)) => {
                    let scale = start_translation_scale(distance_to_end(&walker, at.translation), totals.travel);
                    debug!(
                        "start row {row} at {:.3?}: angle {:.1}, translation x{scale:.3}, yaw x{yaw_scale:.3}",
                        at.translation,
                        angle.to_degrees()
                    );
                    commands.entity(entity).insert(RootMotion::start(
                        gad,
                        at.translation,
                        walker.facing,
                        scale,
                        yaw_scale,
                        1.0,
                    ));
                    transitions.play(player, node, crate::scripting::performer::MOVE_BLEND);
                    let offset = performer.and_then(|p| p.offsets.get(&row)).copied().unwrap_or(0.0);
                    walker.held = Some(Held {
                        kind: Kind::Start,
                        row,
                        node,
                        offset,
                    });
                    began = true;
                }
                (None, Some(player), Some(transitions)) => {
                    if let Some((cycle, rate)) = performer.and_then(|p| p.cycle(walker.running)) {
                        transitions
                            .play(player, cycle, crate::scripting::performer::MOVE_BLEND)
                            .repeat()
                            .set_speed(rate);
                    }
                }
                _ => {}
            }
        }

        // A standing turn (state 4, `SetDesiredFacing` 0x00A638B0 from idle, the angle over 0.999999 degrees, no clip
        // held): out of combat, over 30 degrees, its turn clip at a rate that makes it last angle / 120 s, its turn made
        // the angle.
        if !moving
            && walker.motion == Motion::Idle
            && let Some(target) = walker.turning
            && root.is_none()
        {
            let angle = turn_between(walker.facing, target);
            let degrees = angle.abs().to_degrees();
            if degrees > TURN_ANGLE {
                walker.set_state(Motion::Turning);
                if let Some(row) = turn_row(degrees, angle > 0.0)
                    && let (Some((node, gad, totals)), Some(player), Some(transitions)) =
                        (clip_of(row), player.as_deref_mut(), transitions.as_deref_mut())
                {
                    let rate = turn_rate(totals.length, degrees, performer.is_some_and(|p| p.in_combat()));
                    let yaw_scale = turn_yaw_scale(degrees, totals.end_yaw);
                    debug!("turn row {row}: {degrees:.1} degrees, rate {rate:.3}, yaw x{yaw_scale:.3}");
                    commands.entity(entity).insert(RootMotion::start(
                        gad,
                        at.translation,
                        walker.facing,
                        1.0,
                        yaw_scale,
                        rate,
                    ));
                    transitions
                        .play(player, node, crate::scripting::performer::MOVE_BLEND)
                        .set_speed(rate);
                    walker.held = Some(Held {
                        kind: Kind::Turn,
                        row,
                        node,
                        offset: 0.0,
                    });
                    began = true;
                }
            } else {
                walker.turning = None;
            }
        }

        // The speed: toward the walking (or running) speed while there is a way to go; at once while a start clip plays;
        // 0 at once when it stops or stands. A mover in state 1 whose path was dropped by a retarget (`StopMovement(false)`,
        // 0x006A9430, flag 3 of the move update 0x007A9130) has no way to go for the updates its new search takes: the
        // controller's Update (0x00A644E0) calls FollowPath, which calls UpdateSpeed (0x00A635D0), only with a path
        // point, so the speed it had is kept and the new path goes on from it, not from a standstill.
        let starting = walker.held.is_some_and(|h| h.kind == Kind::Start);
        if walker.motion != Motion::Moving {
            walker.speed = 0.0;
        } else if !moving {
            // Kept.
        } else if starting {
            walker.speed = pace;
        } else {
            let previous = Vec2::from_angle(walker.facing + std::f32::consts::FRAC_PI_2);
            if way.length_squared() > 1e-6 && previous.dot(way) < 0.0 && walker.speed > 0.0 {
                walker.speed = pace;
            } else {
                walker.speed = eased_speed(walker.speed, pace, dt);
            }
        }
        // Whether its run weighs more than its walk (`OnAnimEvent`'s test, the motion class running: the blend above 0.5,
        // 0x00A6A7E0; the blend is Run = speed / Game_RunSpeed past the walk speed, 1 in combat, 0x00A69B50).
        let combat =
            performer.is_some_and(|p| p.exploring.as_ref().and_then(|s| s.run).map(|(node, _)| node) != walker.run);
        let blend =
            crate::creature::motion::run_blend(walker.speed, walker.walk_speed, walker.run_speed, combat, false);
        walker.run_dominant =
            crate::creature::motion::motion_class(moving, false, blend) == crate::creature::motion::MotionClass::Run;

        // The step along the way, toward its next waypoint: the movement controller's target for the frame, which the
        // creature's controller then moves it toward (0x006B6880); the stop's band tested first (`FollowPath`), against
        // the straight distance left before the step.
        // A run out of combat climbs slower: `MovementController::CornerFactor` 0x00A63450 (from `FollowPath` 0x00A64350) is
        // the ground's slope under its facing, its step and the speed the animation is given times it.
        let slope = if moving
            && walker.motion == Motion::Moving
            && walker.running
            && performer.is_none_or(|p| !p.in_combat())
        {
            let normal = ground
                .as_deref()
                .and_then(|g| g.probe(at.translation.to_array()))
                .map_or(Vec3::Z, |hit| Vec3::from_array(hit.normal));
            // `FollowPath`'s heading is the creature's facing; `StepPosition`'s the desired direction it steps along.
            let heading = drive.unwrap_or_else(|| Vec2::from_angle(walker.facing + std::f32::consts::FRAC_PI_2));
            slope_factor(normal, heading.extend(0.0))
        } else {
            1.0
        };
        let (next, reaches) = if moving && walker.motion == Motion::Moving {
            match drive {
                // `StepPosition` (0x00A63D50): the position moves by `StepLength` (0x00A63100: speed x the frame's ms x 0.001)
                // times `CornerFactor` (0x00A63450, `slope_factor`, called with the desired direction, +0x80, as its heading)
                // along the desired direction; no waypoint is reached, and what the step meets (a wall, a creature) is the
                // capsule controller's below.
                Some(direction) => (step_position(here, direction, walker.speed * slope, dt), false),
                None => follow(here, way, walker.speed * dt * slope),
            }
        } else {
            (here, false)
        };
        if moving && walker.motion == Motion::Moving && drive.is_none() {
            let remaining = distance_to_end(&walker, at.translation);
            let stop = clip_of(stop_row_of(&walker));
            let travel = stop.as_ref().map_or(0.0, |(_, _, t)| t.travel);
            let arrives = reaches && walker.next + 1 >= walker.path.len();
            if in_stop_band(remaining, travel) || arrives {
                // State 3: the path done, speed 0, the heading kept for the fast turn. A start clip under way is let end
                // first (its MvmtLock, 0.1 s into `pauserunf`, keeps mode 4 from the stop: INFERRED (#169), the lock's
                // events are not raised here, so a start is always taken as locked).
                walker.set_state(Motion::Stopping);
                walker.speed = 0.0;
                walker.heading = (way.length_squared() > 1e-6).then(|| f32::atan2(-way.x, way.y));
                if !starting {
                    began |= enter_stop(
                        &mut commands,
                        entity,
                        &mut walker,
                        &at,
                        stop.map(|s| (s, remaining)),
                        player.as_deref_mut(),
                        transitions.as_deref_mut(),
                    );
                }
                // With a clip its root motion carries the creature the rest of the way; without one the controller's
                // own step puts it at the path's end (`AdvanceAlongPath` 0x00A63F40).
                if began || starting {
                    walker.next = walker.path.len();
                }
                moving = walker.next < walker.path.len();
            }
        }

        // The facing, by the fast turn in every state but idle: toward the way, toward the way it was going while it
        // stops, toward the facing asked while it turns. While a clip holds the creature, the turn is handed to its root
        // motion (used where the clip has no turn of its own).
        let aim = walker.move_target.filter(|_| strafe.is_some()).and_then(|target| {
            let f = paragon_script::Functions::new(&mut script.bypass_change_detection().0);
            paragon_script::strafe::aim_point(&f, target, at.translation.to_array())
                .map(|p| Vec2::new(p[0] - at.translation.x, p[1] - at.translation.y))
                .filter(|d| d.length_squared() > 1e-6)
                .map(|d| f32::atan2(-d.x, d.y))
        });
        let toward = match walker.motion {
            // `TurnTowardMovement` (0x00A63B20) with a move target faces `DirectionToTarget` (0x00A63770: the target's strike
            // point from the creature), whichever way it steps.
            Motion::Moving if aim.is_some() => aim,
            Motion::Moving if way.length_squared() > 1e-6 => Some(f32::atan2(-way.x, way.y)),
            Motion::Stopping => walker.heading,
            Motion::Turning => walker.turning,
            _ => None,
        };
        let held_now = root.is_some() || began;
        if let Some(target) = toward {
            let turned = fast_turn(walker.facing, target, dt);
            if let Some(root) = root.as_deref_mut() {
                root.facing_delta = turned - walker.facing;
            } else if !began {
                walker.facing = turned;
                at.rotation = Quat::from_rotation_z(walker.facing);
            }
        } else if !moving
            && matches!(walker.motion, Motion::Idle | Motion::Moving)
            && !held_now
            && object.is_some_and(|o| !script.0.frozen.contains(&o.0))
        {
            // A facing set at once while it stands, or while its walk is done and the state not yet (an attacker's turn to its
            // target, attack.rs), is drawn too.
            let drawn = at.rotation.to_euler(EulerRot::ZYX).0;
            if turn_between(drawn, walker.facing).abs() > 1e-3 {
                at.rotation = Quat::from_rotation_z(walker.facing);
            }
        }
        // A standing turn ends once faced, its clip done (`MovementController::Update`, 0x00A645B3..0x00A645FD).
        if walker.motion == Motion::Turning
            && !held_now
            && walker
                .turning
                .is_none_or(|t| turn_between(walker.facing, t).abs().to_degrees() < TURN_ANGLE)
        {
            walker.set_state(Motion::Idle);
            walker.turning = None;
        }
        // A stop with no clip held ends at once (the anim controller's mode 8 left, state 3 to 0).
        if walker.motion == Motion::Stopping && walker.held.is_none() && !held_now {
            walker.set_state(Motion::Idle);
            // The controller's mode 1 (`EndTransition` 0x00A6BF70, `0xA6BCC0`: a stop with no clip is a crossfade to the idle,
            // the Motion tree to 0 and the base idle back to 1) is the controller's own, whoever moved the creature: a
            // follower's follow has no command whose arrival would play the pause.
            if let (Some(pause), Some(player), Some(clips)) = (
                performer.map(|p| p.pause).or(walker.pause),
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            ) && hands_back_to_pause(clips.main(), pause, &move_nodes(&walker, ended_clip))
            {
                clips
                    .play(player, pause, crate::scripting::performer::MOVE_BLEND)
                    .repeat();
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
        let controlled = moving || walker.motion != Motion::Idle;
        // What the snap's search reads (0x00A630E0, World::moving): kept without waking what watches the world.
        if let Some(object) = object {
            let set = &mut script.bypass_change_detection().0.moving;
            if controlled {
                set.insert(object.0);
            } else {
                set.remove(&object.0);
            }
        }
        let cycle = if run { walker.run } else { walker.walk };

        // The walk and run cycles (animmove, the engine's movement tree): both play at one rate
        // from the speed, and weigh in by it: the run as speed over Game_RunSpeed once the speed is
        // past the walk speed, the walk as the rest, so a creature accelerating passes through the
        // two. The pause stops while they play; a start clip holds them back until it ends.
        if let Some(mut player) = player.filter(|_| !walker.held.is_some_and(|h| h.kind == Kind::Start)) {
            // The combat movement tree's strafe leaves weigh by the angle between the move direction and the facing while a
            // move target holds (`ComputeMoveFlags` 0x00A6A0B0, `UpdateStrafeWeights` 0x00A6B9B0, `UpdatePlayRate` 0x00A6B5D0:
            // the rate is the speed over Anim_CbtStrFSpeed); the run and walk cycles are let go.
            let strafing = strafe.is_some() && walker.speed > 0.01;
            let walking = walker.speed > 0.01 && cycle.is_some() && strafe.is_none();
            let rate = move_rate(
                walker.speed * slope,
                (walker.walk_speed, walker.clip_speed),
                (walker.run_speed, walker.run_clip_speed),
            );
            // A cycle the set is fading out (the main clip a transition clip took over from, `ClipSet::play`) is left to fade over
            // the blend, not stopped with the speed: the controller fades `Motion` out at its blend while the `Transition` clip
            // fades in (0x00A6B6C0, DAOLib dev/ANIMATION.md "Movement animation"), so a stop clip's first frames are drawn over
            // the stride, not over a bare pose.
            let fading =
                |node: AnimationNodeIndex, clips: Option<&ClipSet>| clips.is_some_and(|c| c.is_releasing(node));
            let blended = run && walker.walk.is_some() && walker.walk != walker.run;
            let run_weight = if run { blend } else { 1.0 };
            // The run's lean into a turn (creature/lean.rs; 0x00A6A9A0, 0x00A6B7A0): while running forward, out of combat
            // and unstrafed, at the run's speed, its weights `runf` 1 - |lean| and the lean's side |lean|, under the run's
            // own weight (the tree's `Run` over them: inferred, #169); not turning, the controller reset. The walk is
            // weighed by 1 - |lean| too.
            let heading = Vec2::from_angle(walker.facing + std::f32::consts::FRAC_PI_2);
            // Out of combat: its run is its exploring stance's (a creature with no commands has no combat).
            let exploring = !combat;
            let leaning = run && exploring && walker.run_lean.is_some() && walker.speed >= walker.run_speed - 1e-6;
            // The controller is asked only while leaning (0x00A6A9A0; the move flags' strafe bits it also tests are
            // set only in combat, 0x00A6A0B0); otherwise the lean is 0 and the controller keeps its state. It is
            // reset on entering idle and stop (EnterIdle 0x00A6ABF0, 0x00A6AD50).
            let lean = if leaning { walker.lean.update(dt, heading) } else { 0.0 };
            let (straight, left, right) = crate::creature::lean::Lean::weights(lean);
            // The shares the exe gives the cycles (they total 1 while leaning). The clip set weighs the others relative to
            // the main clip's, which the fades leave what they leave (ClipSet::set_shares; the exe's own weights are
            // absolute; review of #368, finding 2).
            let mut shares: Vec<(AnimationNodeIndex, f32)> = Vec::new();
            if let Some((left_node, right_node)) = walker.run_lean {
                for (node, weight) in [(left_node, left), (right_node, right)] {
                    if walking && leaning && weight > 0.0 {
                        if !player.is_playing_animation(node) {
                            player.play(node).repeat();
                        }
                        if let Some(active) = player.animation_mut(node) {
                            active.set_speed(rate);
                            shares.push((node, weight * run_weight));
                        }
                    } else if player.is_playing_animation(node) && !fading(node, transitions.as_deref()) {
                        player.stop(node);
                    }
                }
            }
            for (node, weight) in [
                (walker.walk, (if blended { 1.0 - run_weight } else { 1.0 }) * straight),
                (walker.run, run_weight * straight),
            ] {
                let Some(node) = node else { continue };
                let wanted = walking && (Some(node) == cycle || blended);
                if wanted {
                    if !player.is_playing_animation(node) {
                        player.play(node).repeat();
                    }
                    if let Some(active) = player.animation_mut(node) {
                        active.set_speed(rate);
                        shares.push((node, weight));
                    }
                } else if player.is_playing_animation(node) && !fading(node, transitions.as_deref()) {
                    player.stop(node);
                }
            }
            if let Some(set) = walker.strafe {
                let face = Vec2::from_angle(walker.facing + std::f32::consts::FRAC_PI_2);
                let mover = way.normalize_or_zero();
                let (angle, cross) = if mover == Vec2::ZERO {
                    (0.0, 0.0)
                } else {
                    (
                        mover.dot(face).clamp(-1.0, 1.0).acos().to_degrees(),
                        mover.x * face.y - mover.y * face.x,
                    )
                };
                let weights = paragon_script::strafe::weights(paragon_script::strafe::strafe(angle, cross));
                let strafe_rate = walker.speed / set.clip_speed.max(0.01);
                if strafing && let Some(clips) = transitions.as_deref_mut() {
                    // The first leaf is the main clip: the others weigh against it (`ClipSet`'s shares).
                    if clips.main() != Some(set.nodes[0]) {
                        clips
                            .play(&mut player, set.nodes[0], crate::scripting::performer::MOVE_BLEND)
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
                                    .play(&mut player, cycle, crate::scripting::performer::MOVE_BLEND)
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
        if reaches && walker.next < walker.path.len() {
            walker.next += 1;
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
                data.as_ref().map(|d| d as &dyn paragon_script::Data),
                o.0,
                &positions,
                at.translation,
                next,
                &mut walker,
                dt,
            ),
            // A walker outside the script world (a level shown alone) takes the ray.
            (Some(g), None) => next.extend(g.walk_height([here.x, here.y, at.translation.z], [next.x, next.y])),
            (None, _) => {
                let (row, column) = grid.0.cell_of(next);
                next.extend(grid.0.height(row, column))
            }
        };
        if std::env::var_os("PARAGON_STRIDE_LOG").is_some() && walker.speed > 1.0 {
            let want = (next - here).length();
            let got = (feet.truncate() - here).length();
            if want > 0.005 && got < 0.3 * want {
                let mut near: Vec<(f32, u32)> = positions
                    .iter()
                    .filter(|(id, _)| Some(**id) != object.map(|o| o.0))
                    .map(|(id, p)| (Vec2::new(p[0], p[1]).distance(here), *id))
                    .filter(|(d, _)| *d < 1.6)
                    .collect();
                near.sort_by(|a, b| a.0.total_cmp(&b.0));
                eprintln!(
                    "STRIDE id={:?} at=({:.2},{:.2}) next=({:.2},{:.2}) speed={:.2} want={:.3} got={:.3} near={:?}",
                    object.map(|o| o.0),
                    here.x,
                    here.y,
                    next.x,
                    next.y,
                    walker.speed,
                    want,
                    got,
                    near
                );
            }
        }
        at.translation = feet;
        if let Some(o) = object {
            positions.insert(o.0, feet.to_array());
        }
    }
}

/// `MovementController::StepPosition` (0x00A63D50): the frame's target along the desired direction by `StepLength` (0x00A63100,
/// the speed times the frame's seconds), times the corner factor (1: see the call).
pub(crate) fn step_position(here: Vec2, direction: Vec2, speed: f32, dt: f32) -> Vec2 {
    here + direction * (speed * dt)
}

/// The path follower's frame (#291; `MovementController::AdvanceAlongPath` 0x00A63F40, from `FollowPath` 0x00A64350, which
/// `MoveUpdate` 0x007A9130 calls with the creature's position before `SetPosition` moves it there by its controller): from
/// `here`, with `way` to the next waypoint and `step` the frame's distance, the frame's target and whether the waypoint is
/// passed. A waypoint no farther than the step is the target and is passed at once (`AdvanceWaypoint` 0x00A63E10),
/// whatever the controller then does with the step; otherwise the target is the step along the way. So a waypoint the
/// controller holds a few centimetres short of (a wall's skin at a corner) is left behind and the next frame aims at the
/// one after, along which the controller slides on.
/// Not ported: the stop distance on the last waypoint (path +0x90) and the facing aimed past a waypoint within 0.5 m.
pub(crate) fn follow(here: Vec2, way: Vec2, step: f32) -> (Vec2, bool) {
    if way.length() <= step {
        (here + way, true)
    } else {
        (here + way.normalize_or_zero() * step, false)
    }
}

/// How far from a step's target another creature can be and still be met by the controller's sweep (its fall is
/// straight down): the most a frame's slide adds (20 m/s for a frame of a tenth of a second), two of the widest capsules
/// (a bronto's 0.9 m) and the skin, with room to spare.
const OBSTACLE_REACH: f32 = 6.0;

/// A creature's step to `next` by its controller (0x006B6880, from the creature update 0x006BBA30; the move of
/// PATHFINDING.md, "How a walking creature gets its z"): walls, placeables and the other creatures stop it or turn it
/// along them, and its place is the capsule's, its z the floor the capsule stands on. The walk's step is this, and so is a
/// root motion's for a victim (creature/root_motion.rs, `ApplyRootMotion` 0x006A3150's vtable 0x11c).
#[allow(clippy::too_many_arguments)]
pub(crate) fn controller_move(
    ground: &crate::movement::ground::Ground,
    script: &mut crate::scripting::ScriptWorld,
    data: Option<&dyn paragon_script::Data>,
    object: u32,
    positions: &std::collections::HashMap<u32, [f32; 3]>,
    at: Vec3,
    next: Vec2,
    walker: &mut Walker,
    dt: f32,
) -> Vec3 {
    let mut f = paragon_script::Functions::new(&mut script.0);
    f.data = data;
    let capsule = f.controller_of(object);
    let others = obstacles(&f, object, positions, next);
    // A step that found no ground left the capsule apart from the creature: it starts from there.
    let start = walker
        .capsule
        .take()
        .filter(|(was, _)| *was == at)
        .map_or(at, |(_, c)| c);
    let mut slide = walker.slide;
    let stepped = ground.controller_step(start.to_array(), [next.x, next.y], capsule, &others, &mut slide, dt);
    walker.slide = slide;
    if stepped.grounded {
        Vec3::from_array(stepped.feet)
    } else {
        // 0x006B2220's airborne branch (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y and
        // keeps its z, and the snap (0x006B1790 with 0) puts the capsule on the ground there, or at the
        // nearest safe place where it overlaps something, which the creature then takes too.
        let kept = Vec3::new(stepped.feet[0], stepped.feet[1], at.z);
        let snapped = Vec3::from_array(f.snap_placement(object, kept.to_array()));
        let creature = if snapped.truncate().distance(kept.truncate()) > 1e-3 {
            snapped
        } else {
            kept
        };
        walker.capsule = Some((creature, snapped));
        creature
    }
}

/// The other creatures' controllers a walker's moves meet (PhysX's `Controller::move` takes every other controller its
/// filter keeps; the game's keeps those whose interaction flag is not EXCLUDE, DAOLib dev/PATHFINDING.md, "The
/// controller's descriptor and its move"): the creatures of its area, at their places this frame, with
/// their capsules. A creature's flag is INCLUDE while its `+0x778` count is above 0 and its `+0x1AC` byte is set
/// (0x0069EB60; the count starts at 1, 0x006BA3A4), else EXCLUDE. INFERRED: `+0x1AC` (CCObject's vfunction 80,
/// 0x0069A950, which also adds the object to its area's physics) is taken as the object being active, and the count's
/// drop to 0 (0x006A0DF0, from an animation event, 0x006C0BF0) as death's; the count's other changes (sub-actions 37 and
/// 51, the CCCreature vfunctions 29 and 30, SetObjectProperty and 0x0069EBB0's other callers; DAOLib dev/PATHFINDING.md,
/// "The controller's descriptor and its move") are not modelled. The creatures farther than
/// [`OBSTACLE_REACH`] from the step's target are left out: the sweep cannot reach them.
fn obstacles(
    f: &paragon_script::Functions,
    object: u32,
    positions: &std::collections::HashMap<u32, [f32; 3]>,
    toward: Vec2,
) -> Vec<([f32; 3], paragon_script::Controller)> {
    let Some(area) = f.world.get(object).map(|o| o.area) else {
        return Vec::new();
    };
    f.world
        .ids()
        .into_iter()
        .filter(|&id| id != object)
        .filter_map(|id| {
            let o = f.world.get(id)?;
            if o.kind != paragon_script::ObjectType::Creature
                || o.area != area
                || !o.active
                || f.world.creature_dead(id)
                // An interaction's sub-action 53 sets the controller count to 0 (SetControllerInteractionCount 0x0069EBB0):
                // EXCLUDE, so no sweep meets it (scripting/interact.rs).
                || o.state.get(crate::scripting::interact::INTERACTION_COUNT) == Some(&0)
            {
                return None;
            }
            let feet = positions.get(&id).copied().unwrap_or(o.position);
            ((feet[0] - toward.x).hypot(feet[1] - toward.y) <= OBSTACLE_REACH).then(|| (feet, f.controller_of(id)))
        })
        .collect()
}

/// A route found at the start (PARAGON_ROUTE) is the creature's to walk, where there is one.
fn route_to_walker(route: Res<Route>, mut walkers: Query<&mut Walker, With<crate::world::level::Player>>) {
    if route.path.len() < 2 {
        return;
    }
    if let Ok(mut walker) = walkers.single_mut() {
        walker.path = route.path.clone();
        walker.next = 1;
    }
}

/// `MovementController::CornerFactor` (0x00A63450, from `FollowPath` 0x00A64350; the name misleads: it reads the ground's
/// slope): the share of a step a run out of combat takes, `d = -dot(ground normal, facing) * 0.65` (0.65, double 0x00B596D8),
/// none cut where `d` is not above 0 (level ground, or downhill), else `max(0, 1 - d)`. The normal is the creature's cached
/// ground (`RefreshGroundCache` 0x006954C0, +0x1B0, which the controller's input holds at +0x20), the facing its forward vector
/// (+0x130, the input's +0x10): running straight up a slope of 30 degrees takes 0.675 of the step.
pub(crate) fn slope_factor(normal: Vec3, facing: Vec3) -> f32 {
    let d = -normal.dot(facing.normalize_or_zero()) * 0.65;
    if d > 0.0 { (1.0 - d).max(0.0) } else { 1.0 }
}

#[cfg(test)]
mod physics_tests {
    use super::*;

    /// A run's step is cut climbing a slope only: level ground and downhill take all of it, straight up 30 degrees 0.675, and
    /// across the slope all of it.
    #[test]
    fn a_run_is_cut_climbing_a_slope() {
        let level = Vec3::Z;
        assert_eq!(slope_factor(level, Vec3::Y), 1.0);
        let slope = Vec3::new(0.0, -0.5, 0.866_025_4).normalize();
        assert!((slope_factor(slope, Vec3::Y) - (1.0 - 0.65 * 0.5)).abs() < 1e-5);
        assert_eq!(slope_factor(slope, Vec3::NEG_Y), 1.0);
        assert_eq!(slope_factor(slope, Vec3::X), 1.0);
    }

    /// A drive steps along its desired direction by the speed times the frame, with no waypoint to reach or stop at (a one-metre
    /// path's step was cut at the metre and ended at a cell not walkable).
    #[test]
    fn a_drive_steps_along_its_direction_with_no_end() {
        let mut at = Vec2::new(3.0, 4.0);
        for _ in 0..1000 {
            at = step_position(at, Vec2::X, 3.5, 0.01);
        }
        assert!((at - Vec2::new(38.0, 4.0)).length() < 1e-2, "{at}");
    }

    /// The speed eases at 8 m/s a second (`UpdateSpeed`): from rest to a 3.5 m/s run in 0.44 s, covering 0.77 m, not 3.5 m/s
    /// at once; and it never passes the speed wanted, up or down.
    #[test]
    fn the_set_off_eases_at_eight_metres_a_second_squared() {
        let dt = 1.0 / 100.0;
        let (mut speed, mut covered) = (0.0_f32, 0.0_f32);
        for frame in 1..=20 {
            speed = eased_speed(speed, 3.5, dt);
            covered += speed * dt;
            if frame == 10 {
                assert!((speed - 0.8).abs() < 1e-5, "{speed}");
            }
        }
        assert!((speed - 1.6).abs() < 1e-5 && covered < 0.2, "{speed} {covered}");
        for _ in 0..100 {
            speed = eased_speed(speed, 3.5, dt);
        }
        assert_eq!(speed, 3.5);
        assert_eq!(eased_speed(0.2, 0.0, 1.0), 0.0);
        assert!((eased_speed(3.5, 0.0, dt) - 3.42).abs() < 1e-5);
    }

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
        let controller = paragon_script::Controller::new(1.7, 0.5);
        let probe = paragon_script::SafeProbe {
            half: 0.3,
            others: vec![paragon_script::Placed {
                controller,
                feet: [0.0; 3],
            }],
            discs: vec![],
        };
        assert!(!ray_clear(None, &probe, [0.0; 3]));
        assert!(ray_clear(None, &probe, [2.0, 0.0, 0.0]));
        assert!(ray_clear(None, &probe, [0.0, 0.0, 3.0]));
        let point_probe = paragon_script::SafeProbe { half: 0.0, ..probe };
        assert!(!ray_clear(None, &point_probe, [0.0; 3]));
    }

    #[test]
    fn physx_safety_discs_keep_the_existing_flat_policy() {
        let probe = paragon_script::SafeProbe {
            half: 0.3,
            others: vec![],
            discs: vec![([0.5, 0.0], 0.3), ([2.0, 3.0], 0.1)],
        };
        assert!(!creatures_clear(&probe, [0.0; 2]));
        assert!(creatures_clear(&probe, [-2.0, 0.0]));
        for x in -15..=15 {
            for y in -15..=15 {
                let at = [x as f32 * 0.17, y as f32 * 0.17];
                assert_eq!(creatures_clear(&probe, at), probe.creatures_clear(at), "at {at:?}");
            }
        }
    }
}
