//! The level's grid read, its overlay drawn, and the route of a click.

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

/// The `AreaGrids` revision from which an [`Overlay`] entity's mesh was last built.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct OverlayMeshRevision(u64);

fn overlay_material(materials: &mut Assets<StandardMaterial>) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::srgba(0.2, 0.9, 0.3, 0.35),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    })
}

/// The clicked ends and the path between them, in the level's space.
#[derive(Resource, Default)]
pub struct Route {
    start: Option<Vec2>,
    pub(super) path: Vec<Vec3>,
}

/// A walk grid and static collision scene parsed off the main thread during background load preparation.
pub(crate) struct PreparedWalkGrid {
    pub(crate) level: String,
    ground: crate::movement::ground::Ground,
    pub(crate) grid: Option<WalkGrid>,
}

/// Parse a layout once for both navigation and collision before replacing the live level.
/// Only a successfully parsed cinematic layout may omit its walk grid.
pub(crate) fn prepare_grid(
    install: &std::sync::Arc<paragon_assets::Index>,
    level: &str,
    collision_enabled: bool,
) -> Result<PreparedWalkGrid, String> {
    let name = format!("{level}.arl");
    let error = |e| format!("walk grid {name}: {e}");
    let arl = install.read(&name).map_err(error)?;
    let parsed = paragon_assets::Grid::parse_optional(&arl).map_err(error)?;
    let ground = crate::movement::ground::Ground::scene_with_collision_arl(
        install,
        level,
        collision_enabled,
        Some(&arl),
        parsed.as_ref(),
    );
    Ok(PreparedWalkGrid {
        level: level.to_owned(),
        ground,
        grid: parsed.map(crate::movement::walkgrid::from_assets_grid),
    })
}

