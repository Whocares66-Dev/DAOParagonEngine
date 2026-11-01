//! Walking a level, its beginnings (dev/FEASIBILITY.md's milestone 4): the walk
//! grid read at start-up, an overlay of its walkable cells (Ctrl+F3), and paths over
//! it from clicks (a left click sets the start, the next the goal; the path is
//! drawn until the next pair). Bevy's space throughout but where the grid is asked,
//! the game's (x, y, z) being Bevy's (x, z, -y).

use crate::movement::walkgrid::WalkGrid;
use crate::world::level::{Install, LevelName, Walker};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::sync::{Arc, RwLock};

pub struct WalkPlugin;

impl Plugin for WalkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Route>()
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
                    walk,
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
    let centre = Vec2::new(at[0], at[1]);
    let mover = crate::movement::walkgrid::Mover::default();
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
    Vec3::new(p.x, p.z, -p.y)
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
        let game = Vec3::new(p.x, -p.z, p.y);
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
    // commands.gda row 20, issue_move). Run or walked as
    // the party's run/walk toggle (+0x4A8) says.
    if let Ok((at, mut walker, object)) = walkers.single_mut() {
        if let Some(object) = object {
            let w = &mut world.0;
            if w.creature_dead(object.0) {
                return;
            }
            let ground = |spot: [f32; 3], toward: [f32; 3]| crate::movement::follow::free_toward(&grid.0, spot, toward);
            let run = w.party_state.run;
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

/// The angle between two facings, radians, -pi to pi.
fn turn_between(from: f32, to: f32) -> f32 {
    (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// A creature along its path as the engine's mover takes one (lib-agent's reading, 2026-10-17):
/// - its speed eases toward its walking speed (apr_base's Game_WalkSpeed) at 8 m/s², and jumps to
///   it when the way turns against the way it was going (0x00A635D0);
/// - its facing turns toward its way by at most dt x 180 degrees / (0.4 - 0.28 x |angle| / 180)
///   a frame, so a half turn takes about 0.12 s and a small one 0.4 s for the whole of it
///   (0x00A63B20); a model looks along its +y at a facing of 0 (seen 2026-10-17);
/// - its walk cycle plays at its speed over the speed the cycle covers at its own rate
///   (Game_WalkSpeed over Anim_WalkSpeed, 1 for the humanoids), and stops with it;
/// - its place is its capsule controller's (0x006B6880, 0x006B2220: `Ground::controller_step`, ground/controller.rs):
///   the step taken toward its way, stopped or turned by walls, placeables and other creatures, its z the floor the
///   capsule stands on; the grid's height only where the level has no collision; a creature standing with no move or
///   turn is not moved, its z kept (#177);
/// - no creature moves while the world is held (a cutscene): the mover is the creature update's
///   (0x006BB9CA), which the held world does not run (`World::update_held`); a cut's actors move by its tracks.
fn walk(
    time: Res<Time>,
    grid: Option<Res<Grid>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut walkers: Query<
        (
            &mut Transform,
            &mut Walker,
            Option<&mut AnimationPlayer>,
            Option<&crate::scripting::performer::Performer>,
            Option<&crate::scripting::ScriptObject>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
    mut script: ResMut<crate::scripting::ScriptWorld>,
    install: Option<Res<Install>>,
) {
    let Some(grid) = grid else { return };
    if script.0.world_held() {
        return;
    }
    let data = install
        .as_deref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    let dt = time.delta_secs();
    let clock = crate::scripting::creature_clock(&script);
    // Where each drawn creature stands this frame, kept as each walker moves: the obstacles of the walkers after it.
    let mut positions: std::collections::HashMap<u32, [f32; 3]> = walkers
        .iter()
        .filter_map(|(at, _, _, _, object)| object.map(|o| (o.0, at.translation.to_array())))
        .collect();
    for (mut at, mut walker, player, performer, object) in &mut walkers {
        let moving = walker.next < walker.path.len();
        // The capsule is moved only while the movement controller has a state (#177): the creature
        // update calls the controller 0x00A644E0 (at 0x006BB9CA) and moves the capsule (0x006B6880, at
        // 0x006BBA39) only when it answers true, and it answers false in state 0 (its +0xF0), a
        // creature with no move or turn. A creature standing so keeps its z as placed or loaded.
        let controlled = moving || walker.turning.is_some();
        // What the snap's search reads (0x00A630E0, World::moving): kept without waking what watches the world.
        if let Some(object) = object {
            let set = &mut script.bypass_change_detection().0.moving;
            if controlled {
                set.insert(object.0);
            } else {
                set.remove(&object.0);
            }
        }
        let here = at.translation.truncate();
        let way = walker
            .path
            .get(walker.next)
            .map(|t| t.truncate() - here)
            .unwrap_or(Vec2::ZERO);

        // #34: its run (speed and cycle) where its move runs and it has one, else its walk.
        let run = walker.running && walker.run.is_some();
        let (cycle, other, pace, _clip_speed) = if run {
            (walker.run, walker.walk, walker.run_speed, walker.run_clip_speed)
        } else {
            (walker.walk, walker.run, walker.walk_speed, walker.clip_speed)
        };
        // The speed: toward the walking (or running) speed while there is a way to go, toward 0 at
        // its end.
        let wanted = if moving { pace } else { 0.0 };
        // At the end of its way it stops where it is, its run's stop clip playing in place (animmove:
        // the controller sets state 3 and speed 0 as the remaining distance falls to the stop clip's
        // travel, which is nil), not running on the spot while its speed falls.
        if !moving {
            walker.speed = 0.0;
        }
        let previous = Vec2::from_angle(walker.facing + std::f32::consts::FRAC_PI_2);
        if moving && way.length_squared() > 1e-6 && previous.dot(way) < 0.0 && walker.speed > 0.0 {
            walker.speed = wanted;
        } else {
            let change = ACCELERATION * dt;
            walker.speed += (wanted - walker.speed).clamp(-change, change);
        }

        // The facing: toward the way, or standing toward the facing a turn asks for, as fast as
        // the angle allows.
        let toward = if way.length_squared() > 1e-6 {
            Some(f32::atan2(-way.x, way.y))
        } else {
            walker.turning
        };
        if let Some(target) = toward {
            let angle = turn_between(walker.facing, target);
            if walker.turning.is_some() && !moving && angle.abs() < 1e-3 {
                walker.turning = None;
            }
            let degrees = angle.abs().to_degrees();
            if !moving && walker.turning.is_some() {
                // A standing turn, as the game's creatures turn when told a facing (measured in
                // play with Eluvian's GetFacing after SetFacing, 2026-10-18: 45 degrees in about
                // 0.22 s, 90 in 0.3 to 0.4, 120 in 0.45, 180 in 0.7, an S-curve): its angular
                // speed rises by 3500 degrees a second a second to 360 and falls to stop on the
                // facing. Not the 0.15 s of the mover's fast turn (animmove's reading).
                let rise = 3500.0f32.to_radians();
                let wanted = 360.0f32.to_radians().min((2.0 * rise * angle.abs()).sqrt());
                let change = rise * dt;
                walker.turn_speed += (wanted - walker.turn_speed).clamp(-change, change);
                let step = (walker.turn_speed * dt).min(angle.abs());
                walker.facing += angle.signum() * step;
                if angle.abs() - step < 1e-3 {
                    walker.facing = target;
                    walker.turn_speed = 0.0;
                }
            } else {
                walker.turn_speed = 0.0;
                let most = (dt * 180.0 / (0.4 - 0.28 * degrees / 180.0)).to_radians();
                walker.facing += angle.clamp(-most, most);
            }
        }
        at.rotation = Quat::from_rotation_z(walker.facing);

        // The walk and run cycles (animmove, the engine's movement tree): both play at one rate
        // from the speed, and weigh in by it: the run as speed over Game_RunSpeed once the speed is
        // past the walk speed, the walk as the rest, so a creature accelerating passes through the
        // two. The pause stops while they play; a start clip holds them back for its length, timed on the creatures'
        // clock (`Performer::begin_move` sets `hold_until` from it: `scripting::creature_clock`).
        if let Some(mut player) = player.filter(|_| clock >= walker.hold_until) {
            let walking = walker.speed > 0.01 && cycle.is_some();
            let rate = move_rate(
                walker.speed,
                (walker.walk_speed, walker.clip_speed),
                (walker.run_speed, walker.run_clip_speed),
            );
            let blended = run && walker.walk.is_some() && walker.walk != walker.run;
            let run_weight = if run && walker.speed > walker.walk_speed {
                (walker.speed / walker.run_speed.max(0.01)).min(1.0)
            } else if run {
                0.0
            } else {
                1.0
            };
            // The run's lean into a turn (creature/lean.rs; 0x00A6A9A0, 0x00A6B7A0): while running forward, out of combat
            // and unstrafed, at the run's speed, its weights `runf` 1 - |lean| and the lean's side |lean|, under the run's
            // own weight (the tree's `Run` over them: inferred, #169); not turning, the controller reset. The walk is
            // weighed by 1 - |lean| too.
            let heading = Vec2::from_angle(walker.facing + std::f32::consts::FRAC_PI_2);
            // Out of combat: its run is its exploring stance's (a creature with no commands has no combat).
            let exploring =
                performer.is_none_or(|p| p.exploring.as_ref().and_then(|s| s.run).map(|(node, _)| node) == walker.run);
            let leaning = run && exploring && walker.run_lean.is_some() && walker.speed >= walker.run_speed - 1e-6;
            if leaning {
                walker.lean.update(dt, heading);
            } else {
                walker.lean.reset();
            }
            let (straight, left, right) = walker.lean.weights();
            if let Some((left_node, right_node)) = walker.run_lean {
                for (node, weight) in [(left_node, left), (right_node, right)] {
                    if walking && leaning && weight > 0.0 {
                        if !player.is_playing_animation(node) {
                            player.play(node).repeat();
                        }
                        if let Some(active) = player.animation_mut(node) {
                            active.set_speed(rate);
                            active.set_weight(weight * run_weight);
                        }
                    } else if player.is_playing_animation(node) {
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
                        if blended || straight < 1.0 {
                            active.set_weight(weight);
                        }
                    }
                } else if player.is_playing_animation(node) {
                    player.stop(node);
                }
            }
            let _ = other;
            // The pause stops while walking. A creature that carries out commands (the hero) has
            // its pause back from them, not from here: its cast, its swing, its stance are not to be
            // stood over by the pause.
            if let Some(pause) = walker.pause {
                if walking {
                    player.stop(pause);
                } else if performer.is_none() && !player.is_playing_animation(pause) {
                    player.play(pause).repeat();
                }
            }
        }

        // The step along the way, toward its next waypoint: the movement controller's target for the frame, which the
        // creature's controller then moves it toward (0x006B6880).
        let (next, reaches) = if moving {
            follow(here, way, walker.speed * dt)
        } else {
            (here, false)
        };
        if !controlled {
            continue;
        }
        let feet = match (&ground, object) {
            // Its controller (0x006B1ED0's capsule, by its appearance and whether it is in the active party): walls,
            // placeables and the other creatures stop it or turn it along them, and its place is the capsule's.
            (Some(g), Some(o)) => {
                let mut f = paragon_script::Functions::new(&mut script.bypass_change_detection().0);
                f.data = data.as_ref().map(|d| d as &dyn paragon_script::Data);
                let capsule = f.controller_of(o.0);
                let others = obstacles(&f, o.0, &positions, next);
                // A step that found no ground left the capsule apart from the creature: it starts from there.
                let start = walker
                    .capsule
                    .take()
                    .filter(|(was, _)| *was == at.translation)
                    .map_or(at.translation, |(_, c)| c);
                let mut slide = walker.slide;
                let stepped = g.controller_step(start.to_array(), [next.x, next.y], capsule, &others, &mut slide, dt);
                walker.slide = slide;
                if stepped.grounded {
                    Vec3::from_array(stepped.feet)
                } else {
                    // 0x006B2220's airborne branch (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y and
                    // keeps its z, and the snap (0x006B1790 with 0) puts the capsule on the ground there, or at the
                    // nearest safe place where it overlaps something, which the creature then takes too.
                    let kept = Vec3::new(stepped.feet[0], stepped.feet[1], at.translation.z);
                    let snapped = Vec3::from_array(f.snap_placement(o.0, kept.to_array()));
                    let creature = if snapped.truncate().distance(kept.truncate()) > 1e-3 {
                        snapped
                    } else {
                        kept
                    };
                    walker.capsule = Some((creature, snapped));
                    creature
                }
            }
            // A walker outside the script world (a level shown alone) takes the ray.
            (Some(g), None) => next.extend(g.walk_height([here.x, here.y, at.translation.z], [next.x, next.y])),
            (None, _) => {
                let (row, column) = grid.0.cell_of(next);
                next.extend(grid.0.height(row, column))
            }
        };
        // Passed where [`follow`] says, whatever the controller made of the step.
        if reaches {
            walker.next += 1;
        }
        at.translation = feet;
        if let Some(o) = object {
            positions.insert(o.0, feet.to_array());
        }
    }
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

#[cfg(test)]
mod physics_tests {
    use super::*;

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
