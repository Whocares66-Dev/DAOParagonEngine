//! A mesh emitter's particles: each is its model's chunks drawn at the particle's place with the emitter's material, its
//! colour the age map's (`InitRoll` 0x005AC9A0; the instance maker 0x005609E0).

use crate::render::material::DaoVfxMesh;
use paragon_core::emitter::blueprint::Emitter;
use crate::render::vfx::emitter::EmitterSim;
use paragon_core::emitter::sim::life_share;
use crate::render::vfx::playing::PartOf;
use crate::vector::ToGlam;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::prelude::*;
use paragon_core::emitter::fill::evaluate_age_map;
use paragon_core::mesh_particle::get_orientation;

/// A mesh emitter's particles (`ObjectNodeEmitterMesh<MeshParticle>`: 0x00583640, 0x00583960, no vertex fill): the model
/// re-posed for each, at its place, turned as [`get_orientation`] gives (`GetOrientation` 0x005ACA20, the call at
/// 0x005838BC with the emitter's +0x280; OrientationBehavior unused). One uniform scale, the age map's
/// ScaleX by its multiplier and the particle's size, no owner's scale. Its colour the age map's by the multiplier, its
/// alpha by the emitter's opacity (written to the submission's +0xD0; that it is the shader's `aur_vExternalColor` is
/// inferred, DAOLib EFFECTS.md). A particle's roll is InitialRotation + randS * range (`InitRoll` 0x005AC9A0, read:
/// 0x005AC9EE-0x005ACA09), as [`birth`] draws an angle; its own streams (0x00C32230, 0x00C323A4) are this one's here.
/// The frame (ctx+0xE0) is left: no reader of it is read.
#[allow(clippy::too_many_arguments)]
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
    materials: &mut Assets<DaoVfxMesh>,
) {
    let up = emitter.mesh_up_axis;
    let shown = if opacity > 0.0 { sim.particles.len() } else { 0 };
    while sim.chunky.len() < shown {
        let Some(material) = materials.get(base).cloned().map(|m| materials.add(m)) else {
            return;
        };
        let slot = commands
            .spawn((
                Name::new("mesh particle"),
                Transform::IDENTITY,
                Visibility::Hidden,
                ChildOf(root),
                PartOf(effect),
            ))
            .id();
        for chunk in chunks {
            commands.spawn((
                Mesh3d(chunk.clone()),
                MeshMaterial3d(material.clone()),
                NoFrustumCulling,
                Transform::IDENTITY,
                ChildOf(slot),
            ));
        }
        sim.chunky.push((slot, material));
    }
    let EmitterSim { sim: rules, chunky, .. } = &*sim;
    let live = &rules.live;
    for (i, (slot, material)) in chunky.iter().enumerate() {
        let Some(p) = rules.particles.get(i).filter(|_| i < shown) else {
            commands.entity(*slot).try_insert(Visibility::Hidden);
            continue;
        };
        // The call at 0x00583802; the mesh emitter's RenderPasses also calls it, and its readings do not agree.
        let (colour, scale_x, _) = evaluate_age_map(&emitter.age_map, life_share(p));
        // Not saturated (0x00583807); the owner's colour only with UseVariationTint.
        let mut colour = Vec4::from_array(colour) * Vec4::from_array(live.colour) * tint.unwrap_or(Vec4::ONE);
        colour.w *= opacity;
        if let Some(mut m) = materials.get_mut(material) {
            m.params.external_colour = colour;
        }
        let turn = get_orientation(p.velocity, paragon_core::math::Vec3::from_array(up), p.axes.a, p.angle).glam();
        commands.entity(*slot).try_insert((
            Visibility::Inherited,
            Transform {
                translation: p.position.glam(),
                rotation: turn,
                scale: Vec3::splat(scale_x * live.scale_x * p.size),
            },
        ));
    }
}
