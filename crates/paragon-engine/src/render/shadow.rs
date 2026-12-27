//! Dynamic directional sun shadows: 3 texel-stabilized cascades (2048×2048) with cascade-adaptive
//! 12/8/4-tap Vogel-disk hardware PCF, true outdoor sun direction (lifted 50° vanilla clamp), and
//! distance-culled dynamic shadow casting from characters, cloth, alpha-tested SpeedTree foliage,
//! near grass, opaque outdoor architecture, and terrain chunks.

use crate::camera::projection::SplitBlend;
use crate::render::material::static_mesh::DaoStatic;
use crate::render::material::terrain::DaoTerrain;
use crate::render::render_path::{AreaLook, PathCamera};
use crate::vector::ToGlam;
use bevy::asset::embedded_asset;
use bevy::camera::primitives::Aabb;
use bevy::light::{
    CascadeShadowConfig, DirectionalLightShadowMap, NotShadowCaster, PointLight, PointLightShadowMap,
    SimulationLightSystems,
};
use bevy::prelude::*;
use paragon_core::rendering::shadow_maps::{SPLIT_BLEND_FROM, ShadowMaps, ShadowReach};
use paragon_core::rendering::shadow_partition::SIDE;

mod fitting;
#[cfg(test)]
mod tests;

use fitting::fit;

/// Unified shadow map side length in texels per cascade.
pub const SHADOW_MAP_SIZE: usize = 2048;
/// Cube shadow map side length per face for indoor/night dynamic practical point lights on High/Very High.
pub const POINT_SHADOW_MAP_SIZE: usize = 1024;
/// Reduced cube shadow map side length per face on Low/Medium graphics detail (`24 MiB` vs `96 MiB` for 4 lights).
pub const POINT_SHADOW_MAP_SIZE_MEDIUM: usize = 512;
/// Minimal `1×1` placeholder cube side when practical point-light shadows are inactive (matching
/// Bevy's own `FallbackImage` `1×1×6` cube-array convention, vs `24 MiB` at `1024×1024`).
pub const POINT_SHADOW_MAP_SIZE_OFF: usize = 1;
/// Maximum number of concurrent shadow-casting indoor/night practical point lights.
const MAX_PRACTICAL_SHADOW_LIGHTS: usize = 4;
/// Minimum separation (metres) between selected shadow-casting practical lights so paired flame
/// nodes on one brazier or campfire do not consume both shadow slots.
const PRACTICAL_SHADOW_MIN_SEPARATION_SQ: f32 = 1.5 * 1.5;
/// Hysteresis stickiness multiplier for lights already occupying a shadow slot.
const PRACTICAL_SHADOW_HYSTERESIS: f32 = 1.25;
/// Maximum position delta (metres) to match a candidate against an active shadow slot for hysteresis.
const PRACTICAL_SHADOW_MATCH_DIST_SQ: f32 = 0.35 * 0.35;
/// Unified 3-cascade reaches in metres (~1.6 cm/texel near, ~4.8 cm/texel mid, up to 105 m outdoor coverage).
pub const CASCADE_BOUNDS: [f32; 3] = [14.0, 42.0, 105.0];
/// Overlap fraction between adjacent cascades for smooth cross-fade in `dao_shadow.wesl`.
pub const CASCADE_OVERLAP: f32 = 0.15;
/// Maximum cascade shift (metres) when zoomed out into tactical camera (`SplitBlend`).
const TACTICAL_SHIFT_MAX: f32 = 10.0;
/// Hysteresis margins (metres) beyond the active mid-cascade reach (`cascade_bounds[1]`,
/// 42 m over-the-shoulder -> 52 m tactical) for grass shadow casting, ensuring continuous grass
/// shadows across the entire visible field in both over-the-shoulder and tactical views.
const GRASS_ENABLE_MARGIN: f32 = 16.0;
const GRASS_DISABLE_MARGIN: f32 = 28.0;
/// Hysteresis margins (metres) beyond the furthest cascade reach for enhanced shadow casters
/// (trees, bushes, and opaque outdoor architecture), preventing both mid-field shadow pop-in and
/// distant-map shadow overhead.
const ENHANCED_ENABLE_MARGIN: f32 = 12.0;
const ENHANCED_DISABLE_MARGIN: f32 = 24.0;
/// Minimum camera movement before re-evaluating near-grass shadow casters.
const CAMERA_MOVE_THRESHOLD_SQ: f32 = 1.5 * 1.5;
/// Minimum camera movement before re-evaluating enhanced shadow casters.
const ENHANCED_CAMERA_MOVE_THRESHOLD_SQ: f32 = 3.0 * 3.0;
/// Minimum dot product between previous and current ultrawide frustum plane normals before
/// rescanning shadow casters (`cos(0.81°) ≈ 0.9999`), avoiding full rescans from sub-degree
/// camera jitter while staying well inside the caster hysteresis margins.
const WIDE_FRUSTUM_NORMAL_DOT: f32 = 0.9999;

pub(crate) fn register(app: &mut App) {
    if app
        .world()
        .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
    {
        embedded_asset!(app, "shaders/dao_shadow.wesl");
    }
    app.insert_resource(PointLightShadowMap {
        size: POINT_SHADOW_MAP_SIZE_OFF,
    })
    .add_systems(Startup, (read_quality, load_library).chain())
    .init_resource::<Reach>()
    .init_resource::<SplitBlend>()
    .init_resource::<crate::camera::projection::SceneClip>()
    .add_systems(
        PostUpdate,
        (
            classify,
            classify_enhanced_world,
            apply,
            far_reach.after(crate::camera::CameraSystems::Apply),
            sync_enhanced_casters
                .after(TransformSystems::Propagate)
                .after(bevy::camera::CameraUpdateSystems),
            sync_near_grass_casters.after(TransformSystems::Propagate),
        )
            .chain(),
    )
    .add_systems(
        PostUpdate,
        sync_fadeout_casters
            .after(sync_near_grass_casters)
            .after(crate::camera::CameraFadeSystems)
            .before(fit),
    )
    .add_systems(
        PostUpdate,
        fit.after(SimulationLightSystems::UpdateDirectionalLightCascades)
            .before(SimulationLightSystems::UpdateLightFrusta),
    )
    .add_systems(
        PostUpdate,
        (steer_sun, sync_practical_shadow_lights)
            .after(crate::render::lights::prepare_lights)
            .after(TransformSystems::Propagate)
            .before(SimulationLightSystems::UpdateDirectionalLightCascades)
            .before(SimulationLightSystems::UpdateLightFrusta),
    );
}

