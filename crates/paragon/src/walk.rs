//! Walking a level, its beginnings (dev/FEASIBILITY.md's milestone 4): the walk
//! grid read at start-up, an overlay of its walkable cells (F3), and paths over
//! it from clicks (a left click sets the start, the next the goal; the path is
//! drawn until the next pair). Bevy's space throughout but where the grid is asked,
//! the game's (x, y, z) being Bevy's (x, z, -y).

use crate::level::{Install, LevelName, Walker};
use crate::walkgrid::WalkGrid;
use bevy::asset::RenderAssetUsages;
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

pub struct WalkPlugin;

impl Plugin for WalkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Route>()
            .insert_resource(Follow(std::env::var_os("PARAGON_FOLLOW").is_some()))
            .add_systems(
                Startup,
                (
                    read_grid.after(crate::level::spawn_level),
                    crate::level::spawn_character,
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
                    toggle_follow,
                    follow.after(walk),
                ),
            );
    }
}

/// The level's walk grid, where its layout has one.
#[derive(Resource)]
pub struct Grid(pub WalkGrid);

/// The overlay of walkable cells.
#[derive(Component)]
struct Overlay;

/// The clicked ends and the path between them, in the level's space.
#[derive(Resource, Default)]
struct Route {
    start: Option<Vec2>,
    path: Vec<Vec3>,
}

fn bevy_space(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.z, -p.y)
}

fn read_grid(
    mut commands: Commands,
    mut route: ResMut<Route>,
    install: Res<Install>,
    level: Res<LevelName>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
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
        match grid.find_path(from, to) {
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
    if keys.just_pressed(KeyCode::F3) {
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
    let step = grid.cell * 0.25;
    let mut previous_above = true;
    for i in 0..4000 {
        let p = ray.origin + *ray.direction * (i as f32 * step);
        let game = Vec3::new(p.x, -p.z, p.y);
        let (row, column) = grid.cell_of(game.truncate());
        let above = game.z > grid.height(row, column);
        if previous_above && !above && grid.walkable(row, column) {
            return Some(game.truncate());
        }
        previous_above = above;
    }
    None
}

fn click_route(
    mouse: Res<ButtonInput<MouseButton>>,
    grid: Option<Res<Grid>>,
    window: Query<&Window, With<PrimaryWindow>>,
    camera: Query<(&Camera, &GlobalTransform)>,
    mut route: ResMut<Route>,
    mut walkers: Query<(&Transform, &mut Walker)>,
) {
    let Some(grid) = grid else { return };
    if !mouse.just_pressed(MouseButton::Left) {
        return;
    }
    let (Ok(window), Ok((camera, eye))) = (window.single(), camera.single()) else {
        return;
    };
    let Some(cursor) = window.cursor_position() else { return };
    let Ok(ray) = camera.viewport_to_world(eye, cursor) else {
        return;
    };
    let Some(hit) = ground_hit(&grid.0, ray) else {
        info!("no walkable ground under the cursor");
        return;
    };
    // With a creature in the level, a click is where it walks to.
    if let Ok((at, mut walker)) = walkers.single_mut() {
        match grid.0.find_path(at.translation.truncate(), hit) {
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
        Some(start) => match grid.0.find_path(start, hit) {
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

/// Walking speed, metres a second, for a creature whose walk cycle does not travel (or has none).
const WALK_SPEED: f32 = 2.0;

/// A creature along its path: toward the next waypoint at walking speed, turned to face its way
/// (a model looks along its +y at rest: seen 2026-10-17, the ogre walked backwards turned the other
/// way), standing on the grid's height.
fn walk(
    time: Res<Time>,
    grid: Option<Res<Grid>>,
    mut walkers: Query<(&mut Transform, &mut Walker, Option<&mut AnimationPlayer>)>,
) {
    let Some(grid) = grid else { return };
    for (mut at, mut walker, player) in &mut walkers {
        // The walk cycle plays while there is a way to go, and stops with the creature.
        let moving = walker.next < walker.path.len();
        if let (Some(mut player), Some(walk)) = (player, walker.walk) {
            if moving && !player.is_playing_animation(walk) {
                player.play(walk).repeat();
            } else if !moving && player.is_playing_animation(walk) {
                player.stop(walk);
            }
        }
        let Some(&target) = walker.path.get(walker.next) else {
            continue;
        };
        let here = at.translation.truncate();
        let way = target.truncate() - here;
        let speed = if walker.speed > 0.1 { walker.speed } else { WALK_SPEED };
        let step = speed * time.delta_secs();
        let next = if way.length() <= step {
            walker.next += 1;
            target.truncate()
        } else {
            here + way.normalize() * step
        };
        if way.length_squared() > 1e-6 {
            at.rotation = Quat::from_rotation_z(f32::atan2(-way.x, way.y));
        }
        let (row, column) = grid.0.cell_of(next);
        at.translation = next.extend(grid.0.height(row, column));
    }
}

/// A route found at the start (PARAGON_ROUTE) is the creature's to walk, where there is one.
fn route_to_walker(route: Res<Route>, mut walkers: Query<&mut Walker>) {
    if route.path.len() < 2 {
        return;
    }
    if let Ok(mut walker) = walkers.single_mut() {
        walker.path = route.path.clone();
        walker.next = 1;
    }
}

/// Whether the camera follows the creature (F flips it; PARAGON_FOLLOW from the start).
#[derive(Resource)]
struct Follow(bool);

fn toggle_follow(keys: Res<ButtonInput<KeyCode>>, mut following: ResMut<Follow>) {
    if keys.just_pressed(KeyCode::KeyF) {
        following.0 = !following.0;
    }
}

/// The camera behind and above the creature, looking the way it faces, as the game's explore
/// camera sits: four metres back and two and a half up, at its chest. The free camera rests meanwhile.
fn follow(
    following: Res<Follow>,
    walkers: Query<&GlobalTransform, With<Walker>>,
    mut cameras: Query<(&mut Transform, Option<&mut FreeCameraState>), With<Camera3d>>,
) {
    let Ok(walker) = walkers.single() else { return };
    for (mut camera, state) in &mut cameras {
        if let Some(mut state) = state {
            state.enabled = !following.0;
        }
        if !following.0 {
            continue;
        }
        let at = walker.translation();
        // The model's +y (its local frame is the game's), taken to Bevy's space by its global turn.
        let ahead = walker.rotation() * Vec3::Y;
        let ahead = Vec3::new(ahead.x, 0.0, ahead.z).normalize_or(Vec3::NEG_Z);
        let eye = at - ahead * 4.0 + Vec3::Y * 2.5;
        *camera = Transform::from_translation(eye).looking_at(at + Vec3::Y * 1.5, Vec3::Y);
    }
}
