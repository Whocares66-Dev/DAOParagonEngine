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
            commands.entity(*slot).try_insert(transform);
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
