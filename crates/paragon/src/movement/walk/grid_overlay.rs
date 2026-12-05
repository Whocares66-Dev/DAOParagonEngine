//! The level's grid read, its overlay drawn, and the route of a click.

use crate::movement::walk::LevelGrid;
use crate::render::frame_space::as_stored;
use crate::vector::ToCore;
use crate::vector::ToGlam;
use crate::world::level::{Install, LevelName, Walker};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use paragon_core::ai::pathfinding::grid::WalkGrid;

/// The overlay of walkable cells.
#[derive(Component)]
pub(super) struct Overlay;

/// The clicked ends and the path between them, in the level's space.
#[derive(Resource, Default)]
pub struct Route {
    start: Option<Vec2>,
    pub(super) path: Vec<Vec3>,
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
    commands.insert_resource(LevelGrid(Some(grid)));
}

/// The overlay's cells made again from the world's grid of the area shown whenever a stamp the grid's copies follow has
/// changed it (a door opened or shut, a placeable put down or taken away, a trap detected): the overlay shows the grid as the
/// searches read it.
pub(super) fn refresh_overlay(
    world: Res<crate::scripting::ScriptWorld>,
    shown: Option<Res<crate::world::level::ShownArea>>,
    overlay: Query<&Mesh3d, With<Overlay>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut drawn: Local<Option<u64>>,
) {
    let revision = world.0.walk_grid_revision();
    if *drawn == Some(revision) {
        return;
    }
    let Some(grid) = crate::movement::walk::shown_grid(&world.0, shown.as_deref()) else {
        return;
    };
    for mesh in &overlay {
        _ = meshes.insert(&mesh.0, overlay_mesh(grid));
    }
    *drawn = Some(revision);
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

pub(crate) fn click_route(
    ground_click: Res<crate::input::controls::GroundClick>,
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
        Option<Res<crate::conversation::dialogue::talks::Talks>>,
    ),
) {
    // The copy of the world's grid of the area shown ([`crate::movement::walk::current`]): its placeables' patches are on it.
    let Some(grid) = crate::movement::walk::current() else {
        return;
    };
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
                crate::movement::follow::free_toward(&grid, spot, toward)
            };
            // The group move is asked with run 1 (`move_click`, 0x00764122); whether the walk then runs is the move update's,
            // on a long path only (`runs`, 0x007A9130).
            let point = Vec3::new(hit.x, hit.y, height.unwrap_or(at.translation.z)).core();
            match install.as_ref() {
                Some(install) => {
                    crate::input::controls::order_functions(
                        &mut world.0,
                        &install.0,
                        &mut cache,
                        talks.as_deref(),
                        |f| paragon_core::game::party::follow::move_click(&mut f.game, point, Some(&ground)),
                    )
                }
                // A level shown with no install's scripts: the move alone, its events left to the dispatcher.
                None => world.0.with_installed_tables(|f| {
                    paragon_core::game::party::follow::move_click(&mut f.game, point, Some(&ground))
                }),
            }
            route.start = None;
            return;
        }
        let ground = crate::movement::ground::current();
        match grid.find_path(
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
        Some(start) => match grid.find_path(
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

pub(super) fn draw_route(route: Res<Route>, mut gizmos: Gizmos) {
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