/// The shadow shader library (`dao_shadow.wesl`), held alive so receiver shader imports resolve.
#[derive(Resource)]
struct ShadowLibrary {
    _handle: Handle<Shader>,
}

fn load_library(mut commands: Commands, assets: Option<Res<AssetServer>>) {
    let Some(assets) = assets else {
        return;
    };
    commands.insert_resource(ShadowLibrary {
        _handle: assets.load("embedded://paragon_engine/render/shaders/dao_shadow.wesl"),
    });
}

/// Shadow enablement and graphics detail level from `VideoOptions` (`EnableShadows`, `GraphicsDetailLevel`).
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct Quality(pub ShadowMaps);

/// VideoOptions.GraphicsDetailLevel, clamped to 0 to 3.
pub(crate) fn graphics_detail_from(options_file: Option<&std::path::Path>) -> i32 {
    paragon_core::rendering::shadow_maps::graphics_detail_of(&crate::ui::options::load_from(options_file))
}

/// Cube shadow map face resolution for the current graphics detail, real-time shadow setting, and
/// whether the active level is eligible for practical point-light shadows (indoor or night/twilight).
/// Daytime outdoor levels and disabled states use [`POINT_SHADOW_MAP_SIZE_OFF`] (`1×1`) so
/// `bevy_pbr`'s mandatory placeholder cube does not reserve `24 MiB` of unused `Depth32Float` VRAM.
pub(crate) fn point_shadow_map_size(quality: &ShadowMaps, realtime: bool, practical_eligible: bool) -> usize {
    if quality.maps().is_none() || !realtime || !practical_eligible {
        POINT_SHADOW_MAP_SIZE_OFF
    } else if quality.detail() <= 1 {
        POINT_SHADOW_MAP_SIZE_MEDIUM
    } else {
        POINT_SHADOW_MAP_SIZE
    }
}

fn read_quality(
    mut commands: Commands,
    settings: Option<Res<crate::settings::Settings>>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
) {
    let options = crate::ui::options::load_from(settings.as_ref().and_then(|s| s.options_file.as_deref()));
    let quality = Quality(ShadowMaps::at_start(&options));
    let realtime = enhancements.as_deref().is_none_or(|e| e.realtime_shadows);
    let point_size = point_shadow_map_size(&quality.0, realtime, true);
    info!(
        "sun shadow maps: enabled={} ({} cascades @ {}x{}, point {}x{})",
        quality.0.maps().is_some(),
        CASCADE_BOUNDS.len(),
        SHADOW_MAP_SIZE,
        SHADOW_MAP_SIZE,
        point_size,
        point_size,
    );
    commands.insert_resource(quality);
}

/// The directional shadow sun: a shadow-only directional light whose `going` vector is the way its
/// light travels in game axes (Z-up).
#[derive(Component)]
pub struct VanillaSun {
    going: Vec3,
}

/// A mesh whose model node casts runtime shadows (`MMHMeshCastRuntimeShadow`: characters, weapons,
/// and shadow-casting placeables).
#[derive(Component)]
#[component(storage = "SparseSet")]
pub struct CastsShadow;

/// A mesh that casts outdoor sun shadows (SpeedTree branches/fronds/leaf cards/leaf meshes and
/// opaque/alpha-tested level architecture) whenever shadows are enabled on an outdoor sun level
/// and the mesh is within the outer shadow reach.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[component(storage = "SparseSet")]
pub struct EnhancedShadowCaster;

/// A static world terrain or opaque architecture mesh eligible for the one-shot full-level macro
/// sun-depth map used by distant volumetric fog beyond live Cascade 2 reach. Never toggled by
/// live-cascade `NotShadowCaster` culling, and never read when volumetric fog is `Off`.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[component(storage = "SparseSet")]
pub(crate) struct MacroShadowCaster;

/// Hysteresis distances `(enable, disable)` in metres for [`EnhancedShadowCaster`] meshes,
/// given the active furthest cascade reach `max_reach`.
/// Trees, bushes, architecture, and terrain stay active past `max_reach` so shadows fade smoothly
/// across the outer cascade's 85..100% distance fade instead of popping in abruptly mid-hillside.
pub(crate) fn enhanced_cull_distances(max_reach: f32) -> (f32, f32) {
    (max_reach + ENHANCED_ENABLE_MARGIN, max_reach + ENHANCED_DISABLE_MARGIN)
}

#[derive(Clone, Copy)]
struct CasterView {
    eye: Vec3,
    wide: Option<bevy::camera::primitives::Frustum>,
}

impl CasterView {
    fn moved(&self, previous: &Self, threshold_sq: f32) -> bool {
        self.eye.distance_squared(previous.eye) >= threshold_sq
            || match (&self.wide, &previous.wide) {
                (Some(a), Some(b)) => a
                    .half_spaces
                    .iter()
                    .zip(&b.half_spaces)
                    .any(|(a, b)| a.normal().dot(b.normal()) < WIDE_FRUSTUM_NORMAL_DOT),
                (None, None) => false,
                _ => true,
            }
    }

