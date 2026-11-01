//! The sun's shadows on the vanilla path (#81), as the engine makes them. Read in DAOrigins.exe
//! (GOG; Renderer::ShadowMaps and the functions about it, 0x00451790 to 0x00455800) and in the
//! listings DAOElgaraShaders keeps (build/scratch/materials/listings):
//!
//! - Two maps of the sun, `kShadowMaps_SetPartitions` (0x00455580 asks Renderer::ShadowMaps::
//!   SetPartitions, 0x00455420): a near one for the view from the camera's near plane to 10 m and
//!   a far one from 10 m to 30 m (sqrt of the 900 at 0x00BF20B4), 512 a side at graphics detail 1
//!   and 2 and 1024 at 3, none at 0 (0x00BF20E0, set from VideoOptions.GraphicsDetailLevel by
//!   SetGraphicsDetailLevel 0x00458EB0 through SetDetailLevel 0x004556E0). The options' detail is
//!   given at start-up (0x0040E5F9, in 0x0040E4F0) before the renderer starts (the same function's
//!   call of IGraphicsInternal slot 1, StartRenderer 0x00529C70, which makes the maps: Create at
//!   0x00529DD1), so SetDetailLevel only stores it (0x004557A0) and Create takes its size from it and
//!   always the reaches 10 and 30 (0x004555E6). Only a detail changed while the game runs gives the
//!   reaches 5 and 15, 7 and 20, 10 and 30 for 1 to 3 (0x004556E0); Paragon reads the options once,
//!   so its maps are always 10 and 30. The slices move out by up to 10 m as the camera's own factor
//!   (its vfunction 0x98, 0x00453740) grows: not read, so not done.
//! - Only figures and what they carry are drawn into them (pssmmesh.vsh, pssmskinmesh.vsh; the
//!   pssmtree* shaders exist and never draw; a building's shadow is the lightmaps' alpha). The
//!   level's shaders read them (static1 and its variants, prop1, terrain1 to 3, spt_branch and
//!   spt_fronds: dao_shadow.wesl), the figures' own do not.
//! - The sun's way (0x00452A90): the scene light's direction, normalised, with its z set to
//!   -cos 0.6 (0x00BF2090) whenever acos z is more than 0.6, which for a sun going down is always,
//!   and normalised again: the shadows fall at most some 50 degrees from straight down, so a low
//!   sun's are shorter than its light says. The map's frame: rows a = X x d normalised,
//!   b = d x a normalised, and -d (stored at 0x00C1E830).
//! - A map's fit (0x00453240, each frame as the map is drawn): the bounds in the sun's frame of
//!   the figures' bounding spheres that the map's slice of the view can see or see the shadow of
//!   (Renderer::CShadowCasterCuller, 0x00A24E80 and 0x00A24BB0: the sphere in the slice's frustum,
//!   or swept up to 50 m along the light, 0x00C1C994, at 1.1 times its radius, 0x00AFEDB0), eased
//!   toward from the last frame's by 0.35 of the way (0x00BF2088) when the last frame had any,
//!   then the orthographic projection over floor(min) to ceil(max) in x and y, whole metres, and
//!   the bounds' own depth (0x004524D0). No figure in the slice: the map is the identity's and
//!   empty.
//! - The map is cleared to (1, 1, 1, 1) (0x00454F60), drawn by state PSSM (less-equal depth,
//!   culling CW, no bias). The near map's cover is blurred twice (0x00454510: dao_shadow.wesl),
//!   and only at graphics detail 2 and 3: BlurPartition (0x004518E0) runs for partition 0 alone and
//!   only when the detail [0x00BF22C8] is at least 2 (0x004518E0 to 0x004518F0). The far map is
//!   never blurred (its receivers read only its depth, which the blur leaves as it is).
//!
//! Stand-ins: the maps are Bevy's cascades of a shadow-only sun, their matrices replaced by the
//! engine's fit; a figure's sphere is its meshes' (each mesh's bounds, as figure_light.rs takes
//! them; the engine asks the object for its sphere, vfunction 0x88, not read); the sweep is
//! tested as a capsule against the slice's planes (0x00A247F0 not read); Bevy's shadow pass culls
//! back faces, the game's front (CULL_CW). PARAGON_NO_SUN_SHADOWS leaves them out.
//!
//! The enhanced path keeps Bevy's own shadows: its sun is a cascaded directional light casting
//! from every mesh, with the PBR materials.

