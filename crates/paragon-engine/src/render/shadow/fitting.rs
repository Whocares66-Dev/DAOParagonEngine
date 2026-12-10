//! Fits the shadow cascades to the visible casters in each light camera.

use super::{CastsShadow, FadeoutObject, VanillaSun};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{LevelRoot, creature_spawn::DrawnAs, hero::Player};
use bevy::camera::primitives::Aabb;
use bevy::light::cascade::Cascade;
use bevy::light::{CascadeShadowConfig, Cascades, DirectionalLightShadowMap, NotShadowCaster};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::rendering::shadow_partition::{
    CasterBounds, EMPTY, PartitionNode, ViewCamera, build_frustum, build_light_space_hull, camera_jumped,
    fit_projection, mark_object_in_partition, set_light_direction,
};

/// The cascade of a map over `casters` in the sun's frame `axes` (the game's axes), for Bevy: its
/// depth 1 at the sun's side (reverse Z), so the game's depth is 1 less it.
pub(super) fn cascade_of(axes: &[Vec3; 3], world_from_level: Mat4, casters: &CasterBounds, texels: f32) -> Cascade {
    let level_from_light = Mat4::from_cols(axes[0].extend(0.0), axes[1].extend(0.0), axes[2].extend(0.0), Vec4::W);
    let world_from_cascade = world_from_level * level_from_light;
    // A map with no figure in it: one far below the world, which draws nothing and shades nothing.
    let (min, max) = if casters.cast {
        (casters.min.glam(), casters.max.glam())
    } else {
        (Vec3::splat(-1.0e6), Vec3::splat(-1.0e6 + 1.0))
    };
    let (x0, x1, y0, y1) = (min.x.floor(), max.x.ceil(), min.y.floor(), max.y.ceil());
    // The bounds' own depth, as they are (FitProjection 0x00453367 and 0x0045335D: no least thickness).
    let (z0, z1) = (min.z, max.z);
    let clip_from_cascade = Mat4::from_cols(
        Vec4::new(2.0 / (x1 - x0), 0.0, 0.0, 0.0),
        Vec4::new(0.0, 2.0 / (y1 - y0), 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0 / (z1 - z0), 0.0),
        Vec4::new(-(x0 + x1) / (x1 - x0), -(y0 + y1) / (y1 - y0), -z0 / (z1 - z0), 1.0),
    );
    Cascade {
        world_from_cascade,
        clip_from_cascade,
        clip_from_world: clip_from_cascade * world_from_cascade.inverse(),
        texel_size: (x1 - x0).max(y1 - y0) / texels,
    }
}

struct CasterSphere {
    min: Vec3,
    max: Vec3,
    centre: Vec3,
    radius: f32,
}

impl Default for CasterSphere {
    fn default() -> Self {
        Self {
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
            centre: Vec3::ZERO,
            radius: 0.0,
        }
    }
}

#[derive(Default)]
pub(super) struct CasterScratch {
    meshes: Vec<(Entity, Vec3, f32)>,
    objects: HashMap<Entity, CasterSphere>,
}

const VISIBLE_CASTER: [PartitionNode; 1] = [PartitionNode {
    casts: true,
    hidden: false,
}];

