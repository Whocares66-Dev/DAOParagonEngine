//! The level's grid read, its overlay drawn, and the route of a click.

use crate::movement::ground::walk_scene;
use crate::movement::walk::LevelGrid;
use crate::movement::walkgrid::SceneOf;
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{Install, LevelName, Walker};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use paragon_core::ai::pathfinding::{area_grids::AreaGrids, grid::WalkGrid};

/// The overlay of walkable cells.
#[derive(Component)]
pub(crate) struct Overlay;

/// The clicked ends and the path between them, in the level's space.
#[derive(Resource, Default)]
pub struct Route {
    start: Option<Vec2>,
    pub(super) path: Vec<Vec3>,
}

fn bevy_space(p: Vec3) -> Vec3 {
    crate::coords::to_bevy(p)
}

/// A walk grid, its debug overlay mesh, and static collision scene parsed off the main thread during background load
/// preparation.
pub(crate) struct PreparedWalkGrid {
    pub(crate) level: String,
    pub(crate) ground: Option<crate::movement::ground::Ground>,
    pub(crate) grid: Result<(WalkGrid, Mesh), String>,
}

/// Holds a background-parsed walk grid until the load swap installs it into ECS.
#[derive(Resource, Default)]
pub(crate) struct PreparsedWalkGrid(pub(crate) Option<PreparedWalkGrid>);

/// Pure I/O and CPU parse of `<level>.arl` (walk grid, overlay mesh, and static collision / room graph), safe to run
/// on the task pool.
pub(crate) fn prepare_grid(
    install: &std::sync::Arc<paragon_assets::Index>,
    level: &str,
    collision_enabled: bool,
) -> PreparedWalkGrid {
    let ground = Some(crate::movement::ground::Ground::prepare_with_collision(
        install,
        level,
        collision_enabled,
    ));
    let grid = install
        .read(&format!("{level}.arl"))
        .and_then(|b| crate::movement::walkgrid::read(&b))
        .map(|grid| {
            let mesh = overlay_mesh(&grid);
            (grid, mesh)
        })
        .map_err(|e| e.to_string());
    PreparedWalkGrid {
        level: level.to_owned(),
        ground,
        grid,
    }
}

pub fn read_grid(
    mut commands: Commands,
    mut route: ResMut<Route>,
    settings: Option<Res<crate::settings::Settings>>,
    install: Res<Install>,
    level: Res<LevelName>,
    trees: Option<Res<crate::render::trees::TreeActors>>,
    mut preparsed: Option<ResMut<PreparsedWalkGrid>>,
    roots: Query<Entity, With<crate::world::level::LevelRoot>>,
    overlays: Query<Entity, With<Overlay>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    use crate::movement::ground::{Ground, attach_to_physics_scene};

    let _phase = paragon_assets::profile::phase("read_grid (self)");
    for entity in &overlays {
        commands.entity(entity).try_despawn();
    }
    let collision_enabled = settings.as_ref().is_none_or(|s| !s.no_ground);
    let mut prepared = preparsed.as_mut().and_then(|slot| {
        slot.0
            .as_ref()
            .is_some_and(|p| p.level.eq_ignore_ascii_case(&level.0))
            .then(|| slot.0.take())
            .flatten()
    });
    // The level's collision, for the ground under a creature (issue #72). The trees' actors, which vanilla makes as
    // each tree is placed (render/trees.rs), go in the area's scene unless its static physics is loaded
    // (`attach_to_physics_scene`, 0x00531E90): so not in a level's own scene.
    // The area's one scene, its static physics in it or not.
    let ground = match prepared.as_mut().and_then(|p| p.ground.take()) {
        Some(ground) => {
            ground.activate();
            ground
        }
        None => Ground::read_with_collision(&install.0, &level.0, collision_enabled),
    };
    if let Some(trees) = &trees {
        attach_to_physics_scene(Some(&ground), &trees.0);
    }
    commands.insert_resource(ground);
    let prepared = prepared.unwrap_or_else(|| PreparedWalkGrid {
        level: level.0.clone(),
        ground: None,
        grid: install
            .0
            .read(&format!("{}.arl", level.0))
            .and_then(|b| crate::movement::walkgrid::read(&b))
            .map(|grid| {
                let mesh = overlay_mesh(&grid);
                (grid, mesh)
            })
            .map_err(|e| e.to_string()),
    });
    let (grid, overlay) = match prepared.grid {
        Ok(parsed) => parsed,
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
    let visibility = if settings.as_ref().is_some_and(|s| s.diagnostics.overlay) {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    let overlay_bundle = (
        Name::new("walk grid overlay"),
        Mesh3d(meshes.add(overlay)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.2, 0.9, 0.3, 0.35),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        })),
        visibility,
        Overlay,
    );
    if let Ok(level_root) = roots.single() {
        commands.spawn((
            overlay_bundle,
            // Cancel `LevelRoot`'s `-FRAC_PI_2` X rotation because `overlay_mesh` writes vertices in Bevy space.
            Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            ChildOf(level_root),
        ));
    } else {
        commands.spawn((overlay_bundle, Transform::default()));
    }
    // PARAGON_ROUTE="x1,y1,x2,y2": a route between two points of the level, found at the start, for
    // a look without clicking.
    if let Some([x1, y1, x2, y2]) = settings.as_ref().and_then(|s| s.startup.route) {
        let (from, to) = (Vec2::new(x1, y1), Vec2::new(x2, y2));
        let ground = walk_scene();
        if let Some(path) = grid.find_path(
            from.core(),
            to.core(),
            Some(&SceneOf(ground.as_ref())),
            &mut paragon_core::random::Randoms::default(),
        ) {
            let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
            info!("route {from:?} to {to:?}: {} waypoints, {length:.1} m", path.len());
            route.path = path.glam();
        } else {
            warn!("no route {from:?} to {to:?}");
        }
    }
    commands.insert_resource(LevelGrid(Some(grid)));
}