pub fn read_grid(
    In(prepared): In<Option<PreparedWalkGrid>>,
    mut commands: Commands,
    mut route: ResMut<Route>,
    settings: Option<Res<crate::settings::Settings>>,
    install: Res<Install>,
    level: Res<LevelName>,
    trees: Option<Res<crate::render::trees::TreeActors>>,
    roots: Query<Entity, With<crate::world::level::LevelRoot>>,
    overlays: Query<Entity, With<Overlay>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) -> bool {
    use crate::movement::ground::{Ground, attach_to_physics_scene};

    let _phase = paragon_assets::profile::phase("read_grid (self)");
    for entity in &overlays {
        commands.entity(entity).try_despawn();
    }
    let collision_enabled = settings.as_ref().is_none_or(|s| !s.no_ground);
    let prepared = prepared.filter(|p| p.level.eq_ignore_ascii_case(&level.0));
    let used = prepared.is_some();
    // The level's collision, for the ground under a creature (issue #72). The trees' actors, which vanilla makes as
    // each tree is placed (render/trees.rs), go in the area's scene unless its static physics is loaded
    // (`attach_to_physics_scene`, 0x00531E90): so not in a level's own scene.
    // The area's one scene, its static physics in it or not.
    let (ground, grid) = if let Some(prepared) = prepared {
        (prepared.ground, prepared.grid)
    } else {
        let ground = Ground::read_with_collision(&install.0, &level.0, collision_enabled);
        let grid = install
            .0
            .read(&format!("{}.arl", level.0))
            .and_then(|b| crate::movement::walkgrid::read_optional(&b))
            .unwrap_or_else(|e| {
                warn!("{}: no walk grid: {e}", level.0);
                None
            });
        (ground, grid)
    };
    if let Some(trees) = &trees {
        attach_to_physics_scene(Some(&ground), &trees.0);
    }
    let Some(grid) = grid else {
        commands.insert_resource(ground);
        commands.insert_resource(LevelGrid(None));
        return used;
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
    let show_overlay = settings.as_ref().is_some_and(|s| s.diagnostics.overlay);
    let visibility = if show_overlay {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    let mut overlay_entity = if let Ok(level_root) = roots.single() {
        commands.spawn((
            Name::new("walk grid overlay"),
            visibility,
            Overlay,
            // Cancel `LevelRoot`'s `-FRAC_PI_2` X rotation because `overlay_mesh` writes vertices in Bevy space.
            Transform::from_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            ChildOf(level_root),
        ))
    } else {
        commands.spawn((
            Name::new("walk grid overlay"),
            visibility,
            Overlay,
            Transform::default(),
        ))
    };
    if show_overlay {
        overlay_entity.insert((
            Mesh3d(meshes.add(overlay_mesh(&grid))),
            MeshMaterial3d(overlay_material(&mut materials)),
        ));
    }
    // PARAGON_ROUTE="x1,y1,x2,y2": a route between two points of the level, found at the start, for
    // a look without clicking.
    if let Some([x1, y1, x2, y2]) = settings.as_ref().and_then(|s| s.startup.route) {
        let (from, to) = (Vec2::new(x1, y1), Vec2::new(x2, y2));
        if let Some(path) = grid.find_path(
            from.core(),
            to.core(),
            Some(&SceneOf(Some(&ground))),
            &mut paragon_core::random::Randoms::default(),
        ) {
            let length: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
            info!("route {from:?} to {to:?}: {} waypoints, {length:.1} m", path.len());
            route.path = path.glam();
        } else {
            warn!("no route {from:?} to {to:?}");
        }
    }
    commands.insert_resource(ground);
    commands.insert_resource(LevelGrid(Some(grid)));
    used
}

/// The overlay's cells made again from the world's grid of the area shown whenever the overlay is visible and either
/// has no mesh yet or a stamp the grid's copies follow has changed it (a door opened or shut, a placeable put down or
/// taken away, a trap detected): the overlay shows the grid as the searches read it, without allocating or rebuilding
/// mesh geometry while hidden.
pub(super) fn overlay_cells(
    grids: Option<Res<AreaGrids>>,
    level_grid: Option<Res<LevelGrid>>,
    shown: Option<Res<crate::world::level::ShownArea>>,
    overlays: Query<(&Visibility, Option<&Mesh3d>, Option<&OverlayMeshRevision>), With<Overlay>>,
) -> Option<(Mesh, Option<u64>)> {
    let mut any_visible = false;
    let mut any_missing_mesh = false;
    for (vis, mesh, _) in &overlays {
        if *vis != Visibility::Hidden {
            any_visible = true;
            if mesh.is_none() {
                any_missing_mesh = true;
            }
        }
    }
    if !any_visible {
        return None;
    }
    if let Some(grids) = grids.as_deref()
        && let Some(grid) = super::grid_for_area(grids, shown.as_deref())
    {
        let revision = grids.revision();
        let needs_build = any_missing_mesh
            || overlays
                .iter()
                .any(|(vis, _, rev)| *vis != Visibility::Hidden && rev.copied() != Some(OverlayMeshRevision(revision)));
        if !needs_build {
            return None;
        }
        return Some((overlay_mesh(grid), Some(revision)));
    }
    if any_missing_mesh && let Some(grid) = level_grid.as_deref().and_then(|lg| lg.0.as_ref()) {
        return Some((overlay_mesh(grid), None));
    }
    None
}

/// Applies the rebuilt overlay mesh to visible overlays and releases mesh assets from hidden overlays.
pub(super) fn refresh_overlay(
    In(cells): In<Option<(Mesh, Option<u64>)>>,
    mut commands: Commands,
    overlay: Query<
        (
            Entity,
            &Visibility,
            Option<&Mesh3d>,
            Option<&MeshMaterial3d<StandardMaterial>>,
        ),
        With<Overlay>,
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, vis, mesh, _) in &overlay {
        if *vis == Visibility::Hidden && mesh.is_some() {
            commands
                .entity(entity)
                .remove::<(Mesh3d, MeshMaterial3d<StandardMaterial>, OverlayMeshRevision)>();
        }
    }
    let Some((cells, revision)) = cells else { return };
    let mut cells = Some(cells);
    let visible: Vec<_> = overlay
        .iter()
        .filter(|(_, vis, _, _)| **vis != Visibility::Hidden)
        .collect();
    let last = visible.len().saturating_sub(1);
    for (idx, (entity, _, mesh, material)) in visible.into_iter().enumerate() {
        let Some(next_mesh) = (if idx == last { cells.take() } else { cells.clone() }) else {
            break;
        };
        if let Some(existing) = mesh {
            _ = meshes.insert(&existing.0, next_mesh);
        } else {
            commands.entity(entity).insert(Mesh3d(meshes.add(next_mesh)));
        }
        if material.is_none() {
            commands
                .entity(entity)
                .insert(MeshMaterial3d(overlay_material(&mut materials)));
        }
        if let Some(rev) = revision {
            commands.entity(entity).insert(OverlayMeshRevision(rev));
        } else {
            commands.entity(entity).remove::<OverlayMeshRevision>();
        }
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
                positions.push(crate::coords::to_bevy(c + Vec3::new(dx, dy, 0.0)).to_array());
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

pub(super) fn toggle_overlay(
    keys: Res<ButtonInput<KeyCode>>,
    input: Option<Res<paragon_core::input::InputState>>,
    mut overlay: Query<&mut Visibility, With<Overlay>>,
) {
    if input.is_some_and(|i| i.modes.is_pushed(paragon_core::input::tables::Group::GUITextInput)) {
        return;
    }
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

/// MoveToPoint calls MoveGroupTo (0x0076412C) before the next input message can change
/// the selection. The camera's Controlled marker may still be on the previous creature.
pub(crate) fn click_route(world: &mut World, at: Vec3) {
    // CreateObject and SetFollowerState can give control to a creature before draw_made
    // supplies its Walker. The order belongs to the creature and waits for its body.
    let scripted = !crate::settings::Settings::in_world(world).no_character
        && rules::with_game(world, |f| {
            paragon_core::game::party::follow::move_click(&mut f.game, at.core());
        })
        .is_some();
    if scripted {
        if let Some(mut route) = world.get_resource_mut::<Route>() {
            route.start = None;
        }
    } else if world.contains_resource::<Route>() {
        world.run_system_cached_with(preview_route, at).expect("walk preview");
    }
}

type LocalWalker = (
    With<crate::movement::follow::Controlled>,
    Without<crate::scripting::Draws>,
);

/// An unscripted walker takes the path directly. With no walker, pairs of clicks preview a route.
fn preview_route(
    In(at): In<Vec3>,
    grids: Option<Res<AreaGrids>>,
    shown: Option<Res<crate::world::level::ShownArea>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut walkers: Query<(&Transform, &mut Walker), LocalWalker>,
    mut random: ResMut<paragon_core::random::Randoms>,
    mut route: ResMut<Route>,
) {
    let Some(grid) = crate::movement::walk::grid_for_area_opt(grids.as_deref(), shown.as_deref()) else {
        return;
    };
    let ground = ground.as_deref();
    let hit = at.truncate();
    if let Ok((place, mut walker)) = walkers.single_mut() {
        if let Some(path) = grid.find_path(
            place.translation.truncate().core(),
            hit.core(),
            Some(&SceneOf(ground)),
            &mut random,
        ) {
            route.path.clear();
            route.path.extend(path.iter().map(|p| p.glam()));
            route.start = None;
            walker.path = path;
            walker.next = 1;
            walker.set_moving(false);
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
            if let Some(path) = grid.find_path(start.core(), hit.core(), Some(&SceneOf(ground)), &mut random) {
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
            Isometry3d::from_translation(crate::coords::to_bevy(start.extend(0.0) + lift)),
            0.25,
            Color::srgb(1.0, 0.8, 0.1),
        );
    }
    if route.path.len() >= 2 {
        gizmos.linestrip(
            route.path.iter().map(|p| crate::coords::to_bevy(*p + lift)),
            Color::srgb(1.0, 0.6, 0.1),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::ai::pathfinding::grid::WalkGrid;
    use paragon_core::ai::pathfinding::placeable_patch::WalkPatch;
    use paragon_core::world::objects::walk_patch::PlaceableTypes;
    use std::sync::Arc;

    struct NoTypes;

    impl PlaceableTypes for NoTypes {
        fn walk_patches(&self, _: i32) -> Option<Arc<Vec<WalkPatch>>> {
            None
        }

        fn removed_when_dead(&self, _: i32) -> bool {
            false
        }
    }

    fn tiny_grid(walkable: [bool; 4]) -> WalkGrid {
        WalkGrid::new(paragon_core::ai::pathfinding::grid::Grid {
            columns: 2,
            rows: 2,
            cell_size: 1.0,
            cells: walkable.into_iter().map(|ok| if ok { 0 } else { 7 }).collect(),
            heights: vec![0; 4],
            sounds: vec![0; 4],
            ..Default::default()
        })
    }

    #[test]
    fn a_level_without_a_scripted_walker_previews_routes_and_walks_a_local_character() {
        use crate::movement::follow::Controlled;
        use crate::world::level::ShownArea;

        let mut world = World::new();
        let grid = crate::movement::walkgrid::tests::test_grid(vec![1; 16 * 16], 16);
        let (from, to) = (grid.centre(5, 4).glam(), grid.centre(5, 11).glam());
        paragon_core::world::World::install(&mut world).set_walk_grid(1, grid, Arc::new(NoTypes));
        world.insert_resource(ShownArea(Some(1)));
        world.init_resource::<Route>();
        click_route(&mut world, from);
        assert_eq!(world.resource::<Route>().start, Some(from.truncate()));
        click_route(&mut world, to);
        let route = world.resource::<Route>();
        assert!(route.start.is_none() && route.path.len() >= 2);

        let local = world
            .spawn((Controlled, Walker::default(), Transform::from_translation(from)))
            .id();
        click_route(&mut world, to);
        let walker = world.get::<Walker>(local).unwrap();
        assert_eq!(walker.next, 1);
        assert_eq!(walker.path.last(), Some(&to.core()));
    }

    #[test]
    fn no_character_previews_the_route_even_with_campaign_scripts_installed() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = World::new();
        paragon_core::world::World::install(&mut world).set_walk_grid(1, tiny_grid([true; 4]), Arc::new(NoTypes));
        world.insert_resource(crate::world::level::ShownArea(Some(1)));
        world.init_resource::<Route>();
        world.insert_resource(Install(install));
        world.init_resource::<crate::scripting::ScriptCache>();
        crate::scripting::refresh_script_host_now(&mut world);
        world.insert_resource(crate::settings::Settings {
            no_character: true,
            ..default()
        });
        let from = Vec3::new(0.5, 0.5, 0.0);
        click_route(&mut world, from);
        assert_eq!(world.resource::<Route>().start, Some(from.truncate()));
    }

    #[test]
    fn hidden_overlay_defers_mesh_creation_until_shown_and_releases_when_hidden() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<Assets<Mesh>>();
        app.init_resource::<Assets<StandardMaterial>>();
        app.init_resource::<ButtonInput<KeyCode>>();
        app.insert_resource(crate::world::level::ShownArea(Some(1)));
        paragon_core::world::World::from_ecs_mut(app.world_mut()).set_walk_grid(
            1,
            tiny_grid([true, true, false, false]),
            Arc::new(NoTypes),
        );
        app.add_systems(Update, (toggle_overlay, overlay_cells.pipe(refresh_overlay)).chain());

        let entity = app.world_mut().spawn((Overlay, Visibility::Hidden)).id();

        // While hidden, no mesh is created even as revisions change.
        app.update();
        assert!(app.world().entity(entity).get::<Mesh3d>().is_none());
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);

        paragon_core::world::World::from_ecs_mut(app.world_mut()).set_walk_grid(
            1,
            tiny_grid([true, true, true, false]),
            Arc::new(NoTypes),
        );
        app.update();
        assert!(app.world().entity(entity).get::<Mesh3d>().is_none());
        assert_eq!(app.world().resource::<Assets<Mesh>>().len(), 0);

        // Ctrl+F3 turns the overlay on and lazily builds the mesh for the latest revision (3 walkable cells -> 12 verts).
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::F3);
        }
        app.update();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset_all();

        assert_eq!(
            *app.world().entity(entity).get::<Visibility>().unwrap(),
            Visibility::Visible
        );
        let handle = app
            .world()
            .entity(entity)
            .get::<Mesh3d>()
            .expect("mesh built lazily")
            .0
            .clone();
        assert_eq!(
            app.world()
                .resource::<Assets<Mesh>>()
                .get(&handle)
                .unwrap()
                .count_vertices(),
            12
        );

        // Revision change while visible updates the mesh (4 walkable cells -> 16 verts).
        paragon_core::world::World::from_ecs_mut(app.world_mut()).set_walk_grid(
            1,
            tiny_grid([true, true, true, true]),
            Arc::new(NoTypes),
        );
        app.update();
        assert_eq!(
            app.world()
                .resource::<Assets<Mesh>>()
                .get(&handle)
                .unwrap()
                .count_vertices(),
            16
        );

        // Ctrl+F3 again hides the overlay and releases its Mesh3d component.
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::F3);
        }
        app.update();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset_all();
        assert_eq!(
            *app.world().entity(entity).get::<Visibility>().unwrap(),
            Visibility::Hidden
        );
        assert!(app.world().entity(entity).get::<Mesh3d>().is_none());
    }

    #[test]
    fn ctrl_f3_does_not_toggle_overlay_while_text_input_has_focus() {
        use paragon_core::input::{InputState, tables::Group};

        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.init_resource::<ButtonInput<KeyCode>>();
        app.add_systems(Update, toggle_overlay);
        let entity = app.world_mut().spawn((Overlay, Visibility::Hidden)).id();

        app.world_mut()
            .resource_mut::<InputState>()
            .modes
            .push(Group::GUITextInput);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::F3);
        }
        app.update();
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset_all();
        assert_eq!(
            *app.world().entity(entity).get::<Visibility>().unwrap(),
            Visibility::Hidden
        );

        app.world_mut()
            .resource_mut::<InputState>()
            .modes
            .pop(Group::GUITextInput);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::F3);
        }
        app.update();
        assert_eq!(
            *app.world().entity(entity).get::<Visibility>().unwrap(),
            Visibility::Visible
        );
    }
}