use crate::render::render_path::RenderPath;
use crate::world::level::{DrawnAs, LevelRoot, Player};
use bevy::asset::embedded_asset;
use bevy::camera::primitives::Aabb;
use bevy::light::cascade::Cascade;
use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, Cascades, DirectionalLightShadowMap, NotShadowCaster,
    SimulationLightSystems,
};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::shader::{ShaderDefVal, ShaderSettings};

/// The vanilla path's near and far maps reach, in metres (kShadowMaps_SetPartitions, 0x004555E6),
/// at every detail the game starts with.
const NEAR_REACH: f32 = 10.0;
const FAR_REACH: f32 = 30.0;
/// The most a sun's way is from straight up before it is held there (0x00BF2090), in radians.
const STEEPEST: f32 = 0.6;
/// How far along the light a figure's shadow is followed into a slice (0x00C1C994), and its sphere's growth there.
const SWEEP: f32 = 50.0;
const SWEPT_RADIUS: f32 = 1.1;
/// The share of the way a map's bounds move to the frame's each frame (0x00BF2088).
const EASE: f32 = 0.35;

pub struct SunShadowPlugin;

impl Plugin for SunShadowPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_shadow.wesl");
        app.add_systems(Startup, (read_quality, load_library).chain())
            .add_systems(PostUpdate, (classify, apply).chain())
            .add_systems(
                PostUpdate,
                fit.after(SimulationLightSystems::UpdateDirectionalLightCascades)
                    .before(SimulationLightSystems::UpdateLightFrusta),
            );
    }
}

/// The level's shaders' shadow module (dao_shadow.wesl), held so their imports resolve.
#[derive(Resource)]
#[expect(dead_code, reason = "held for the shader cache, never read")]
struct ShadowLibrary(Handle<Shader>);

/// The shadow module's switch for the near map's blur (BlurPartition 0x004518E0). A module's own
/// shader defs are given to every shader that imports it, so the level's materials all see it.
const NEAR_BLUR: &str = "SHADOW_NEAR_BLUR";

fn load_library(mut commands: Commands, assets: Res<AssetServer>, quality: Res<Quality>) {
    let blur = quality.0.is_some_and(|maps| maps.near_blurred);
    commands.insert_resource(ShadowLibrary(
        assets
            .load_builder()
            .with_settings(move |settings: &mut ShaderSettings| {
                settings.shader_defs = vec![ShaderDefVal::Bool(NEAR_BLUR.into(), blur)];
            })
            .load("embedded://paragon/render/shaders/dao_shadow.wesl"),
    ));
}

/// The maps by the game's options as it starts (0x00455580, with the detail stored first by
/// 0x004556E0): their side, VideoOptions.GraphicsDetailLevel 1 and 2 giving 512 and 3 giving 1024,
/// the reaches 10 and 30 m at each, 0 none; none too with VideoOptions.EnableShadows off (inferred:
/// the option's reader, CClientOptions at 0x005EBB11, is not followed to the maps). The near map
/// is blurred at 2 and 3 (0x004518E0).
#[derive(Resource, Clone, Copy)]
struct Quality(Option<Maps>);

#[derive(Clone, Copy, Debug)]
struct Maps {
    size: usize,
    near_blurred: bool,
}

fn read_quality(mut commands: Commands) {
    let options = crate::ui::options::Options::load();
    // Clamped to 0 to 3 as the start-up's reader does before giving it (0x0040E4F0).
    let detail = (options.number("VideoOptions.GraphicsDetailLevel") as i32).clamp(0, 3);
    let maps = match detail {
        _ if options.number("VideoOptions.EnableShadows") == 0.0 => None,
        0 => None,
        detail => Some(Maps {
            size: if detail == 3 { 1024 } else { 512 },
            near_blurred: detail >= 2,
        }),
    };
    info!("sun's shadow maps on the vanilla path: {maps:?}");
    commands.insert_resource(Quality(maps));
}

