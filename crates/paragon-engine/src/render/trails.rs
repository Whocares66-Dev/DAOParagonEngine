//! Weapon trails (issue #181), as the engine's `ObjectNodeWeapontrail` draws them (read in the GOG exe). The node's
//! state and its update are core's (`paragon_core::rendering::weapon_trail`); here its ribbon:
//!
//! - **The ribbon**: one strip of twice the entries' vertices: the edge points in a dynamic stream (+0x1B4), and in a
//!   static one (+0x1B8) each entry's colour white and its uv (i / (entries - 1), 0) and (i / (entries - 1), 1). The
//!   head, entry 0, is u 0.
//! - **Its material**: Weapontrail.mat's Pass 0 (`VFX0.vsh` and `VFX0.psh` under `DAEmtNorm2SC.sta`, `vfx.rs`'s sprite
//!   family) and Pass 1 (`DistortionWpnTrl.vsh` and `DistortionGeomVol.psh` under `Weapontrail.sta`, sampling the 3D
//!   distortion volume into `DistortionMask` via [`crate::render::distortion_mask::DistortionDraw`]).

use crate::render::dynamic_mesh::VertexWrites;
use crate::render::vfx::{EffectLibrary, VfxAssets};
use crate::scripting::Draws;
use crate::vector::ToCore;
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::COPY_BUFFER_ALIGNMENT;
use bevy::transform::TransformSystems;
use paragon_core::rendering::weapon_trail::TrailsEnabled;
use paragon_core::world::state::object::Object;

/// A weapon trail node of a model drawn: its state (core's, the instance's +0x1AC to +0x1D4) with what draws it.
#[derive(Component, Debug)]
#[component(storage = "SparseSet")]
pub struct WeaponTrail {
    state: paragon_core::rendering::weapon_trail::WeaponTrail,
    material: String,
    /// The model it is a node of, whose turn a curved trail takes (the node's object, +0x154).
    model: Entity,
    /// Its ribbon, once it is first drawn.
    drawn: Option<(Entity, Handle<Mesh>)>,
}

impl WeaponTrail {
    pub fn new(node: &paragon_assets::WeaponTrail, model: Entity) -> Self {
        Self {
            state: paragon_core::rendering::weapon_trail::WeaponTrail::new(node.duration, node.segment_length),
            material: node.material.clone(),
            model,
            drawn: None,
        }
    }
}

impl std::ops::Deref for WeaponTrail {
    type Target = paragon_core::rendering::weapon_trail::WeaponTrail;
    fn deref(&self) -> &Self::Target {
        &self.state
    }
}

impl std::ops::DerefMut for WeaponTrail {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.state
    }
}

/// A weapon trail's ribbon, drawn under the level's root in its space: the trail it is of.
#[derive(Component)]
struct TrailRibbon(Entity);

pub(crate) fn register(app: &mut App) {
    app.init_resource::<VertexWrites>()
        .add_systems(
            Update,
            (ask_trails, creatures_trails)
                .chain()
                .after(crate::frame::WorldPassSet)
                .before(crate::frame::ModeUpdateSet),
        )
        .add_systems(
            PostUpdate,
            (update_trails, drop_ribbons).after(TransformSystems::Propagate),
        );
}

/// Every weapon trail of a model drawn switched (0x007E7FC0's loop over the model's nodes of type 0x15).
pub fn switch_model(
    model: Entity,
    on: bool,
    curved: bool,
    children: &Query<&Children>,
    trails: &mut Query<&mut WeaponTrail>,
) {
    for node in children.iter_descendants(model) {
        if let Ok(mut trail) = trails.get_mut(node) {
            trail.switch(on, curved);
        }
    }
}

/// A run of `EnableWeaponTrail` on a creature (core's `TrailsEnabled`) not yet carried out: on its object's entity
/// until a drawing of it holds its weapons, as the exe's model is there when the command runs. A later run takes its
/// place; a load, which makes the objects anew, drops it.
#[derive(Component)]
#[component(storage = "SparseSet")]
struct TrailsAsked(bool);

