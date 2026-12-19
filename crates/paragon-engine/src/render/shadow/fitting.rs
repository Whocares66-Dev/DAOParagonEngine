//! Texel-stabilized multi-cascade frustum fitting for directional sun shadows.

use super::VanillaSun;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::LevelRoot;
use bevy::light::cascade::Cascade;
use bevy::light::{CascadeShadowConfig, Cascades, DirectionalLightShadowMap};
use bevy::prelude::*;
use paragon_core::rendering::shadow_partition::ViewCamera;

/// Minimum sun elevation above the horizon (12 degrees).
/// Lifts vanilla DX9's 50-degree sun-angle clamp (`shadow_partition::STEEPEST = 0.6` rad, which
/// holds low suns within ~50 degrees of vertical) so low outdoor suns cast long, dramatic shadows
/// while keeping near-horizon directions artifact-free.
pub(super) const MIN_SUN_ELEVATION_RAD: f32 = 12.0 * std::f32::consts::PI / 180.0;

/// Maximum vertical caster height (metres) above a cascade slice used to size up-sun pullback.
const MAX_CASTER_HEIGHT: f32 = 35.0;
/// Floor on up-sun pullback (metres) so steep overhead suns still capture tall towers and bridges.
pub(super) const MIN_UP_SUN_PULLBACK: f32 = 65.0;
/// Cap on up-sun pullback (metres) so low suns do not pull in distant out-of-range forests.
pub(super) const MAX_UP_SUN_PULLBACK: f32 = 150.0;

/// Elevation-derived up-sun pullback (metres) beyond the cascade bounding sphere's sun-facing side:
/// `MAX_CASTER_HEIGHT / sin(elevation)` clamped to `[MIN_UP_SUN_PULLBACK, MAX_UP_SUN_PULLBACK]`.
/// Constant across camera rotation and translation so cascade depth precision stays tight and stable.
pub(super) fn up_sun_pullback(toward_sun: Vec3) -> f32 {
    let sin_elev = toward_sun.z.abs().max(MIN_SUN_ELEVATION_RAD.sin());
    (MAX_CASTER_HEIGHT / sin_elev).clamp(MIN_UP_SUN_PULLBACK, MAX_UP_SUN_PULLBACK)
}

/// Builds a right-handed orthonormal light frame `[right, up, toward_sun]` in game space (Z-up)
/// from light travel direction `going`, clamped only gently at [`MIN_SUN_ELEVATION_RAD`] above the
/// horizon.
pub(super) fn light_frame(going: Vec3) -> [Vec3; 3] {
    let min_sin = MIN_SUN_ELEVATION_RAD.sin();
    let min_cos = MIN_SUN_ELEVATION_RAD.cos();
    let mut d = going.normalize_or(Vec3::NEG_Z);
    if d.z > -min_sin {
        let horiz = d.truncate();
        let horiz_len = horiz.length();
        d = if horiz_len > 1e-5 {
            (horiz / horiz_len * min_cos).extend(-min_sin)
        } else {
            Vec3::NEG_Z
        };
    }
    let toward_sun = -d;
    let ref_up = if toward_sun.z.abs() < 0.99 { Vec3::Z } else { Vec3::Y };
    let right = ref_up.cross(toward_sun).normalize();
    let up = toward_sun.cross(right).normalize();
    [right, up, toward_sun]
}

/// Minimal bounding sphere `(center_distance_along_forward, radius)` enclosing a perspective
/// camera frustum slice `[near, far]`.
pub(super) fn frustum_bounding_sphere(near: f32, far: f32, fov: f32, aspect: f32) -> (f32, f32) {
    let tan_half_fov = (fov * 0.5).tan();
    let k2 = tan_half_fov * tan_half_fov * (1.0 + aspect * aspect);
    if k2 * (far + near) >= (far - near) {
        (far, far * k2.sqrt())
    } else {
        let center = 0.5 * (far + near) * (1.0 + k2);
        let dz = far - center;
        (center, (dz * dz + far * far * k2).sqrt())
    }
}