    /// Keep the radial budget for nearby and offscreen casters. On ultrawide displays also include
    /// the visible edges of the slice, using the same hysteresis margins on the frustum planes.
    fn distance(&self, transform: &GlobalTransform, aabb: Option<&Aabb>, reach: f32) -> f32 {
        let (center, radius) = aabb.map_or_else(
            || (transform.translation(), 0.0),
            |aabb| {
                let center = transform.transform_point(Vec3::from(aabb.center));
                let m = transform.affine().matrix3;
                let max_scale_sq = m
                    .x_axis
                    .length_squared()
                    .max(m.y_axis.length_squared())
                    .max(m.z_axis.length_squared());
                (center, Vec3::from(aabb.half_extents).length() * max_scale_sq.sqrt())
            },
        );
        let offset = center - self.eye;
        let mut distance = offset.length();
        if distance > reach + radius
            && let Some(frustum) = &self.wide
        {
            // The four sides pass through the eye. Replace the display's far plane with the
            // cascade's view-depth bound, as in BuildFrustum (0x00451DB0) and dao_shadow.wesl.
            let [left, right, top, bottom, _, far] = frustum.half_spaces;
            let offset = offset.into();
            let depth = -far.normal().dot(offset);
            let outside = [left, right, top, bottom]
                .into_iter()
                .fold(depth - reach, |d, plane| d.max(-plane.normal().dot(offset)));
            distance = distance.min(reach + outside);
        }
        (distance - radius).max(0.0)
    }
}

/// A SpeedTree grass mesh that casts shadows into cascade 0 when within near-camera range.
#[derive(Component)]
#[component(storage = "SparseSet")]
pub struct NearGrassShadowCaster;

/// A mesh already sorted by [`classify`].
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(crate) struct Sorted;

/// Marks a [`crate::render::sky::SkyDome`] and its descendants so shadow systems check a single
/// sparse-set tag instead of walking `ChildOf` ancestors repeatedly.
#[derive(Component)]
#[component(storage = "SparseSet")]
struct UnderSkyDome;

#[derive(Default)]
struct SkyDomeScratch {
    stack: Vec<Entity>,
    newly_marked: bevy::platform::collections::HashSet<Entity>,
}

/// A `DaoStatic` or `DaoTerrain` mesh already inspected for [`EnhancedShadowCaster`] eligibility.
#[derive(Component)]
#[component(storage = "SparseSet")]
struct WorldCasterChecked;

/// Marks a mesh currently carrying the `fadeoutobject` submission attribute (`0x10`, `AnimBase::ApplyModelOpacity`
/// 0x00A61280): excluded from shadow passes while fading out.
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(crate) struct FadeoutObject;

/// A room's dynamic shadow as its definition holds it: [`paragon_assets::Room::dynamic_shadow_enabled`] and
/// [`paragon_assets::Room::dynamic_shadow_direction`], which carry the defaults of the exe's room reader (`CRoom::
/// LoadRml` 0x005D3750, 0x005D3931 to 0x005D3A18): on where the file has no `EnvRoomDynShadowEnabled`, and
/// `EnvRoomDynShadowDirection` (straight down where that is absent too) where it has no `DynamicShadowVectorGame`.
pub fn dyn_shadow(room: &paragon_assets::Room) -> paragon_core::rendering::lights::sun::DynShadow {
    paragon_core::rendering::lights::sun::DynShadow {
        enabled: room.dynamic_shadow_enabled(),
        vector: room.dynamic_shadow_direction(),
    }
}

/// [`dyn_shadow`] of a room's `.rml`; none for bytes that are no room's definition.
pub fn dyn_shadow_of(rml: &[u8]) -> Option<paragon_core::rendering::lights::sun::DynShadow> {
    paragon_assets::Room::parse(rml).ok().map(|room| dyn_shadow(&room))
}

/// Returns `true` when Paragon's enhanced real-time shadows are enabled (both vanilla shadows
/// active and **Options → Paragon → Graphics → Real-time shadows** checked).
fn enhanced_shadows_enabled(
    quality: Option<&Quality>,
    enhancements: Option<&crate::render::enhancements::GraphicsEnhancements>,
) -> bool {
    quality.is_none_or(|q| q.0.maps().is_some()) && enhancements.is_none_or(|e| e.realtime_shadows)
}

fn outdoor_shadows(
    quality: Option<&Quality>,
    enhancements: Option<&crate::render::enhancements::GraphicsEnhancements>,
    look: Option<&AreaLook>,
) -> bool {
    enhanced_shadows_enabled(quality, enhancements) && look.and_then(AreaLook::outdoor_sun).is_some()
}

/// Whether [`EnhancedShadowCaster`] world meshes (trees, bushes, opaque outdoor architecture, and
/// terrain chunks) should cast dynamic shadows: always on sunlit/moonlit outdoor levels, and also
/// on moonless outdoor night levels (sky present, no overhead room `VanillaSun`) while practical
/// point-light shadow maps are active. Indoor room levels stay off so ceilings never block the
/// room's downward `VanillaSun` and brazier geometry never self-occludes its own point light.
fn enhanced_shadows_active(
    quality: Option<&Quality>,
    enhancements: Option<&crate::render::enhancements::GraphicsEnhancements>,
    look: Option<&AreaLook>,
    practical_eligible: bool,
    has_sun: bool,
) -> bool {
    if !enhanced_shadows_enabled(quality, enhancements) {
        return false;
    }
    let Some(look) = look else {
        return false;
    };
    if look.outdoor_sun().is_some() {
        return true;
    }
    look.sky.is_some() && !has_sun && practical_eligible
}

/// Returns `true` if a `DaoStatic` material represents opaque or alpha-tested solid geometry
/// eligible to cast outdoor sun shadows (excluding `Black.psh` voids and blended/transparent passes).
pub(crate) fn is_opaque_architecture(material: &DaoStatic) -> bool {
    let variant = material.params.variant.x as u8;
    variant != 3 && material.params.misc.x >= 0.999 && !matches!(material.effective_alpha_mode(), AlphaMode::Blend)
}