/// Part of `CCCreature::ForScript_EnableWeaponTrail` (0x006A01B0): each run the rules tell is asked of its creature.
fn ask_trails(
    mut commands: Commands,
    mut told: MessageReader<TrailsEnabled>,
    table: Res<paragon_core::world::state::object_table::Objects>,
) {
    for &TrailsEnabled { creature, on } in told.read() {
        if let Some(object) = table.entity(creature) {
            commands.entity(object).try_insert(TrailsAsked(on));
        }
    }
}

/// Part of `CCCreature::ForScript_EnableWeaponTrail` (0x006A01B0): a run asked of a creature switches the trails of the
/// weapons each drawing of it holds then, in the main and off hand (0x00A676F0: the models in appearance slots 3 and
/// 4); a weapon it takes up afterwards keeps its own, off, until the command runs again.
fn creatures_trails(
    mut commands: Commands,
    asked: Query<&TrailsAsked, With<Object>>,
    creatures: Query<(&Draws, &crate::creature::figure::HasFigure)>,
    figures: Query<&crate::world::level::creature_spawn::Weapons>,
    children: Query<&Children>,
    mut trails: Query<&mut WeaponTrail>,
) {
    for (draws, figure) in &creatures {
        let (Ok(weapons), Ok(&TrailsAsked(on))) = (figures.get(figure.entity()), asked.get(draws.0)) else {
            continue;
        };
        commands.entity(draws.0).try_remove::<TrailsAsked>();
        for wielded in weapons.0.iter().filter(|w| matches!(w.slot, 3 | 4)) {
            switch_model(wielded.holder, on, true, &children, &mut trails);
        }
    }
}

/// Each trail's update and its ribbon, in the level's space, after the nodes are placed.
fn update_trails(
    mut commands: Commands,
    animation: Res<Time<crate::frame::Animation>>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    mut writes: ResMut<VertexWrites>,
    mut positions_scratch: Local<Vec<[f32; 3]>>,
    mut trails: Query<(Entity, &mut WeaponTrail, &GlobalTransform, &InheritedVisibility)>,
    globals: Query<&GlobalTransform>,
    mut ribbons_query: Query<(&mut Visibility, &mut bevy::camera::primitives::Aabb), With<TrailRibbon>>,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
) {
    let Ok((root, root_at)) = roots.single() else {
        return;
    };
    let to_level = root_at.affine().inverse();
    // The animation manager's game clock (0x005B1082, 0x00810340; the owner's flag 0x2000 and double +0x2E8 unset).
    let dt = crate::render::vfx::object_delta(&animation, false);
    for (entity, mut trail, at, inherited) in &mut trails {
        if !trail.drawn_now() {
            if let Some((ribbon, _)) = trail.drawn
                && let Ok((mut v, _)) = ribbons_query.get_mut(ribbon)
            {
                v.set_if_neq(Visibility::Hidden);
            }
            continue;
        }
        let node = to_level * at.affine();
        let (a, b) = (
            node.transform_point3(Vec3::ZERO),
            node.transform_point3(Vec3::Z * trail.length()),
        );
        let turn = globals.get(trail.model).map_or(Quat::IDENTITY, |g| {
            (to_level * g.affine()).to_scale_rotation_translation().1
        });
        trail.update(a.core(), b.core(), turn.core(), dt);
        if !inherited.get() {
            if let Some((ribbon, _)) = trail.drawn
                && let Ok((mut v, _)) = ribbons_query.get_mut(ribbon)
            {
                v.set_if_neq(Visibility::Hidden);
            }
            continue;
        }
        if trail.entries().len() < 2 {
            continue;
        }
        let (min, max) = trail.entries().iter().flatten().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(lo, hi), p| {
                let v = Vec3::from_array(p.to_array());
                (lo.min(v), hi.max(v))
            },
        );
        let ribbon_aabb = bevy::camera::primitives::Aabb::from_min_max(min, max);
        if trail.drawn.is_none() {
            let Some(materials) = library.trail_material(&install.0, &definitions.0, &mut assets, &trail.material)
            else {
                trail.clear();
                continue;
            };
            let mesh = assets.meshes.add(ribbon_mesh(trail.entries().len()));
            let mut ribbon = commands.spawn((
                Name::new(format!("weapon trail {}", trail.material)),
                TrailRibbon(entity),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(materials.sprite),
                Transform::IDENTITY,
                Visibility::default(),
                NoFrustumCulling,
                ribbon_aabb,
                crate::render::draw_order::SortOrigin::BoundsCenter,
                ChildOf(root),
            ));
            if let Some(distortion) = materials.distortion {
                ribbon.insert(crate::render::distortion_mask::DistortionDraw(distortion));
            }
            trail.drawn = Some((ribbon.id(), mesh));
        }
        let Some((ribbon, mesh)) = trail.drawn.as_ref() else {
            continue;
        };
        if let Ok((mut v, mut current_aabb)) = ribbons_query.get_mut(*ribbon) {
            v.set_if_neq(Visibility::Inherited);
            current_aabb.set_if_neq(ribbon_aabb);
        }
        let positions = trail.entries().iter().flatten().map(|p| p.to_array());
        let count = trail.entries().len() * 2;
        let Some(asset) = assets.meshes.get_mut_untracked(mesh.id()) else {
            continue;
        };
        // The trail's entry count is fixed. Keep its vertex and index layout on the normal path.
        if asset.count_vertices() == count
            && asset.get_vertex_size().is_multiple_of(COPY_BUFFER_ALIGNMENT)
            && let Some(VertexAttributeValues::Float32x3(held)) = asset.attribute_mut(Mesh::ATTRIBUTE_POSITION)
            && held.len() == count
        {
            for (held, position) in held.iter_mut().zip(positions) {
                *held = position;
            }
            writes.record_in_place(mesh.id(), asset);
        } else {
            positions_scratch.clear();
            positions_scratch.extend(positions);
            let mut attributes = [(
                Mesh::ATTRIBUTE_POSITION,
                VertexAttributeValues::Float32x3(std::mem::take(&mut *positions_scratch)),
            )];
            writes.write_reusing(&mut assets.meshes, mesh, &mut attributes, None);
            let [(_, previous)] = attributes;
            if let VertexAttributeValues::Float32x3(previous) = previous {
                *positions_scratch = previous;
            }
        }
    }
}