/// The sun of the vanilla path: a light that gives no light, there for its shadow maps, which the
/// level's shaders read. `going` is the way its light travels, in the game's axes.
#[derive(Component)]
pub struct VanillaSun {
    going: Vec3,
}

/// A mesh that is a figure or carried by one: it casts the sun's shadow on the vanilla path.
#[derive(Component)]
struct Figure;

/// A mesh that is not: on the vanilla path it casts none.
#[derive(Component)]
struct Scenery;

/// A mesh of the sky dome, which casts on neither path (it is about the eye, and would shade the world).
#[derive(Component)]
struct Dome;

/// The sun that casts the vanilla path's shadows, its light going along `direction` (the game's axes).
pub fn vanilla_sun(direction: Vec3) -> impl Bundle {
    (
        Name::new("sun (shadows)"),
        DirectionalLight {
            color: Color::BLACK,
            illuminance: 1.0,
            shadow_maps_enabled: true,
            shadow_depth_bias: 0.0,
            shadow_normal_bias: 0.0,
            ..default()
        },
        CascadeShadowConfigBuilder {
            num_cascades: 2,
            first_cascade_far_bound: NEAR_REACH,
            maximum_distance: FAR_REACH,
            overlap_proportion: 0.0,
            ..default()
        }
        .build(),
        Transform::default().looking_to(direction.normalize_or(Vec3::NEG_Z), Vec3::Z),
        VanillaSun { going: direction },
    )
}

/// Sorts each new mesh into figures and scenery, by whether a creature (or the hero) is above it.
fn classify(
    mut commands: Commands,
    meshes: Query<Entity, (With<Mesh3d>, Without<Figure>, Without<Scenery>)>,
    parents: Query<&ChildOf>,
    figures: Query<(), Or<(With<DrawnAs>, With<Player>)>>,
    domes: Query<(), With<crate::render::sky::SkyDome>>,
) {
    for mesh in &meshes {
        let figure = figures.contains(mesh) || parents.iter_ancestors(mesh).any(|a| figures.contains(a));
        if figure {
            commands.entity(mesh).insert(Figure);
        } else if parents.iter_ancestors(mesh).any(|a| domes.contains(a)) {
            commands.entity(mesh).insert((Scenery, Dome, NotShadowCaster));
        } else {
            commands.entity(mesh).insert(Scenery);
        }
    }
}

/// On the vanilla path the scenery casts nothing, and the maps are the options' size (or there are
/// none); on the enhanced, everything casts.
fn apply(
    mut commands: Commands,
    path: Res<RenderPath>,
    quality: Res<Quality>,
    mut map: ResMut<DirectionalLightShadowMap>,
    mut suns: Query<&mut DirectionalLight, Added<VanillaSun>>,
    all: Query<Entity, (With<Scenery>, Without<Dome>)>,
    added: Query<Entity, (Added<Scenery>, Without<Dome>)>,
) {
    for mut sun in &mut suns {
        sun.shadow_maps_enabled = quality.0.is_some();
    }
    if path.is_changed() {
        map.size = match *path {
            RenderPath::Vanilla => quality.0.map_or(512, |m| m.size),
            RenderPath::Enhanced => 2048,
        };
    }
    let targets: Vec<Entity> = if path.is_changed() {
        all.iter().collect()
    } else {
        added.iter().collect()
    };
    for entity in targets {
        match *path {
            RenderPath::Vanilla => commands.entity(entity).insert(NotShadowCaster),
            RenderPath::Enhanced => commands.entity(entity).remove::<NotShadowCaster>(),
        };
    }
}

/// A map's bounds in the sun's frame as last fitted (the partition's +0x640 and +0x650), and whether
/// any figure was in them (+0x678).
#[derive(Clone, Copy)]
struct Fitted {
    min: Vec3,
    max: Vec3,
    cast: bool,
}

/// The sun's frame for light going `going` (0x00452A90): rows across, up, and toward the sun.
fn sun_axes(going: Vec3) -> [Vec3; 3] {
    let mut d = going.normalize_or(Vec3::NEG_Z);
    if d.z.clamp(-1.0, 1.0).acos() > STEEPEST {
        d.z = -STEEPEST.cos();
        d = d.normalize();
    }
    let a = Vec3::X.cross(d).normalize_or(Vec3::Y);
    let b = d.cross(a).normalize_or(Vec3::X);
    [b, a, -d]
}

