//! Snapshot visible distortion meshes and their material values for the render world.

use super::{DaoDistortion, DistortionDraw};
use crate::render::material::distortion::{DaoDistortionParams, DistortionKind};
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::ViewVisibility;
use bevy::prelude::*;
use bevy::render::Extract;

/// A draw as the render world takes it each frame.
pub(super) struct ExtractedDraw {
    pub(super) mesh: AssetId<Mesh>,
    pub(super) world_from_local: Mat4,
    /// The centre of the draw's bounds in the world, for its place in the mask's order.
    pub(super) centre: Vec3,
    pub(super) params: DaoDistortionParams,
    pub(super) distortion: AssetId<Image>,
    pub(super) modifiers: AssetId<Image>,
    pub(super) kind: DistortionKind,
}

#[derive(Resource, Default)]
pub(super) struct ExtractedDraws(pub(super) Vec<ExtractedDraw>);

pub(super) fn extract_draws(
    mut draws: ResMut<ExtractedDraws>,
    query: Extract<
        Query<(
            &ViewVisibility,
            &GlobalTransform,
            &Mesh3d,
            &DistortionDraw,
            Option<&Aabb>,
        )>,
    >,
    materials: Extract<Res<Assets<DaoDistortion>>>,
) {
    draws.0.clear();
    for (visible, transform, mesh, draw, bounds) in &query {
        if !visible.get() {
            continue;
        }
        let Some(material) = materials.get(&draw.0) else {
            continue;
        };
        let world_from_local = transform.to_matrix();
        let local = bounds.map_or(Vec3::ZERO, |b| Vec3::from(b.center));
        draws.0.push(ExtractedDraw {
            mesh: mesh.0.id(),
            world_from_local,
            centre: world_from_local.transform_point3(local),
            params: material.params,
            distortion: material.distortion.id(),
            modifiers: material.modifiers.id(),
            kind: material.kind,
        });
    }
}