/// Updates `VanillaSun`'s direction and syncs both local `Transform` and world `GlobalTransform`
/// immediately so `lights.directional_lights[0].direction_to_light` matches `fit`'s cascades on
/// the same frame (`steer_sun` runs after `TransformSystems::Propagate`).
fn apply_sun_direction(
    sun: &mut VanillaSun,
    transform: &mut Transform,
    global: &mut GlobalTransform,
    parent_global: Option<&GlobalTransform>,
    going: Vec3,
) {
    if sun.going != going {
        sun.going = going;
        *transform = Transform::default().looking_to(going.normalize_or(Vec3::NEG_Z), Vec3::Z);
        *global = parent_global.map_or_else(
            || GlobalTransform::from(*transform),
            |parent| parent.mul_transform(*transform),
        );
    }
}

/// Steers the shadow light on room levels to follow the focus room's dynamic shadow direction;
/// outdoor terrain levels keep their true sun direction.
fn steer_sun(
    lights: Option<Res<crate::world::level::lights::LevelLights>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut suns: Query<(&mut VanillaSun, &mut Transform, &mut GlobalTransform, Option<&ChildOf>)>,
    parents: Query<&GlobalTransform, Without<VanillaSun>>,
) {
    let Some(lights) = lights else { return };
    if ground.is_none_or(|g| g.chunked()) {
        return;
    }
    let going = lights.scene.manager.shadow_direction().glam();
    for (mut sun, mut transform, mut global, parent) in &mut suns {
        let parent_global = parent.and_then(|p| parents.get(p.parent()).ok());
        apply_sun_direction(&mut sun, &mut transform, &mut global, parent_global, going);
    }
}

/// Spawns the shadow-casting directional sun along `direction` (game axes, Z-up) with 3 cascades.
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
        CascadeShadowConfig {
            bounds: CASCADE_BOUNDS.to_vec(),
            overlap_proportion: CASCADE_OVERLAP,
            minimum_distance: 0.1,
        },
        Transform::default().looking_to(direction.normalize_or(Vec3::NEG_Z), Vec3::Z),
        VanillaSun { going: direction },
    )
}

/// Sorts each new mesh once, after its hierarchy is built: only flagged casters outside the sky
/// dome cast by default; outdoor trees, near grass, and architecture are managed by
/// [`sync_enhanced_casters`] and [`sync_near_grass_casters`]. Also tags [`crate::render::sky::SkyDome`]
/// descendants with [`UnderSkyDome`] once so downstream shadow systems avoid walking `ChildOf` chains.
fn classify(
    mut commands: Commands,
    meshes: Query<
        (
            Entity,
            Has<CastsShadow>,
            Has<NotShadowCaster>,
            Has<FadeoutObject>,
            Has<UnderSkyDome>,
        ),
        (With<Mesh3d>, Without<Sorted>),
    >,
    sky_roots: Query<
        Entity,
        Or<(
            (With<crate::render::sky::SkyDome>, Without<UnderSkyDome>),
            (With<UnderSkyDome>, Changed<Children>),
        )>,
    >,
    children: Query<&Children>,
    marked_sky: Query<(), With<UnderSkyDome>>,
    mut scratch: Local<SkyDomeScratch>,
) {
    let mut has_new_sky = false;
    if !sky_roots.is_empty() {
        let SkyDomeScratch { stack, newly_marked } = &mut *scratch;
        stack.clear();
        newly_marked.clear();
        for root in &sky_roots {
            if !marked_sky.contains(root) && newly_marked.insert(root) {
                commands.entity(root).insert(UnderSkyDome);
            }
            stack.push(root);
        }
        while let Some(entity) = stack.pop() {
            if let Ok(kids) = children.get(entity) {
                for child in kids.iter() {
                    if !marked_sky.contains(child) && newly_marked.insert(child) {
                        commands.entity(child).insert(UnderSkyDome);
                        stack.push(child);
                    }
                }
            }
        }
        has_new_sky = !newly_marked.is_empty();
    }
    for (mesh, casts, has_not_caster, fadeout, under_sky) in &meshes {
        let in_sky = under_sky || (has_new_sky && scratch.newly_marked.contains(&mesh));
        let mut entity = commands.entity(mesh);
        if !casts || fadeout || in_sky {
            entity.insert((Sorted, NotShadowCaster));
        } else {
            entity.insert(Sorted);
            if has_not_caster {
                entity.remove::<NotShadowCaster>();
            }
        }
    }
}

/// Tags newly spawned opaque / alpha-tested `DaoStatic` level architecture and `DaoTerrain` chunks
/// (outside `SkyDome`) with [`EnhancedShadowCaster`] so towers, arches, bridges, roofs,
/// hills, and cliffs cast real outdoor shadows across chunk borders.
fn classify_enhanced_world(
    mut commands: Commands,
    statics: Option<Res<Assets<DaoStatic>>>,
    static_meshes: Query<
        (Entity, &MeshMaterial3d<DaoStatic>, Has<CastsShadow>, Has<UnderSkyDome>),
        (With<Mesh3d>, Without<WorldCasterChecked>),
    >,
    terrain_meshes: Query<
        (Entity, Has<CastsShadow>, Has<UnderSkyDome>),
        (
            With<Mesh3d>,
            With<MeshMaterial3d<DaoTerrain>>,
            Without<WorldCasterChecked>,
        ),
    >,
) {
    if let Some(statics) = statics {
        for (mesh, material_handle, casts_vanilla, under_sky) in &static_meshes {
            let Some(material) = statics.get(&material_handle.0) else {
                continue;
            };
            let mut entity = commands.entity(mesh);
            entity.insert(WorldCasterChecked);
            if !casts_vanilla && !under_sky && is_opaque_architecture(material) {
                entity.insert((EnhancedShadowCaster, MacroShadowCaster));
            }
        }
    }
    for (mesh, casts_vanilla, under_sky) in &terrain_meshes {
        let mut entity = commands.entity(mesh);
        entity.insert(WorldCasterChecked);
        if !casts_vanilla && !under_sky {
            entity.insert((EnhancedShadowCaster, MacroShadowCaster));
        }
    }
}