/// The overlay's cells made again from the world's grid of the area shown whenever a stamp the grid's copies follow has
/// changed it (a door opened or shut, a placeable put down or taken away, a trap detected): the overlay shows the grid
/// as the searches read it. Read over the rules (the grids are the world's); the cells are given to the overlay by
/// [`refresh_overlay`].
pub(super) fn overlay_cells(
    grids: Option<Res<AreaGrids>>,
    shown: Option<Res<crate::world::level::ShownArea>>,
    mut drawn: Local<Option<u64>>,
) -> Option<Mesh> {
    let grids = grids?;
    let revision = grids.revision();
    if *drawn == Some(revision) {
        return None;
    }
    let grid = super::grid_for_area(&grids, shown.as_deref())?;
    *drawn = Some(revision);
    Some(overlay_mesh(grid))
}

/// The overlay's cells as [`overlay_cells`] made them again, given to each overlay.
pub(super) fn refresh_overlay(
    In(cells): In<Option<Mesh>>,
    overlay: Query<&Mesh3d, With<Overlay>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(cells) = cells else { return };
    let mut handles = overlay.iter().peekable();
    while let Some(mesh) = handles.next() {
        if handles.peek().is_none() {
            _ = meshes.insert(&mesh.0, cells);
            break;
        }
        _ = meshes.insert(&mesh.0, cells.clone());
    }
}

/// A quad a walkable cell, a little above its height so it shows over the floor.
fn overlay_mesh(grid: &WalkGrid) -> Mesh {
    let walkable = grid.walkable_count();
    let (mut positions, mut indices) = (Vec::with_capacity(walkable * 4), Vec::with_capacity(walkable * 6));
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

pub(super) fn toggle_overlay(keys: Res<ButtonInput<KeyCode>>, mut overlay: Query<&mut Visibility, With<Overlay>>) {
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

/// What the click's route reads of the app and the controlled creature's walker.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ClickScene<'w, 's> {
    ground_click: Res<'w, crate::input::controls::GroundClick>,
    walkers: Query<
        'w,
        's,
        (
            &'static Transform,
            Option<&'static crate::scripting::Draws>,
            &'static mut Walker,
        ),
        With<crate::movement::follow::Controlled>,
    >,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
}

/// A click on the ground issues a group move, or computes the route directly for an unscripted level.
pub(crate) fn click_route(
    scene: Option<ClickScene>,
    random: Option<ResMut<paragon_core::random::Randoms>>,
    mut route: ResMut<Route>,
    mut commands: Commands,
) {
    let (Some(mut scene), Some(mut random)) = (scene, random) else {
        return;
    };
    let Some(at) = scene.ground_click.0 else { return };
    let Some(grid) = crate::movement::walk::current() else {
        return;
    };
    let hit = at.truncate();
    if let Ok((place, drawn, mut walker)) = scene.walkers.single_mut() {
        if let Some(object) = drawn.and_then(|o| o.id_in(&scene.ids)) {
            commands.queue(move |world: &mut World| {
                let script = paragon_core::world::World::from_ecs(world);
                if script.creature_dead(object) {
                    return;
                }
                // The click's repeat/goal filters and group move run with the script host's tables and events.
                let ground = |spot, toward| crate::movement::follow::free_toward(&grid, spot, toward);
                let order = |game: &mut paragon_core::game::Game<'_>| {
                    paragon_core::game::party::follow::move_click(game, at.core(), Some(&ground));
                };
                if world.contains_resource::<Install>() {
                    rules::with_game(world, |f| order(&mut f.game));
                } else {
                    paragon_core::world::World::from_ecs_mut(world).with_installed_tables(order);
                }
                if world.resource::<Route>().start.is_some() {
                    world.resource_mut::<Route>().start = None;
                }
            });
            return;
        }
        let ground = walk_scene();
        if let Some(path) = grid.find_path(
            place.translation.truncate().core(),
            hit.core(),
            Some(&SceneOf(ground.as_ref())),
            &mut random,
        ) {
            route.path.clear();
            route.path.extend(path.iter().map(|p| p.glam()));
            route.start = None;
            walker.path = path;
            walker.next = 1;
        } else {
            info!("no route to {hit:?}");
        }
        return;
    }
    match route.start.take() {
        None => {
            route.start = Some(hit);
            route.path.clear();
            info!("route from {hit:?}");
        }
        Some(start) => {
            if let Some(path) = grid.find_path(
                start.core(),
                hit.core(),
                Some(&SceneOf(walk_scene().as_ref())),
                &mut random,
            ) {
                let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
                info!("route to {hit:?}: {} waypoints, {length:.1} m", path.len());
                route.path.clear();
                route.path.extend(path.iter().map(|p| p.glam()));
            } else {
                info!("no route to {hit:?}");
            }
        }
    }
}

pub(super) fn draw_route(route: Res<Route>, mut gizmos: Gizmos) {
    if route.start.is_none() && route.path.len() < 2 {
        return;
    }
    let lift = Vec3::Z * 0.15;
    if let Some(start) = route.start {
        gizmos.sphere(
            Isometry3d::from_translation(bevy_space(start.extend(0.0) + lift)),
            0.25,
            Color::srgb(1.0, 0.8, 0.1),
        );
    }
    if route.path.len() >= 2 {
        gizmos.linestrip(
            route.path.iter().map(|p| bevy_space(*p + lift)),
            Color::srgb(1.0, 0.6, 0.1),
        );
    }
}
