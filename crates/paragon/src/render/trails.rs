//! Weapon trails (issue #181), as the engine's `ObjectNodeWeapontrail` draws them (read in the GOG exe). The node's
//! state and its update are core's (`paragon_core::rendering::weapon_trail`); here its ribbon:
//!
//! - **The ribbon**: one strip of twice the entries' vertices: the edge points in a dynamic stream (+0x1B4), and in a
//!   static one (+0x1B8) each entry's colour white and its uv (i / (entries - 1), 0) and (i / (entries - 1), 1). The
//!   head, entry 0, is u 0.
//! - **Its material**: Weapontrail.mat's Pass 0, VFX0.vsh and VFX0.psh (vfx.rs's sprite family) under DAEmtNorm2SC.sta.
//!
//! Not yet: its Pass 1, DistortionWpnTrl.vsh and DistortionGeomVol.psh under Weapontrail.sta, which draws into the
//! distortion mask (DAOLib dev/FRAME_EFFECTS.md).

use crate::render::dynamic_mesh::{VertexWrite, VertexWrites};
use crate::render::render_path::AreaLook;
use crate::render::vfx::{EffectLibrary, VfxAssets};
use crate::scripting::{Draws, rules};
use crate::vector::ToCore;
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::COPY_BUFFER_ALIGNMENT;
use bevy::transform::TransformSystems;

/// A weapon trail node of a model drawn: its state (core's, the instance's +0x1AC to +0x1D4) with what draws it.
#[derive(Component, Debug)]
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

pub struct TrailsPlugin;

impl Plugin for TrailsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VertexWrites>();
        app.add_systems(Update, creatures_trails).add_systems(
            PostUpdate,
            (update_trails, drop_ribbons).after(TransformSystems::Propagate),
        );
    }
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

/// `EnableWeaponTrail` carried out (`CCCreature::ForScript_EnableWeaponTrail` 0x006A01B0): when a creature's setting
/// changes, the trails of the weapons it holds then, in the main and off hand (0x00A676F0: the models in appearance
/// slots 3 and 4), are switched; a weapon it takes up afterwards keeps its own, off, until the setting changes again
/// (core's `TrailSetting`, which says what is left).
fn creatures_trails(
    rules: rules::Rules,
    creatures: Query<(&Draws, &crate::creature::figure::HasFigure)>,
    figures: Query<&crate::world::level::creature_spawn::Weapons>,
    children: Query<&Children>,
    mut trails: Query<&mut WeaponTrail>,
    mut settings: Local<std::collections::HashMap<u32, paragon_core::rendering::weapon_trail::TrailSetting>>,
) {
    // A creature gone takes its setting with it: one made again starts as the constructor leaves it, off.
    settings.retain(|id, _| rules.creature(*id).is_some());
    for (object, figure) in &creatures {
        let Ok(weapons) = figures.get(figure.entity()) else {
            continue;
        };
        let Some((id, setting)) = rules
            .drawn(*object)
            .zip(rules.drawn_creature(*object))
            .map(|(o, c)| (o.id, c.weapon_trail))
        else {
            continue;
        };
        let Some(on) = settings.entry(id).or_default().take(setting) else {
            continue;
        };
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
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    mut writes: ResMut<VertexWrites>,
    mut trails: Query<(Entity, &mut WeaponTrail, &GlobalTransform)>,
    globals: Query<&GlobalTransform>,
    mut visibility: Query<&mut Visibility, With<TrailRibbon>>,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
) {
    let Ok((root, root_at)) = roots.single() else {
        return;
    };
    let to_level = root_at.affine().inverse();
    // The animation manager's game clock (0x005B1082, 0x00810340; the owner's flag 0x2000 and double +0x2E8 unset).
    let dt = crate::render::vfx::object_delta(&animation, false);
    for (entity, mut trail, at) in &mut trails {
        if !trail.drawn_now() {
            if let Some((ribbon, _)) = trail.drawn
                && let Ok(mut v) = visibility.get_mut(ribbon)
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
        if trail.entries().len() < 2 {
            continue;
        }
        if trail.drawn.is_none() {
            let Some(material) =
                library.trail_material(&install.0, &definitions.0, &mut assets, &look, &trail.material)
            else {
                trail.clear();
                continue;
            };
            let mesh = assets.meshes.add(ribbon_mesh(trail.entries().len()));
            let ribbon = commands
                .spawn((
                    Name::new(format!("weapon trail {}", trail.material)),
                    TrailRibbon(entity),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::IDENTITY,
                    Visibility::default(),
                    NoFrustumCulling,
                    ChildOf(root),
                ))
                .id();
            trail.drawn = Some((ribbon, mesh));
        }
        let Some((ribbon, mesh)) = trail.drawn.as_ref() else {
            continue;
        };
        if let Ok(mut v) = visibility.get_mut(*ribbon) {
            v.set_if_neq(Visibility::Inherited);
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
            writes.0.push(VertexWrite {
                mesh: mesh.id(),
                vertex_size: asset.get_vertex_size(),
                bytes: asset.create_packed_vertex_buffer_data(),
            });
        } else {
            writes.write_reusing(
                &mut assets.meshes,
                mesh,
                &mut [(
                    Mesh::ATTRIBUTE_POSITION,
                    VertexAttributeValues::Float32x3(positions.collect()),
                )],
                None,
            );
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