/// Follow the actual viewport, including the 16:9 pillarbox in dialogue and cutscenes.
fn caster_ranges(
    cameras: &Query<(&GlobalTransform, Option<&Projection>), With<PathCamera>>,
    suns: &Query<&CascadeShadowConfig, With<VanillaSun>>,
) -> (Option<CasterView>, f32, f32) {
    use bevy::camera::CameraProjection;
    let sun = suns.iter().next();
    let view = cameras.iter().next().map(|(transform, projection)| CasterView {
        eye: transform.translation(),
        wide: match projection {
            Some(Projection::Perspective(p)) if sun.is_some() && p.aspect_ratio > 16.0 / 9.0 => {
                Some(p.compute_frustum(transform))
            }
            _ => None,
        },
    });
    let bounds = sun.map_or(CASCADE_BOUNDS.as_slice(), |config| config.bounds.as_slice());
    let outer = bounds.last().copied().unwrap_or(CASCADE_BOUNDS[2]);
    let mid = bounds
        .get(1)
        .or_else(|| bounds.last())
        .copied()
        .unwrap_or(CASCADE_BOUNDS[1]);
    (view, outer, mid)
}

/// Both caster groups rescan on a change in coverage. Track the last scan, so a
/// sequence of small camera steps still reaches the group's movement threshold.
#[derive(Default)]
struct CasterScan {
    active: Option<bool>,
    camera: Option<CasterView>,
    reach: f32,
}

impl CasterScan {
    fn changed(&mut self, active: bool, camera: CasterView, reach: f32, threshold_sq: f32) -> bool {
        let changed = self.active != Some(active)
            || active
                && ((self.reach - reach).abs() >= 1.0
                    || self.camera.is_none_or(|old| camera.moved(&old, threshold_sq)));
        if changed {
            self.active = Some(active);
            self.camera = Some(camera);
            self.reach = reach;
        }
        changed
    }
}

fn grass_cull_distances(mid_reach: f32) -> (f32, f32) {
    (mid_reach + GRASS_ENABLE_MARGIN, mid_reach + GRASS_DISABLE_MARGIN)
}

#[allow(clippy::too_many_arguments)]
fn sync_distance_culled_casters<'a>(
    commands: &mut Commands,
    scan: &mut CasterScan,
    active: bool,
    eye: CasterView,
    reach: f32,
    move_threshold_sq: f32,
    (enable_dist, disable_dist): (f32, f32),
    all: impl IntoIterator<Item = (Entity, &'a GlobalTransform, Option<&'a Aabb>, bool, bool)>,
    added: impl IntoIterator<Item = (Entity, &'a GlobalTransform, Option<&'a Aabb>, bool, bool)>,
) {
    let mut apply_one =
        |(mesh, transform, aabb, has_not_caster, fadeout): (Entity, &GlobalTransform, Option<&Aabb>, bool, bool)| {
            if !active || fadeout {
                if !has_not_caster {
                    commands.entity(mesh).try_insert(NotShadowCaster);
                }
                return;
            }
            let dist = eye.distance(transform, aabb, reach);
            if has_not_caster && dist <= enable_dist {
                commands.entity(mesh).try_remove::<NotShadowCaster>();
            } else if !has_not_caster && dist > disable_dist {
                commands.entity(mesh).try_insert(NotShadowCaster);
            }
        };

    if scan.changed(active, eye, reach, move_threshold_sq) {
        for item in all {
            apply_one(item);
        }
    } else {
        for item in added {
            apply_one(item);
        }
    }
}

/// Keeps `NotShadowCaster` synchronized on [`EnhancedShadowCaster`] meshes (trees, bushes, and
/// outdoor architecture), distance-culling casters beyond the outer shadow reach with hysteresis.
/// Skips cleanly when no camera is present, visits only added meshes on steady frames, and
/// re-evaluates on camera movement (`>= 3 m`), cascade reach changes, outdoor-sun/shadow-enablement
/// changes, or newly spawned/bounded meshes.
#[allow(clippy::too_many_arguments)]
fn sync_enhanced_casters(
    mut commands: Commands,
    quality: Option<Res<Quality>>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    look: Option<Res<AreaLook>>,
    lights: Option<Res<crate::world::level::lights::LevelLights>>,
    cameras: Query<(&GlobalTransform, Option<&Projection>), With<PathCamera>>,
    suns: Query<&CascadeShadowConfig, With<VanillaSun>>,
    all: Query<
        (
            Entity,
            &GlobalTransform,
            Option<&Aabb>,
            Has<NotShadowCaster>,
            Has<FadeoutObject>,
        ),
        (With<EnhancedShadowCaster>, Without<CastsShadow>),
    >,
    added: Query<
        (
            Entity,
            &GlobalTransform,
            Option<&Aabb>,
            Has<NotShadowCaster>,
            Has<FadeoutObject>,
        ),
        (
            With<EnhancedShadowCaster>,
            Or<(Added<EnhancedShadowCaster>, Added<Aabb>)>,
            Without<CastsShadow>,
        ),
    >,
    mut scan: Local<CasterScan>,
) {
    let (Some(eye), max_reach, _) = caster_ranges(&cameras, &suns) else {
        return;
    };
    let active = enhanced_shadows_active(
        quality.as_deref(),
        enhancements.as_deref(),
        look.as_deref(),
        practical_point_shadows_eligible(lights.as_deref()),
        !suns.is_empty(),
    );
    sync_distance_culled_casters(
        &mut commands,
        &mut scan,
        active,
        eye,
        max_reach,
        ENHANCED_CAMERA_MOVE_THRESHOLD_SQ,
        enhanced_cull_distances(max_reach),
        all,
        added,
    );
}