/// Builds a texel-snapped stable orthographic [`Cascade`] over a camera frustum slice `[near, far]`.
///
/// The diameter is rounded up to integer metres (constant across camera rotation and translation)
/// and the XY center is snapped to integer multiples of `texel_size` in light space so static world
/// shadows never crawl or shimmer as the camera moves. Depth follows Bevy's reverse-Z convention
/// (`1.0` at the sun-side near plane, `0.0` at the far plane) with generous up-sun pullback so tall
/// towers, cliffs, and tree canopies up-sun are never frustum-culled.
pub(super) fn stable_cascade(
    axes: &[Vec3; 3],
    world_from_level: Mat4,
    camera: &ViewCamera,
    near: f32,
    far: f32,
    texels: f32,
) -> Cascade {
    let (center_dist, radius) = frustum_bounding_sphere(near, far, camera.fov, camera.aspect);
    let diameter = (2.0 * radius).ceil().max(1.0);
    let texel_size = diameter / texels;
    let half = 0.5 * diameter;

    let pos = camera.position.glam();
    let fwd = camera.forward.glam().normalize_or(Vec3::X);
    let sphere_center = pos + fwd * center_dist;

    let cx = axes[0].dot(sphere_center);
    let cy = axes[1].dot(sphere_center);
    let cz = axes[2].dot(sphere_center);

    let snapped_x = (cx / texel_size).floor() * texel_size;
    let snapped_y = (cy / texel_size).floor() * texel_size;

    let x0 = snapped_x - half;
    let x1 = snapped_x + half;
    let y0 = snapped_y - half;
    let y1 = snapped_y + half;
    let z_back = cz - radius - 25.0;
    let z_front = cz + radius + up_sun_pullback(axes[2]);
    let depth_span = (z_front - z_back).max(1.0);

    let level_from_light = Mat4::from_cols(axes[0].extend(0.0), axes[1].extend(0.0), axes[2].extend(0.0), Vec4::W);
    let world_from_cascade = world_from_level * level_from_light;
    let clip_from_cascade = Mat4::from_cols(
        Vec4::new(2.0 / diameter, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / diameter, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0 / depth_span, 0.0),
        Vec4::new(-(x0 + x1) / diameter, -(y0 + y1) / diameter, -z_back / depth_span, 1.0),
    );
    Cascade {
        world_from_cascade,
        clip_from_cascade,
        clip_from_world: clip_from_cascade * world_from_cascade.inverse(),
        texel_size,
    }
}

/// Replaces the directional sun's cascades with texel-stabilized frustum-fitted cascades using the
/// true outdoor sun direction (or live per-room shadow vector indoors).
pub(super) fn fit(
    map: Res<DirectionalLightShadowMap>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    views: Query<(&GlobalTransform, &Projection)>,
    mut suns: Query<(&VanillaSun, &DirectionalLight, &CascadeShadowConfig, &mut Cascades)>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    if !suns.iter().any(|(_, light, config, cascades)| {
        light.shadow_maps_enabled && !config.bounds.is_empty() && !cascades.cascades.is_empty()
    }) {
        return;
    }
    let world_from_level = root.to_matrix();
    let level_from_world = root.affine().inverse();
    let texels = (map.size as f32).max(1.0);
    for (sun, light, config, mut cascades) in &mut suns {
        if !light.shadow_maps_enabled || config.bounds.is_empty() {
            continue;
        }
        let axes = if light.affects_lightmapped_mesh_diffuse {
            light_frame(sun.going)
        } else {
            paragon_core::rendering::shadow_partition::set_light_direction(sun.going.core()).map(ToGlam::glam)
        };
        let overlap = config.overlap_proportion.clamp(0.0, 0.5);
        for (&view, map_cascades) in &mut cascades.cascades {
            let Ok((eye, projection)) = views.get(view) else {
                continue;
            };
            let Projection::Perspective(perspective) = projection else {
                continue;
            };
            let view_camera = ViewCamera {
                position: level_from_world.transform_point3(eye.translation()).core(),
                forward: level_from_world.transform_vector3(Vec3::from(eye.forward())).core(),
                right: level_from_world.transform_vector3(Vec3::from(eye.right())).core(),
                fov: perspective.fov,
                aspect: perspective.aspect_ratio,
            };
            map_cascades.clear();
            let min_near = perspective.near.max(0.1);
            for (index, &far_bound) in config.bounds.iter().enumerate() {
                let raw_near = if index == 0 {
                    min_near
                } else {
                    (1.0 - overlap) * config.bounds[index - 1]
                };
                let far = far_bound.max(raw_near + 0.1);
                let near = raw_near.min(far - 0.1).max(0.01);
                map_cascades.push(stable_cascade(&axes, world_from_level, &view_camera, near, far, texels));
            }
        }
    }
}
