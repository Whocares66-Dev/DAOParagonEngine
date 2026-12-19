//! A mesh emitter's particles: each is its model's chunks drawn at the particle's place with the emitter's material,
//! its colour the age map's (`InitRoll` 0x005AC9A0; the instance maker 0x005609E0).

use crate::render::frame_space::sanitize_authored_rgba;
use crate::render::material::effects::DaoVfxMesh;
use crate::render::vfx::emitter::EmitterSim;
use crate::render::vfx::playing::PartOf;
use crate::vector::ToGlam;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::prelude::*;
use paragon_core::rendering::emitter::blueprint::Emitter;
use paragon_core::rendering::emitter::mesh::{object_node_emitter_mesh_render, object_node_emitter_mesh_shown};

/// A mesh emitter's particles (`ObjectNodeEmitterMesh<MeshParticle>`: 0x00583640, 0x00583960, no vertex fill): the
/// model re-posed for each, its place, turn (OrientationBehavior unused), one uniform scale and colour
/// [`object_node_emitter_mesh_render`]'s, those drawn [`object_node_emitter_mesh_shown`]'s (the colour written to the
/// submission's +0xD0; that it is the shader's `aur_vExternalColor` is inferred, DAOLib EFFECTS.md). A particle's roll
/// is InitialRotation + randS * range (`InitRoll` 0x005AC9A0, read: 0x005AC9EE-0x005ACA09), as [`birth`] draws an
/// angle; its own streams (0x00C32230, 0x00C323A4) are this one's here. The frame (ctx+0xE0) is left: no reader of it
/// is read.
///
/// `layers` are the layers the emitter's own mesh is drawn on, where it has any (a paperdoll copy's,
/// `ui::paperdoll::vfx`): each particle's chunks are drawn on the same, so the camera that draws the emitter draws its
/// particles. A particle's slot is under the level's root and takes nothing from the emitter's entity, and Bevy hands
/// no layers down a hierarchy.
pub(crate) fn draw_mesh_particles(
    commands: &mut Commands,
    sim: &mut EmitterSim,
    emitter: &Emitter,
    chunks: &[Handle<Mesh>],
    base: &Handle<DaoVfxMesh>,
    opacity: f32,
    tint: Option<Vec4>,
    root: Entity,
    effect: Entity,
    layers: Option<&RenderLayers>,
    materials: &mut Assets<DaoVfxMesh>,
    visibility: &mut Query<&mut Visibility>,
    transforms: &mut Query<&mut Transform>,
) {
    let up = paragon_core::math::Vec3::from_array(emitter.mesh_up_axis);
    let shown = object_node_emitter_mesh_shown(opacity, sim.particles().len());
    let EmitterSim { sim: rules, chunky, .. } = sim;
    if chunky.len() < shown && !materials.contains(base) {
        return;
    }
    let live = rules.live();
    let tint = tint.map(|t| t.to_array());
    for (i, p) in rules.particles()[..shown].iter().enumerate() {
        // RenderPasses (0x00583960) draws each particle by the same rule as Render (0x00583640).
        let look = object_node_emitter_mesh_render(&emitter.age_map, up, live, p, opacity, tint);
        let colour = sanitize_authored_rgba(Vec4::from_array(look.colour));
        let colour_bits = colour.to_array().map(f32::to_bits);
        let transform = Transform {
            translation: look.at.glam(),
            rotation: look.turn.glam(),
            scale: Vec3::splat(look.scale),
        };
        if let Some((slot, material)) = chunky.get(i) {
            if let Some(mut m) = materials.get_mut(material)
                && m.params.external_colour.to_array().map(f32::to_bits) != colour_bits
            {
                m.params.external_colour = colour;
            }
            crate::render::vfx::emitter::show(visibility, *slot, true);
            if let Ok(mut current) = transforms.get_mut(*slot) {
                current.set_if_neq(transform);
            } else {
                commands.entity(*slot).try_insert(transform);
            }
        } else {
            let Some(mut material) = materials.get(base).cloned() else {
                return;
            };
            material.params.external_colour = colour;
            let material = materials.add(material);
            let slot = commands
                .spawn((
                    Name::new("mesh particle"),
                    transform,
                    Visibility::Inherited,
                    ChildOf(root),
                    PartOf(effect),
                ))
                .id();
            for chunk in chunks {
                let mut drawn = commands.spawn((
                    Mesh3d(chunk.clone()),
                    MeshMaterial3d(material.clone()),
                    NoFrustumCulling,
                    Transform::IDENTITY,
                    ChildOf(slot),
                ));
                if let Some(layers) = layers {
                    drawn.insert(layers.clone());
                }
            }
            chunky.push((slot, material));
        }
    }
    for (slot, _) in &chunky[shown..] {
        crate::render::vfx::emitter::show(visibility, *slot, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::effects::DaoVfxMeshParams;
    use crate::render::state::Draw;
    use bevy::ecs::system::SystemState;
    use paragon_core::rendering::emitter::sim::{Frame, Lcg};

    #[test]
    fn active_mesh_particle_transforms_update_in_place_and_skip_unchanged() {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 1.0,
            life: 10.0,
            initial_speed: 2.0,
            world_axis_acceleration: [10.0, 0.0, 0.0],
            mesh_up_axis: [0.0, 0.0, 1.0],
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(0, &emitter);
        sim.arm_burst();
        let frame = Frame {
            step: 0.1,
            real_seconds: 0.1,
            physics_seconds: 0.1,
            node: default(),
            carrier: default(),
            orientation: paragon_core::math::Quat::IDENTITY,
            target: None,
            emit: true,
            seen: true,
            opacity: 1.0,
            teleported: false,
            presimulate: 0.0,
            eye: default(),
            scale: 1.0,
        };
        let mut rng = Lcg::default();
        sim.update(&emitter, &frame, None, &mut rng);
        assert_eq!(sim.particles().len(), 1);

        let mut world = World::new();
        let mut materials = Assets::<DaoVfxMesh>::default();
        let base = materials.add(DaoVfxMesh {
            params: DaoVfxMeshParams {
                user_colour: Vec4::ONE,
                external_colour: Vec4::ONE,
                fog_scene: UVec4::ZERO,
                misc: Vec4::ZERO,
                family: Vec4::ZERO,
            },
            decal: Handle::default(),
            state: Draw::opaque(),
        });
        world.insert_resource(materials);
        let root = world.spawn_empty().id();
        let effect = world.spawn_empty().id();
        let mut state: SystemState<(
            Commands,
            ResMut<Assets<DaoVfxMesh>>,
            Query<&mut Visibility>,
            Query<&mut Transform>,
        )> = SystemState::new(&mut world);

        // First call spawns the particle slot.
        {
            let (mut commands, mut mats, mut vis, mut transforms) = state.get_mut(&mut world).unwrap();
            draw_mesh_particles(
                &mut commands,
                &mut sim,
                &emitter,
                &[],
                &base,
                1.0,
                None,
                root,
                effect,
                None,
                &mut mats,
                &mut vis,
                &mut transforms,
            );
        }
        state.apply(&mut world);
        let slot = sim.chunky[0].0;
        let initial_transform = *world.get::<Transform>(slot).unwrap();
        let initial_tick = world.entity(slot).get_ref::<Transform>().unwrap().last_changed();

        // Second call with identical particle state must not dirty Transform via set_if_neq.
        world.increment_change_tick();
        {
            let (mut commands, mut mats, mut vis, mut transforms) = state.get_mut(&mut world).unwrap();
            draw_mesh_particles(
                &mut commands,
                &mut sim,
                &emitter,
                &[],
                &base,
                1.0,
                None,
                root,
                effect,
                None,
                &mut mats,
                &mut vis,
                &mut transforms,
            );
        }
        assert_eq!(
            world.entity(slot).get_ref::<Transform>().unwrap().last_changed(),
            initial_tick,
            "unchanged mesh particle transform must not be marked changed"
        );

        // Advancing particle position updates Transform immediately in-place without applying commands.
        sim.update(&emitter, &frame, None, &mut rng);
        world.increment_change_tick();
        {
            let (mut commands, mut mats, mut vis, mut transforms) = state.get_mut(&mut world).unwrap();
            draw_mesh_particles(
                &mut commands,
                &mut sim,
                &emitter,
                &[],
                &base,
                1.0,
                None,
                root,
                effect,
                None,
                &mut mats,
                &mut vis,
                &mut transforms,
            );
        }
        let updated_transform = *world.get::<Transform>(slot).unwrap();
        assert_ne!(
            updated_transform, initial_transform,
            "active mesh particle transform must update directly through Query<&mut Transform>"
        );
        assert_ne!(
            world.entity(slot).get_ref::<Transform>().unwrap().last_changed(),
            initial_tick
        );
    }
}