/// Enables shadow casting on [`NearGrassShadowCaster`] meshes within mid-cascade range of the
/// active camera (expanding automatically with tactical zoom and with hysteresis to prevent
/// thrashing) and disables it on distant grass for high FPS. Skips cleanly when no camera is present.
#[allow(clippy::too_many_arguments)]
fn sync_near_grass_casters(
    mut commands: Commands,
    quality: Option<Res<Quality>>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    look: Option<Res<AreaLook>>,
    cameras: Query<(&GlobalTransform, Option<&Projection>), With<PathCamera>>,
    suns: Query<&CascadeShadowConfig, With<VanillaSun>>,
    all: Query<
        (
            Entity,
            &GlobalTransform,
            Option<&Aabb>,
            Has<NotShadowCaster>,
            Has<FadeoutObject>,
        ),
        (With<NearGrassShadowCaster>, Without<CastsShadow>),
    >,
    added: Query<
        (
            Entity,
            &GlobalTransform,
            Option<&Aabb>,
            Has<NotShadowCaster>,
            Has<FadeoutObject>,
        ),
        (
            With<NearGrassShadowCaster>,
            Or<(Added<NearGrassShadowCaster>, Added<Aabb>)>,
            Without<CastsShadow>,
        ),
    >,
    mut scan: Local<CasterScan>,
) {
    let (Some(eye), _, mid_reach) = caster_ranges(&cameras, &suns) else {
        return;
    };
    let active = outdoor_shadows(quality.as_deref(), enhancements.as_deref(), look.as_deref());
    sync_distance_culled_casters(
        &mut commands,
        &mut scan,
        active,
        eye,
        mid_reach,
        CAMERA_MOVE_THRESHOLD_SQ,
        grass_cull_distances(mid_reach),
        all,
        added,
    );
}

/// Syncs `NotShadowCaster` as `FadeoutObject` (`attribute fadeoutobject`, 0x10) is added or removed
/// on any shadow caster (`CastsShadow`, `EnhancedShadowCaster`, or `NearGrassShadowCaster`).
#[allow(clippy::too_many_arguments)]
fn sync_fadeout_casters(
    mut commands: Commands,
    quality: Option<Res<Quality>>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    look: Option<Res<AreaLook>>,
    lights: Option<Res<crate::world::level::lights::LevelLights>>,
    cameras: Query<(&GlobalTransform, Option<&Projection>), With<PathCamera>>,
    suns: Query<&CascadeShadowConfig, With<VanillaSun>>,
    added: Query<
        (Entity, Has<NotShadowCaster>),
        (
            Or<(
                With<CastsShadow>,
                With<EnhancedShadowCaster>,
                With<NearGrassShadowCaster>,
            )>,
            With<Sorted>,
            Added<FadeoutObject>,
        ),
    >,
    mut removed: RemovedComponents<FadeoutObject>,
    casters: Query<(
        Has<CastsShadow>,
        Has<EnhancedShadowCaster>,
        Has<NearGrassShadowCaster>,
        Option<&GlobalTransform>,
        Option<&Aabb>,
        Has<Sorted>,
        Has<FadeoutObject>,
        Has<NotShadowCaster>,
        Has<UnderSkyDome>,
    )>,
) {
    for (mesh, has_not_caster) in &added {
        if !has_not_caster {
            commands.entity(mesh).try_insert(NotShadowCaster);
        }
    }
    let outdoor_active = outdoor_shadows(quality.as_deref(), enhancements.as_deref(), look.as_deref());
    let enhanced_active = enhanced_shadows_active(
        quality.as_deref(),
        enhancements.as_deref(),
        look.as_deref(),
        practical_point_shadows_eligible(lights.as_deref()),
        !suns.is_empty(),
    );
    let (camera_pos, max_reach, mid_reach) = caster_ranges(&cameras, &suns);
    let (enhanced_enable_dist, _) = enhanced_cull_distances(max_reach);
    let (grass_enable_dist, _) = grass_cull_distances(mid_reach);
    for mesh in removed.read() {
        let Ok((vanilla, enhanced, grass, transform, aabb, sorted, fadeout, has_not_caster, under_sky)) =
            casters.get(mesh)
        else {
            continue;
        };
        if !sorted || fadeout || !has_not_caster || under_sky {
            continue;
        }
        let enhanced_in_range = enhanced
            && enhanced_active
            && transform
                .zip(camera_pos.as_ref())
                .is_some_and(|(t, eye)| eye.distance(t, aabb, max_reach) <= enhanced_enable_dist);
        let near_grass = grass
            && outdoor_active
            && transform
                .zip(camera_pos.as_ref())
                .is_some_and(|(t, eye)| eye.distance(t, aabb, mid_reach) <= grass_enable_dist);
        if vanilla || enhanced_in_range || near_grass {
            commands.entity(mesh).try_remove::<NotShadowCaster>();
        }
    }
}

/// Shadow reach state (tracks cutscene range overrides and detail writes).
#[derive(Resource, Default)]
pub struct Reach(pub ShadowReach);

/// Computes the 3 cascade far bounds in metres from `base_bounds` (driven by `LodDistanceMode`),
/// expanding smoothly when zoomed out into tactical view (`blend > SPLIT_BLEND_FROM`) and honoring
/// any larger cutscene range override `override_far`.
pub(crate) fn cascade_bounds_for(base_bounds: [f32; 3], blend: f32, override_far: f32) -> [f32; 3] {
    let from = SPLIT_BLEND_FROM;
    let shift = if blend > from {
        ((blend - from) / (1.0 - from)).clamp(0.0, 1.0) * TACTICAL_SHIFT_MAX
    } else {
        0.0
    };
    let mut bounds = base_bounds.map(|b| b + shift);
    let last = bounds.len() - 1;
    bounds[last] = bounds[last].max(override_far);
    bounds
}

