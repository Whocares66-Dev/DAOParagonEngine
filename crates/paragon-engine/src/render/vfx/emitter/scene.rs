//! Bevy transforms and collision queries in core's level space.

use crate::render::vfx::start::BoundShape;
use crate::vector::ToCore;
use bevy::{math::Affine3A, prelude::*};
use paragon_core::rendering::emitter::{
    blueprint::ShapeKind,
    sim::{NodeFrame, ParticleScene, Pose, WorldShape},
};

/// A shape's kind as core names it.
fn shape_kind(kind: paragon_assets::ShapeKind) -> ShapeKind {
    match kind {
        paragon_assets::ShapeKind::Sphere => ShapeKind::Sphere,
        paragon_assets::ShapeKind::Box => ShapeKind::Box,
        paragon_assets::ShapeKind::Capsule => ShapeKind::Capsule,
        paragon_assets::ShapeKind::Other => ShapeKind::Other,
    }
}

/// An emitter node's frame for core from where Bevy has it in the level: its matrix, and its turn as the node's
/// orientation.
pub(crate) fn node_frame(at: Affine3A) -> NodeFrame {
    NodeFrame {
        matrix: at.core(),
        orientation: at.to_scale_rotation_translation().1.core(),
    }
}

/// A carrying frame for core from where Bevy has its node in the level: its place and its turn.
pub(crate) fn pose(at: Affine3A) -> Pose {
    Pose {
        position: Vec3::from(at.translation).core(),
        orientation: at.to_scale_rotation_translation().1.core(),
    }
}

/// The level's collision as the particles and splats ask it.
impl ParticleScene for crate::movement::ground::Ground {
    fn particle_sweep(
        &self,
        from: paragon_core::math::Vec3,
        to: paragon_core::math::Vec3,
        radius: f32,
    ) -> Option<(paragon_core::math::Vec3, paragon_core::math::Vec3)> {
        Self::particle_sweep(self, from.to_array(), to.to_array(), radius).map(|(centre, normal)| {
            (
                paragon_core::math::Vec3::from_array(centre),
                paragon_core::math::Vec3::from_array(normal),
            )
        })
    }

    fn particle_touches(&self, at: paragon_core::math::Vec3, radius: f32) -> bool {
        Self::particle_touches(self, at.to_array(), radius)
    }

    fn splat_ground(&self, at: paragon_core::math::Vec3) -> Option<f32> {
        Self::splat_ground(self, at.to_array())
    }
}

/// A bound shape in the level's space (what the physics scene's world getters give the sampler), `at` its node's place
/// in the level times its local place.
pub(super) fn world_shape(at: Affine3A, b: &BoundShape) -> WorldShape {
    let s = &b.shape;
    // A shape's local x, y and z in the level.
    let axes = [at.matrix3.x_axis, at.matrix3.y_axis, at.matrix3.z_axis].map(|a| Vec3::from(a).core());
    let radius = s.radius * at.matrix3.y_axis.length();
    match s.kind {
        paragon_assets::ShapeKind::Capsule => WorldShape {
            kind: shape_kind(s.kind),
            a: at.transform_point3(Vec3::new(0.0, -s.height * 0.5, 0.0)).core(),
            b: at.transform_point3(Vec3::new(0.0, s.height * 0.5, 0.0)).core(),
            radius,
            half: paragon_core::math::Vec3::ZERO,
            axes,
            volume: s.volume,
        },
        _ => WorldShape {
            kind: shape_kind(s.kind),
            a: Vec3::from(at.translation).core(),
            b: Vec3::from(at.translation).core(),
            radius,
            half: paragon_core::math::Vec3::from_array(s.dimensions),
            axes,
            volume: s.volume,
        },
    }
}