/// The inward planes (normal, offset) of a slice of the view from its eight corners, near then
/// far, each bottom right, top right, top left, bottom left (`get_frustum_corners`).
fn slice_planes(c: &[Vec3; 8]) -> [(Vec3, f32); 6] {
    let centre = c.iter().copied().sum::<Vec3>() / 8.0;
    let plane = |p: Vec3, q: Vec3, r: Vec3| {
        let n = (q - p).cross(r - p).normalize_or_zero();
        let n = if n.dot(centre - p) < 0.0 { -n } else { n };
        (n, -n.dot(p))
    };
    [
        plane(c[0], c[1], c[2]),
        plane(c[4], c[5], c[6]),
        plane(c[0], c[1], c[5]),
        plane(c[1], c[2], c[6]),
        plane(c[2], c[3], c[7]),
        plane(c[3], c[0], c[4]),
    ]
}

/// Whether a figure's sphere, or the shadow it sends along the light, comes into a slice: no plane
/// has both the sphere and its swept end wholly outside.
fn reaches(planes: &[(Vec3, f32); 6], centre: Vec3, radius: f32, going: Vec3) -> bool {
    let end = centre + SWEEP * going;
    planes
        .iter()
        .all(|&(n, w)| n.dot(centre) + w >= -radius || n.dot(end) + w >= -SWEPT_RADIUS * radius)
}