/// The ribbon of a trail whose model is gone.
fn drop_ribbons(mut commands: Commands, ribbons: Query<(Entity, &TrailRibbon)>, trails: Query<(), With<WeaponTrail>>) {
    for (entity, ribbon) in &ribbons {
        if !trails.contains(ribbon.0) {
            commands.entity(entity).despawn();
        }
    }
}

/// A ribbon of `count` entries (0x005B1A60's static stream): each entry's two vertices white, at u i / (count - 1)
/// and v 0 and 1; the strip drawn as its quads' triangles.
fn ribbon_mesh(count: usize) -> Mesh {
    let last = (count - 1) as f32;
    let uvs: Vec<[f32; 2]> = (0..count)
        .flat_map(|i| {
            let u = i as f32 / last;
            [[u, 0.0], [u, 1.0]]
        })
        .collect();
    let vertices = count * 2;
    let indices: Vec<u32> = (0..count as u32 - 1)
        .flat_map(|i| {
            let k = i * 2;
            [k, k + 1, k + 2, k + 2, k + 1, k + 3]
        })
        .collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; vertices])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        // TEXCOORD0 has only u and v: the frame and the alternate's weight are the declaration's defaults, 0 and 1.
        .with_inserted_attribute(
            crate::render::material::effects::ATTRIBUTE_VFX_FRAME,
            vec![[0.0f32, 1.0]; vertices],
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; vertices])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; vertices])
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0f32, 0.0, 0.0, 1.0]; vertices])
        .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::creature::figure::FigureOf;
    use crate::scripting::rules;
    use crate::world::level::creature_spawn::{Weapons, Wielded};
    use paragon_core::world::state::object::ObjectType;

    fn creature() -> (App, u32, Entity) {
        let mut app = App::new();
        app.add_systems(Update, (ask_trails, creatures_trails).chain());
        let w = paragon_core::world::World::install(app.world_mut());
        let id = w.add(ObjectType::Creature, "c", "c", w.module(), default());
        let object = w.entity_of(id).unwrap();
        (app, id, object)
    }

    /// A run of EnableWeaponTrail the rules tell.
    fn enable(app: &mut App, creature: u32, on: bool) {
        app.world_mut().write_message(TrailsEnabled { creature, on });
    }

    fn equip(world: &mut World, figure: Entity) -> Entity {
        let holder = world.spawn(ChildOf(figure)).id();
        world.entity_mut(figure).insert(Weapons(vec![Wielded {
            holder,
            slot: 3,
            sheathed: (figure, Transform::IDENTITY),
            drawn: None,
        }]));
        world
            .spawn((
                ChildOf(holder),
                WeaponTrail {
                    state: paragon_core::rendering::weapon_trail::WeaponTrail::new(0.3, 0.03),
                    material: default(),
                    model: holder,
                    drawn: None,
                },
            ))
            .id()
    }

    fn draw(world: &mut World, owner: Entity) -> (Entity, Entity) {
        let drawing = world.spawn(Draws(owner)).id();
        let figure = world.spawn((ChildOf(drawing), FigureOf(drawing))).id();
        (drawing, equip(world, figure))
    }

    fn visible(app: &App, node: Entity) -> bool {
        app.world().get::<WeaponTrail>(node).unwrap().drawn_now()
    }

    /// 0x006A01B0 calls 0x00A676F0 at each run, one that repeats the creature's setting too: a weapon taken up since
    /// the last run, whose new nodes are off, is switched on.
    #[test]
    fn reenable_after_weapon_swap() {
        let (mut app, id, owner) = creature();
        let (drawing, first) = draw(app.world_mut(), owner);
        enable(&mut app, id, true);
        app.update();
        assert!(visible(&app, first));
        let figure = app
            .world()
            .get::<crate::creature::figure::HasFigure>(drawing)
            .unwrap()
            .entity();
        let replacement = equip(app.world_mut(), figure);
        app.update();
        assert!(!visible(&app, replacement));
        enable(&mut app, id, true);
        app.update();
        assert!(visible(&app, replacement));
    }

    /// The exe's model holds its weapons as the command runs; a run on a creature whose figure or weapons are not yet
    /// drawn waits for them, and is carried out once.
    #[test]
    fn missing_figure_or_weapons_defers_the_run_until_equipped() {
        let (mut app, id, owner) = creature();
        enable(&mut app, id, true);
        let drawing = app.world_mut().spawn(Draws(owner)).id();
        app.update();
        assert!(app.world().get::<TrailsAsked>(owner).is_some());
        let figure = app.world_mut().spawn(FigureOf(drawing)).id();
        app.update();
        assert!(app.world().get::<TrailsAsked>(owner).is_some());
        let original = equip(app.world_mut(), figure);
        app.update();
        assert!(visible(&app, original));
        let replacement = equip(app.world_mut(), figure);
        app.update();
        assert!(!visible(&app, replacement));
    }

    #[test]
    fn every_drawing_of_the_creature_has_its_weapons_switched() {
        let (mut app, id, owner) = creature();
        let (_, first) = draw(app.world_mut(), owner);
        let (_, second) = draw(app.world_mut(), owner);
        enable(&mut app, id, true);
        app.update();
        assert!(visible(&app, first) && visible(&app, second));
    }

    #[test]
    fn replacement_figure_and_redraw_after_rekey_wait_for_a_new_run() {
        let (mut app, id, owner) = creature();
        let (drawing, first) = draw(app.world_mut(), owner);
        enable(&mut app, id, true);
        app.update();
        assert!(visible(&app, first));
        crate::creature::figure::take_away(app.world_mut(), drawing);
        let figure = app.world_mut().spawn((ChildOf(drawing), FigureOf(drawing))).id();
        let replacement = equip(app.world_mut(), figure);
        app.update();
        assert!(!visible(&app, replacement));

        app.world_mut().despawn(drawing);
        app.update();
        rules::rules_mut(app.world_mut()).rekey(id, 12345);
        assert_eq!(rules::rules(app.world()).entity_of(12345), Some(owner));
        let (_, fresh) = draw(app.world_mut(), owner);
        app.update();
        assert!(!visible(&app, fresh));
        for enabled in [false, true] {
            enable(&mut app, 12345, enabled);
            app.update();
            assert_eq!(visible(&app, fresh), enabled);
        }
    }

    /// A run waiting on the old world's creature goes with it: the loaded creature of the same id is not switched.
    #[test]
    fn rules_replacement_drops_a_waiting_run_for_the_same_id() {
        let (mut app, id, owner) = creature();
        enable(&mut app, id, true);
        app.update();
        assert!(app.world().get::<TrailsAsked>(owner).is_some());
        let mut incoming = paragon_core::world::World::default();
        assert_eq!(
            incoming.add_as(Some(id), ObjectType::Creature, "c", "c", incoming.module(), default()),
            id
        );
        rules::rules_into(app.world_mut(), incoming);
        let new = rules::rules(app.world()).entity_of(id).unwrap();
        assert_ne!(new, owner);
        let (_, fresh) = draw(app.world_mut(), new);
        app.update();
        assert!(!visible(&app, fresh));
        enable(&mut app, id, true);
        app.update();
        assert!(visible(&app, fresh));
    }

    #[test]
    fn ribbon_mesh_layout_satisfies_weapon_trail_distortion_pass() {
        let mesh = ribbon_mesh(3);
        let mut layouts = bevy::mesh::MeshVertexBufferLayouts::default();
        let layout = mesh.get_mesh_vertex_buffer_layout(&mut layouts);
        let buffer = layout
            .0
            .get_layout(&[
                Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
                Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
            ])
            .expect("ribbon mesh satisfies DistortionWpnTrl.vsh vertex attributes");
        assert_eq!(buffer.attributes.len(), 3);
    }

    #[test]
    fn hidden_weapon_trail_hides_existing_ribbon() {
        use crate::render::material::{
            distortion::DaoDistortion,
            effects::{DaoVfx, DaoVfxMesh},
        };

        // The system takes the install and its material definitions, which only the game's own files give.
        let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
            return;
        };
        let definitions = paragon_assets::Materials::open(&game).expect("materials.erf");
        let mut app = App::new();
        app.insert_resource(Time::<crate::frame::Animation>::default())
            .insert_resource(Install(install))
            .insert_resource(MaterialDefinitions(std::sync::Arc::new(definitions)))
            .init_resource::<EffectLibrary>()
            .init_resource::<VertexWrites>()
            .init_resource::<Assets<DaoVfx>>()
            .init_resource::<Assets<DaoVfxMesh>>()
            .init_resource::<Assets<DaoDistortion>>()
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .add_systems(Update, update_trails);

        let root = app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY)).id();
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(ribbon_mesh(2));
        let mut state = paragon_core::rendering::weapon_trail::WeaponTrail::new(0.5, 0.05);
        state.switch(true, false);
        let trail_entity = app
            .world_mut()
            .spawn((
                GlobalTransform::IDENTITY,
                InheritedVisibility::HIDDEN,
                WeaponTrail {
                    state,
                    material: String::new(),
                    model: root,
                    drawn: None,
                },
            ))
            .id();
        let ribbon = app
            .world_mut()
            .spawn((
                TrailRibbon(trail_entity),
                Visibility::Inherited,
                bevy::camera::primitives::Aabb::default(),
                ChildOf(root),
            ))
            .id();
        app.world_mut().get_mut::<WeaponTrail>(trail_entity).unwrap().drawn = Some((ribbon, mesh));

        app.update();
        assert_eq!(
            app.world().get::<Visibility>(ribbon),
            Some(&Visibility::Hidden),
            "hiding the weapon trail node must hide its LevelRoot ribbon"
        );
    }
}