/// Updates the cascade bounds each frame (`ShadowMaps::Update` 0x00453900, core's `update_frame`): vanilla's two
/// maps end where the frame's slices do, the near map at the near reach and the far map at the far reach, both widened
/// as the tactical camera zooms out (`SplitBlend`) and the far taking a cutscene's range from the next frame (`Reach`).
/// Improvement over the exe (A55, the Real-time shadows option, on by default): Paragon's real-time cascades come from
/// `GraphicsEnhancements::lod`, widened in their own way, their last reaching at least as far as vanilla's far map.
fn far_reach(
    quality: Res<Quality>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    blend: Res<SplitBlend>,
    clip: Res<crate::camera::projection::SceneClip>,
    mut reach: ResMut<Reach>,
    mut far_writes_taken: Local<u32>,
    mut suns: Query<(&DirectionalLight, &mut CascadeShadowConfig), With<VanillaSun>>,
) {
    let reaches = quality.0.reaches();
    if *far_writes_taken != quality.0.far_writes() {
        *far_writes_taken = quality.0.far_writes();
        reach.0.set_detail_far(reaches.1);
    }
    let (level_near, _) = reaches;
    let Some([(_, near_end), (_, far_end)]) =
        reach
            .0
            .update_frame(level_near, quality.0.enabled(), blend.0, (clip.near, clip.far))
    else {
        return;
    };
    let realtime = enhancements.as_deref().is_none_or(|e| e.realtime_shadows);
    let realtime_bounds;
    let vanilla_bounds;
    let bounds: &[f32] = if realtime {
        let base_bounds = enhancements
            .as_deref()
            .map_or(CASCADE_BOUNDS, |e| e.lod_distance.shadow_cascade_bounds());
        realtime_bounds = cascade_bounds_for(base_bounds, blend.0, far_end);
        &realtime_bounds
    } else {
        vanilla_bounds = [near_end, far_end];
        &vanilla_bounds
    };
    for (sun, mut cascades) in &mut suns {
        if sun.shadow_maps_enabled && level_near > 0.0 {
            if cascades.bounds[..] != bounds[..] {
                cascades.bounds.clear();
                cascades.bounds.extend_from_slice(bounds);
            }
            if cascades.overlap_proportion != CASCADE_OVERLAP {
                cascades.overlap_proportion = CASCADE_OVERLAP;
            }
        }
    }
}

/// Applies shadow enablement, map resolution (2048×2048 for Paragon real-time shadows or vanilla
/// 1024×1024 when unchecked), and the shader mode flag
/// (`DirectionalLight::affects_lightmapped_mesh_diffuse`, `flags & 4u`) to the sun.
/// Cascade bounds and overlap are always maintained by [`far_reach`] immediately after this system.
fn apply(
    quality: Res<Quality>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    lights: Option<Res<crate::world::level::lights::LevelLights>>,
    mut map: ResMut<DirectionalLightShadowMap>,
    mut point_map: Option<ResMut<PointLightShadowMap>>,
    mut suns: Query<(&mut DirectionalLight, Ref<VanillaSun>)>,
) {
    let enabled = quality.0.maps().is_some();
    let realtime = enhancements.as_deref().is_none_or(|e| e.realtime_shadows);
    let settings_changed = quality.is_changed() || enhancements.as_ref().is_some_and(DetectChanges::is_changed);
    for (mut sun, vanilla) in &mut suns {
        if vanilla.is_added() || settings_changed {
            if sun.shadow_maps_enabled != enabled {
                sun.shadow_maps_enabled = enabled;
            }
            // Carry Paragon real-time shadow mode to `dao_shadow.wesl` via Bevy's built-in flag bit
            // `DIRECTIONAL_LIGHT_FLAGS_AFFECTS_LIGHTMAPPED_MESH_DIFFUSE` (`1 << 2`):
            // true => real-time shadows replace baked `lightmap.a` inside cascade reach;
            // false => vanilla character-only shadows combine with baked `lightmap.a` via `min()`.
            if sun.affects_lightmapped_mesh_diffuse != realtime {
                sun.affects_lightmapped_mesh_diffuse = realtime;
            }
        }
    }
    let size = if enabled && realtime {
        SHADOW_MAP_SIZE
    } else {
        quality.0.maps().map_or(SIDE, |m| m.size)
    };
    if map.size != size {
        map.size = size;
    }
    if let Some(point_map) = point_map.as_deref_mut() {
        let eligible = practical_point_shadows_eligible(lights.as_deref());
        let point_size = point_shadow_map_size(&quality.0, realtime, eligible);
        if point_map.size != point_size {
            point_map.size = point_size;
        }
    }
}

/// Shadow-only Bevy [`PointLight`] tracking a dominant nearby indoor/night practical light
/// (campfire, hearth, brazier, torch) so moving characters and props cast dynamic 360° shadows.
#[derive(Component)]
struct PracticalShadowLight {
    slot: usize,
}

/// Returns `true` when the level is indoor or dim enough (night/twilight) that practical point lights
/// should cast dynamic cube shadow maps.
fn practical_point_shadows_eligible(lights: Option<&crate::world::level::lights::LevelLights>) -> bool {
    let Some(lights) = lights else {
        return false;
    };
    let sun = lights.scene.manager.sun();
    let max_level = sun.level_colour[..3].iter().copied().fold(0.0_f32, f32::max);
    let max_figure = sun.figure_colour[..3].iter().copied().fold(0.0_f32, f32::max);
    max_level < 0.25 && max_figure < 0.25
}

/// Selects up to [`MAX_PRACTICAL_SHADOW_LIGHTS`] dominant nearby practical lights for cube shadow
/// casting, enforcing minimum separation between lights and hysteresis stickiness on active slots.
pub(crate) fn select_practical_shadow_lights(
    candidates: &[crate::render::practical_lights::PracticalLight],
    focus: Vec3,
    previous_positions: &[Vec3],
) -> Vec<crate::render::practical_lights::PracticalLight> {
    let mut ranked: Vec<(f32, crate::render::practical_lights::PracticalLight)> = candidates
        .iter()
        .filter_map(|&light| {
            if light.reach < 2.5 {
                return None;
            }
            let luma = crate::render::frame_space::luminance(light.color.max(Vec3::ZERO));
            if luma < 0.14 {
                return None;
            }
            let dist = light.position.distance(focus);
            if dist > light.reach + 12.0 {
                return None;
            }
            let mut score = luma * light.reach / (dist * dist + 2.0);
            if previous_positions
                .iter()
                .any(|prev| prev.distance_squared(light.position) <= PRACTICAL_SHADOW_MATCH_DIST_SQ)
            {
                score *= PRACTICAL_SHADOW_HYSTERESIS;
            }
            Some((score, light))
        })
        .collect();

    ranked.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));

    let mut chosen: Vec<crate::render::practical_lights::PracticalLight> =
        Vec::with_capacity(MAX_PRACTICAL_SHADOW_LIGHTS);
    for (_, light) in ranked {
        if chosen.len() >= MAX_PRACTICAL_SHADOW_LIGHTS {
            break;
        }
        if chosen
            .iter()
            .any(|c| c.position.distance_squared(light.position) < PRACTICAL_SHADOW_MIN_SEPARATION_SQ)
        {
            continue;
        }
        chosen.push(light);
    }
    chosen
}