/// The cascade of a map over `fitted` in the sun's frame `axes` (the game's axes), for Bevy: its
/// depth 1 at the sun's side (reverse Z), so the game's depth is 1 less it.
fn cascade_of(axes: &[Vec3; 3], world_from_level: Mat4, fitted: &Fitted, texels: f32) -> Cascade {
    let level_from_light = Mat4::from_cols(axes[0].extend(0.0), axes[1].extend(0.0), axes[2].extend(0.0), Vec4::W);
    let world_from_cascade = world_from_level * level_from_light;
    // A map with no figure in it: one far below the world, which draws nothing and shades nothing.
    let (min, max) = if fitted.cast {
        (fitted.min, fitted.max)
    } else {
        (Vec3::splat(-1.0e6), Vec3::splat(-1.0e6 + 1.0))
    };
    let (x0, x1, y0, y1) = (min.x.floor(), max.x.ceil(), min.y.floor(), max.y.ceil());
    let (z0, z1) = (min.z, max.z.max(min.z + 1.0e-3));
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

/// Replaces the vanilla sun's cascades, as Bevy fits them to the view, with the engine's fit to the
/// figures (0x00453240), for each view and each of the two maps.
fn fit(
    map: Res<DirectionalLightShadowMap>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    views: Query<(&GlobalTransform, &Projection)>,
    casters: Query<(&GlobalTransform, &Aabb, &InheritedVisibility), With<Figure>>,
    mut suns: Query<(&VanillaSun, &DirectionalLight, &CascadeShadowConfig, &mut Cascades)>,
    mut last: Local<HashMap<(Entity, usize), Fitted>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let world_from_level = root.to_matrix();
    let level_from_world = root.affine().inverse();
    let spheres: Vec<(Vec3, f32)> = casters
        .iter()
        .filter(|(_, _, shown)| shown.get())
        .map(|(global, aabb, _)| {
            let centre = global.transform_point(Vec3::from(aabb.center));
            let radius = Vec3::from(aabb.half_extents).length() * global.scale().max_element();
            (level_from_world.transform_point3(centre), radius)
        })
        .collect();
    for (sun, light, config, mut cascades) in &mut suns {
        let [near_reach, far_reach] = config.bounds[..] else {
            continue;
        };
        if !light.shadow_maps_enabled {
            continue;
        }
        let axes = sun_axes(sun.going);
        let going = -axes[2];
        let view_entities: Vec<Entity> = cascades.cascades.keys().copied().collect();
        for view in view_entities {
            let Ok((eye, projection)) = views.get(view) else {
                continue;
            };
            let Projection::Perspective(perspective) = projection else {
                continue;
            };
            let slices = [
                (perspective.near, near_reach),
                (near_reach, far_reach.min(perspective.far)),
            ];
            let mut fitted_cascades = Vec::with_capacity(slices.len());
            for (index, (near, far)) in slices.into_iter().enumerate() {
                let corners = projection
                    .get_frustum_corners(-near, -far)
                    .map(|c| level_from_world.transform_point3(eye.transform_point(Vec3::from(c))));
                let planes = slice_planes(&corners);
                let mut min = Vec3::splat(f32::MAX);
                let mut max = Vec3::splat(f32::MIN);
                let mut cast = false;
                for &(centre, radius) in &spheres {
                    if !reaches(&planes, centre, radius, going) {
                        continue;
                    }
                    let at = Vec3::new(axes[0].dot(centre), axes[1].dot(centre), axes[2].dot(centre));
                    min = min.min(at - radius);
                    max = max.max(at + radius);
                    cast = true;
                }
                let mut fitted = Fitted { min, max, cast };
                if let Some(was) = last.get(&(view, index))
                    && was.cast
                    && cast
                {
                    fitted.min = was.min + EASE * (min - was.min);
                    fitted.max = was.max + EASE * (max - was.max);
                }
                last.insert((view, index), fitted);
                fitted_cascades.push(cascade_of(&axes, world_from_level, &fitted, map.size as f32));
            }
            cascades.cascades.insert(view, fitted_cascades);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_low_sun_is_held_steeper() {
        // A sun 10 degrees above the horizon, going east: held to z = -cos 0.6 before normalising.
        let going = Vec3::new(10f32.to_radians().cos(), 0.0, -10f32.to_radians().sin());
        let [_, _, toward] = sun_axes(going);
        let d = -toward;
        let expected = Vec3::new(going.x, 0.0, -0.6f32.cos()).normalize();
        assert!((d - expected).length() < 1e-5, "{d} against {expected}");
        // About 50 degrees from straight down, not 80.
        let from_down = 180.0 - d.z.acos().to_degrees();
        assert!((from_down - 50.0).abs() < 1.0, "{from_down}");
    }

    #[test]
    fn the_frame_is_right_handed_and_toward_the_sun() {
        let [b, a, toward] = sun_axes(Vec3::new(0.3, -0.2, -0.9));
        assert!((b.cross(a) - toward).length() < 1e-5);
        assert!(toward.z > 0.0);
    }

    #[test]
    fn a_figure_out_of_sight_casts_into_the_slice() {
        // A slice of a camera at the origin looking along +y, 1 to 10 m; a figure 4 m beside its
        // right edge, whose shadow the sun sends into the slice or not.
        let corners = [
            Vec3::new(0.5, 1.0, -0.5),
            Vec3::new(0.5, 1.0, 0.5),
            Vec3::new(-0.5, 1.0, 0.5),
            Vec3::new(-0.5, 1.0, -0.5),
            Vec3::new(5.0, 10.0, -5.0),
            Vec3::new(5.0, 10.0, 5.0),
            Vec3::new(-5.0, 10.0, 5.0),
            Vec3::new(-5.0, 10.0, -5.0),
        ];
        let planes = slice_planes(&corners);
        assert!(reaches(&planes, Vec3::new(0.0, 5.0, 0.0), 1.0, Vec3::NEG_Z));
        let beside = Vec3::new(9.0, 5.0, 0.0);
        assert!(!reaches(&planes, beside, 1.0, Vec3::NEG_Z));
        assert!(reaches(&planes, beside, 1.0, Vec3::new(-0.5, 0.0, -0.8).normalize()));
    }

    #[test]
    fn the_cascade_spans_whole_metres_with_the_sun_side_at_one() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let fitted = Fitted {
            min: Vec3::new(0.2, -1.4, 2.0),
            max: Vec3::new(1.5, 0.1, 4.0),
            cast: true,
        };
        let c = cascade_of(&axes, Mat4::IDENTITY, &fitted, 1024.0);
        let at = |p: Vec3| c.clip_from_world.project_point3(p);
        assert!((at(Vec3::new(0.0, -2.0, 4.0)) - Vec3::new(-1.0, -1.0, 1.0)).length() < 1e-5);
        assert!((at(Vec3::new(2.0, 1.0, 2.0)) - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-5);
    }
}