/// Replaces the vanilla sun's cascades, as Bevy fits them to the view, with the engine's fit to the
/// figures (0x00453240), for each view and each of the two maps.
pub(super) fn fit(
    map: Res<DirectionalLightShadowMap>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    views: Query<(&GlobalTransform, &Projection)>,
    casters: Query<
        (Entity, &GlobalTransform, &Aabb, &InheritedVisibility),
        (With<CastsShadow>, Without<NotShadowCaster>, Without<FadeoutObject>),
    >,
    parents: Query<&ChildOf>,
    objects: Query<(), Or<(With<DrawnAs>, With<Player>)>>,
    mut suns: Query<(&VanillaSun, &DirectionalLight, &CascadeShadowConfig, &mut Cascades)>,
    mut last: Local<HashMap<(Entity, usize), CasterBounds>>,
    mut cameras: Local<HashMap<Entity, (paragon_core::math::Vec3, paragon_core::math::Vec3)>>,
    mut scratch: Local<CasterScratch>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    if !suns.iter().any(|(_, light, config, cascades)| {
        light.shadow_maps_enabled && config.bounds.len() == 2 && !cascades.cascades.is_empty()
    }) {
        return;
    }
    let world_from_level = root.to_matrix();
    let level_from_world = root.affine().inverse();
    let CasterScratch {
        meshes,
        objects: spheres,
    } = &mut *scratch;
    meshes.clear();
    spheres.clear();
    // One sphere per object, built from its visible casting meshes (MarkObjectInPartition 0x00454BD0).
    for (mesh, global, aabb, shown) in &casters {
        if !shown.get() {
            continue;
        }
        // The object is the creature or the hero above the mesh (or the mesh itself).
        let object = std::iter::once(mesh)
            .chain(parents.iter_ancestors(mesh))
            .find(|&ancestor| objects.contains(ancestor))
            .unwrap_or(mesh);
        let centre = level_from_world.transform_point3(global.transform_point(Vec3::from(aabb.center)));
        let radius = Vec3::from(aabb.half_extents).length() * global.scale().max_element();
        let sphere = spheres.entry(object).or_default();
        sphere.min = sphere.min.min(centre);
        sphere.max = sphere.max.max(centre);
        meshes.push((object, centre, radius));
    }
    for sphere in spheres.values_mut() {
        sphere.centre = 0.5 * (sphere.min + sphere.max);
    }
    for &(object, centre, radius) in meshes.iter() {
        let sphere = spheres.get_mut(&object).expect("each casting mesh has an object");
        sphere.radius = sphere.radius.max(centre.distance(sphere.centre) + radius);
    }
    for (sun, light, config, mut cascades) in &mut suns {
        let [near_reach, far_reach] = config.bounds[..] else {
            continue;
        };
        if !light.shadow_maps_enabled {
            continue;
        }
        // The sun's frame (`SetLightDirection` 0x00452A90, core's).
        let sun_frame = set_light_direction(sun.going.core());
        let axes = sun_frame.map(ToGlam::glam);
        for (&view, map_cascades) in &mut cascades.cascades {
            let Ok((eye, projection)) = views.get(view) else {
                continue;
            };
            let Projection::Perspective(perspective) = projection else {
                continue;
            };
            // `SetCamera` (0x00452960): a camera that jumped restarts both maps' smoothing (`Partition::Invalidate`
            // 0x004517F0), so their fit takes this frame's bounds whole.
            let now = (eye.translation().core(), Vec3::from(eye.forward()).core());
            if cameras.insert(view, now).is_some_and(|was| camera_jumped(was, now)) {
                last.retain(|(v, _), _| *v != view);
            }
            // `UpdateSplits` (0x00453740): the two slices (core's `update_splits_slices`).
            let slices = paragon_core::rendering::shadow_maps::update_splits_slices(
                perspective.near,
                perspective.far,
                near_reach,
                far_reach,
            );
            // The view's camera in the level's frame, as `BuildFrustum` (0x00451DB0) asks it.
            let view_camera = ViewCamera {
                position: level_from_world.transform_point3(eye.translation()).core(),
                forward: level_from_world.transform_vector3(Vec3::from(eye.forward())).core(),
                right: level_from_world.transform_vector3(Vec3::from(eye.right())).core(),
                fov: perspective.fov,
                aspect: perspective.aspect_ratio,
            };
            map_cascades.clear();
            for (index, (near, far)) in slices.into_iter().enumerate() {
                // `Partition::BeginFrame` (0x00453710): the slice's corners and centre (core's `build_frustum`), then
                // the hull and its margin (core's `build_light_space_hull`: `ComputeLightSpaceBounds` 0x004534A0, the
                // box of the slice's eight corners through the light's view).
                let slice = build_frustum(&view_camera, near, far);
                let (hull, margin) = build_light_space_hull(&sun_frame, &slice.corners);
                // The slice's light camera (`SetUpLightCamera` 0x00452F90, core's `light_camera`) about its centre and
                // its first far corner (+0x110), its axes the exe's: not the sun frame's.
                let [.., toward_sun] = axes;
                let [_, _, _, _, far_corner, ..] = slice.corners;
                let camera = paragon_core::rendering::light_camera::set_up_light_camera(
                    (-toward_sun).core(),
                    slice.centre,
                    far_corner,
                );
                let mut box_ = EMPTY;
                let mut cast = false;
                for sphere in spheres.values() {
                    let centre = sphere.centre.core();
                    // Only an object the light camera's query reports is marked (`MarkObjectInPartition` 0x00454BD0 is
                    // the query's callback): here, one whose sphere the camera meets.
                    if camera.meets_sphere(centre, sphere.radius) {
                        cast |= mark_object_in_partition(
                            &mut box_,
                            &hull,
                            margin,
                            &sun_frame,
                            Some((centre, sphere.radius)),
                            &VISIBLE_CASTER,
                        );
                    }
                }
                // A sphere wholly outside the hull in x or y leaves the box inverted: no caster (inferred).
                cast &= box_.min.x <= box_.max.x && box_.min.y <= box_.max.y;
                let now = CasterBounds {
                    min: box_.min,
                    max: box_.max,
                    cast,
                };
                let kept = fit_projection(last.get(&(view, index)), now);
                last.insert((view, index), kept);
                map_cascades.push(cascade_of(&axes, world_from_level, &kept, map.size as f32));
            }
        }
    }
}