#[allow(clippy::too_many_arguments)]
fn sync_practical_shadow_lights(
    mut commands: Commands,
    quality: Res<Quality>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    lights: Option<Res<crate::world::level::lights::LevelLights>>,
    roots: Query<&GlobalTransform, (With<crate::world::level::LevelRoot>, Without<PracticalShadowLight>)>,
    cameras: Query<&GlobalTransform, (With<PathCamera>, Without<PracticalShadowLight>)>,
    mut existing: Query<(
        Entity,
        &PracticalShadowLight,
        &mut PointLight,
        &mut Transform,
        &mut GlobalTransform,
    )>,
    mut candidates: Local<Vec<crate::render::practical_lights::PracticalLight>>,
) {
    let enabled = enhanced_shadows_enabled(Some(&quality), enhancements.as_deref())
        && practical_point_shadows_eligible(lights.as_deref());
    let selected = if enabled
        && let Some(lights) = lights.as_deref()
        && let Ok(root) = roots.single()
        && let Some(cam) = cameras.iter().next()
    {
        candidates.clear();
        crate::render::practical_lights::collect_practical_lights(&lights.scene.manager, root, &mut candidates);
        let focus = cam.translation() + cam.forward().as_vec3() * 5.0;
        let prev: Vec<Vec3> = existing.iter().map(|(_, _, _, _, g)| g.translation()).collect();
        select_practical_shadow_lights(&candidates, focus, &prev)
    } else {
        Vec::new()
    };

    let mut matched = [false; MAX_PRACTICAL_SHADOW_LIGHTS];
    for (entity, marker, mut point, mut transform, mut global) in &mut existing {
        if let Some(target) = selected.get(marker.slot) {
            matched[marker.slot] = true;
            let range = target.reach.clamp(4.0, 24.0);
            if (point.range - range).abs() > 0.05 {
                point.range = range;
            }
            if !point.shadow_maps_enabled {
                point.shadow_maps_enabled = true;
            }
            if transform.translation != target.position {
                transform.translation = target.position;
                *global = GlobalTransform::from(*transform);
            }
        } else {
            commands.entity(entity).despawn();
        }
    }

    for (slot, target) in selected.iter().enumerate() {
        if matched[slot] {
            continue;
        }
        let transform = Transform::from_translation(target.position);
        commands.spawn((
            Name::new(format!("practical shadow light {slot}")),
            PracticalShadowLight { slot },
            PointLight {
                color: Color::BLACK,
                intensity: 1.0,
                range: target.reach.clamp(4.0, 24.0),
                radius: 0.0,
                shadow_maps_enabled: true,
                contact_shadows_enabled: false,
                shadow_depth_bias: 0.014,
                shadow_normal_bias: 0.015,
                shadow_map_near_z: 0.12,
                ..default()
            },
            transform,
            GlobalTransform::from(transform),
        ));
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;
    use bevy::camera::CameraProjection;

    #[test]
    fn ultrawide_caster_view_ignores_sub_degree_jitter_and_rescans_on_meaningful_turn() {
        let wide = PerspectiveProjection {
            aspect_ratio: 32.0 / 9.0,
            fov: 60.0_f32.to_radians(),
            ..default()
        };
        let view_at = |yaw_deg: f32| {
            let transform = GlobalTransform::from_rotation(Quat::from_rotation_y(yaw_deg.to_radians()));
            CasterView {
                eye: Vec3::ZERO,
                wide: Some(wide.compute_frustum(&transform)),
            }
        };

        let base = view_at(0.0);
        // Sub-degree rotation stays inside the dot-product deadband and does not trigger a rescan.
        assert!(!view_at(0.25).moved(&base, ENHANCED_CAMERA_MOVE_THRESHOLD_SQ));
        // A meaningful rotation crosses the threshold and triggers a rescan.
        assert!(view_at(1.5).moved(&base, ENHANCED_CAMERA_MOVE_THRESHOLD_SQ));
    }

    #[test]
    fn pre_sorted_sky_dome_meshes_receive_under_sky_dome_marker_once() {
        let mut app = App::new();
        app.add_systems(
            Update,
            (classify, classify_enhanced_world, sync_fadeout_casters).chain(),
        );
        let dome = app.world_mut().spawn(crate::render::sky::SkyDome).id();
        let nested = app.world_mut().spawn(ChildOf(dome)).id();
        let pre_sorted = app
            .world_mut()
            .spawn((
                Mesh3d::default(),
                Sorted,
                CastsShadow,
                NotShadowCaster,
                FadeoutObject,
                ChildOf(nested),
            ))
            .id();

        app.update();
        assert!(app.world().get::<UnderSkyDome>(dome).is_some());
        assert!(app.world().get::<UnderSkyDome>(nested).is_some());
        assert!(app.world().get::<UnderSkyDome>(pre_sorted).is_some());

        // Removing FadeoutObject on a sky-dome descendant must never enable shadow casting.
        app.world_mut().entity_mut(pre_sorted).remove::<FadeoutObject>();
        app.update();
        assert!(app.world().get::<NotShadowCaster>(pre_sorted).is_some());
    }
}
