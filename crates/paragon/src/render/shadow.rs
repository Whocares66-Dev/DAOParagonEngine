//! The sun's shadows on the vanilla path (#81), as the engine makes them. Read in DAOrigins.exe
//! (GOG; Renderer::ShadowMaps and the functions about it, 0x00451790 to 0x00455800) and in the
//! listings DAOElgaraShaders keeps (build/scratch/materials/listings):
//!
//! - The frame's order is `ShadowMaps::Update` 0x00453900 (the sun's way, `UpdateSplits`, `ResetMatrices`, the blur
//!   width reset to 0.35), then per map `StartPartition` 0x00453440 (the eased fit), `Partition::BeginFrame` 0x00453710
//!   and `ComputeLightSpaceBounds` 0x004534A0 (the slice's box in the sun's frame, which the caster box is clamped to),
//!   each below.
//! - Two maps of the sun, `kShadowMaps_SetPartitions` (0x00455580 asks Renderer::ShadowMaps:: SetPartitions,
//!   0x00455420): a near one for the view from the camera's near plane to 10 m and a far one from 10 m to 30 m (sqrt of
//!   the 900 at 0x00BF20B4), 512 a side at graphics detail 1 and 2 and 1024 at 3, none at 0 (0x00BF20E0, set from
//!   VideoOptions.GraphicsDetailLevel by SetGraphicsDetailLevel 0x00458EB0 through SetDetailLevel 0x004556E0). The
//!   options' detail is given at start-up (0x0040E5F9, in 0x0040E4F0) before the renderer starts (the same function's
//!   call of IGraphicsInternal slot 1, StartRenderer 0x00529C70, which makes the maps: Create at 0x00529DD1), so
//!   SetDetailLevel only stores it (0x004557A0) and Create takes its size from it and always the reaches 10 and 30
//!   (0x004555E6). Only a detail changed while the game runs gives the reaches 5 and 15, 7 and 20, 10 and 30 for 1 to 3
//!   (0x004556E0); Paragon's `apply` follows them (core's `ShadowMaps::reaches`). UpdateSplits (0x00453740) widens the
//!   reaches (n' = n + d, f' = f + d, d = a*(20-n)) only when the camera's float +0x138 `a` is above 0.4; that float is
//!   0 from the camera's constructor (0x00465E71) and its writer, SetFloat138 (0x00465690), is the camera's slot 0x24,
//!   which `CClientExoApp::FrameUpdate` (0x005D7560) calls each frame through the scene camera's own slot 0x24
//!   (0x005377D0): 0 in a cutscene or a conversation, 1 less the explore camera's eased zoom while it orbits. So the
//!   reaches stay 10 and 30 in the close view and go out once the eased zoom (0 tactical to 1 close) is under 0.6, to
//!   20 and 40 in the tactical view (`far_reach`).
//! - Who casts is each mesh's own flag (#425): `MarkNodeInPartition` 0x00454D70 takes a node with a sphere, no flag
//!   0x400 and its casts-shadow slot true (+0x20; for a mesh 0x0055B450, the model's MMHMeshCastRuntimeShadow read by
//!   `ReadMeshBlueprint` 0x00594F5A, DAOLib #322), drawn by pssmmesh.vsh and pssmskinmesh.vsh. A figure's meshes set it
//!   (hm_arm_medd's ArmorM1); a placeable's that sets it casts too, a room's or a level model's never
//!   (`casts_into_sun_maps`); the pssmtree* shaders exist and never draw, and a building's shadow is the lightmaps'
//!   alpha. The level's shaders read them (static1 and its variants, prop1, terrain1 to 3, spt_branch and spt_fronds:
//!   dao_shadow.wesl), the figures' own do not.
//! - The sun's way (0x00452A90): the scene light's direction, normalised, with its z set to
//!   -cos 0.6 (0x00BF2090) whenever acos z is more than 0.6, which for a sun going down is always,
//!   and normalised again: the shadows fall at most some 50 degrees from straight down, so a low
//!   sun's are shorter than its light says. The map's frame: rows a = X x d normalised,
//!   b = d x a normalised, and -d (stored at 0x00C1E830).
//! - A map's fit (0x00453240, each frame as the map is drawn): the bounds in the sun's frame of the
//!   spheres of the objects that the light's own camera reports for the map's slice (no sweep and no
//!   50 m: `CShadowCasterCuller` is never made). That camera (`SetUpLightCamera` 0x00452F90) is
//!   orthographic, half-extent the slice's centre to its first far corner (at least 80 m away: the
//!   camera sits at the centre against the light by max(that, 80), 0x00AE7114), far twice that. Each
//!   sphere, at its own unscaled radius, goes into the box by `AddSphere` (0x00452570): x and y
//!   clamped to the slice's own box in the sun's frame and at least 1 m thick, the far side of z
//!   clamped likewise, the near side allowed past it by 3 times the slice's depth (+0x6B0, set by
//!   0x00453680 each frame); one sphere an object (`MarkObjectInPartition` 0x00454BD0). The bounds
//!   are eased toward from the last frame's by 0.35 of the way (0x00BF2088) when the last frame had
//!   any, then the orthographic projection over floor(min) to ceil(max) in x and y, whole metres,
//!   and the bounds' own depth (0x004524D0). No object in the slice: the map is the identity's and
//!   empty. Trees cast nothing, a node flagged 0x400 none (0x00454DCE).
//! - The map is cleared to (1, 1, 1, 1) (0x00454F60), drawn by state PSSM (less-equal depth,
//!   culling CW, no bias). The near map's cover is blurred twice (0x00454510: dao_shadow.wesl),
//!   and only at graphics detail 2 and 3: BlurPartition (0x004518E0) runs for partition 0 alone and
//!   only when the detail [0x00BF22C8] is at least 2 (0x004518E0 to 0x004518F0). The far map is
//!   never blurred (its receivers read only its depth, which the blur leaves as it is).
//!
//! Stand-ins: the maps are Bevy's cascades of a shadow-only sun, their matrices replaced by the engine's fit; which
//! objects the light's camera reports is Umbra's (occlusion and cells included, 0x00452E90) and is here every caster
//! whose sphere meets the camera's box (own design, standing in for Umbra, whose query is closed: the box is the one
//! `SetUpLightCamera` 0x00452F90 builds, the spheres are those of the objects the exe marks with
//! `MarkObjectInPartition` 0x00454BD0, one a creature and one a mesh for any other model); a figure's sphere is the
//! sphere about its meshes' bounds (render/lights.rs takes them; the engine asks the object, vfunction 0x88, which has
//! no decompile); an invisible caster (flag 0x10000, drawn into the map and not the main pass:
//! ADNodeInvisibleShadowCasterAffinity::Matches 0x0046E750) is only a node the main camera does not see
//! (MarkNodeInPartition 0x00454E75 sets it when the camera's visibility bit 0x20 is clear), which Bevy's shadow pass
//! already draws from outside the main view. What a script or the engine hides has node flags 0x100 or 0x200, which
//! make the node invisible to Umbra (SyncUmbraProperties 0x0053AD40), so the sun's camera never reports it and it casts
//! nothing, here as there. Nothing keeps a hidden node a caster. Bevy's shadow pass culls back faces, the game's front
//! (CULL_CW). PARAGON_NO_SUN_SHADOWS leaves them out.

use crate::camera::projection::SplitBlend;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{LevelRoot, creature_spawn::DrawnAs, hero::Player};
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
use paragon_core::rendering::shadow_maps::{ShadowMaps, ShadowReach};
use paragon_core::rendering::shadow_partition::{
    CasterBounds, EMPTY, PartitionNode, SIDE, ViewCamera, build_frustum, build_light_space_hull, camera_jumped,
    fit_projection, mark_object_in_partition, set_light_direction,
};

/// The vanilla path's near and far maps reach, in metres (kShadowMaps_SetPartitions, 0x004555E6),
/// at every detail the game starts with.
const NEAR_REACH: f32 = paragon_core::rendering::shadow_maps::CREATED_REACHES.0;
const FAR_REACH: f32 = paragon_core::rendering::shadow_maps::CREATED_REACHES.1;

pub(crate) mod compute;

pub struct SunShadowPlugin;

impl Plugin for SunShadowPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_shadow.wesl");
        embedded_asset!(app, "shaders/dao_shadow_blur.wgsl");
        app.add_plugins(compute::ShadowBlurPlugin);
        app.add_systems(Startup, (read_quality, load_library).chain())
            .init_resource::<Reach>()
            .init_resource::<SplitBlend>()
            .add_systems(
                PostUpdate,
                (classify, apply, far_reach.after(crate::camera::CameraSystems::Apply)).chain(),
            )
            .add_systems(
                PostUpdate,
                fit.after(SimulationLightSystems::UpdateDirectionalLightCascades)
                    .before(SimulationLightSystems::UpdateLightFrusta),
            )
            .add_systems(
                PostUpdate,
                steer_sun
                    .after(crate::render::lights::prepare_lights)
                    .before(SimulationLightSystems::UpdateDirectionalLightCascades),
            );
    }
}

/// The level's shaders' shadow module (dao_shadow.wesl), held so their imports resolve, and given its blur switch again
/// where the level changes.
#[derive(Resource)]
struct ShadowLibrary(Handle<Shader>);

/// The shadow module's switch for the near map's blur (BlurPartition 0x004518E0). A module's own
/// shader defs are given to every shader that imports it, so the level's materials all see it.
const NEAR_BLUR: &str = "SHADOW_NEAR_BLUR";

fn load_library(mut commands: Commands, assets: Res<AssetServer>, quality: Res<Quality>) {
    let blur = quality.0.maps().is_some_and(|maps| maps.near_blurred);
    commands.insert_resource(ShadowLibrary(
        assets
            .load_builder()
            .with_settings(move |settings: &mut ShaderSettings| {
                settings.shader_defs = vec![ShaderDefVal::Bool(NEAR_BLUR.into(), blur)];
            })
            .load("embedded://paragon/render/shaders/dao_shadow.wesl"),
    ));
}

/// The sun's maps: the flag and level the options give (`paragon_core::rendering::shadow_maps`: `SetEnabled`
/// 0x00451800, set at the start and again where the options change, `CClientOptions::ApplyChangedOptions` 0x005E1370 in
/// ui/options_menu.rs); from them the maps' side and the near map's blur are core's `ShadowMaps::maps`.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct Quality(pub ShadowMaps);

/// VideoOptions.GraphicsDetailLevel, clamped to 0 to 3 as the start-up's reader does before giving it (0x0040E4F0).
pub fn graphics_detail() -> i32 {
    paragon_core::rendering::shadow_maps::graphics_detail_of(&crate::ui::options::load())
}

fn read_quality(mut commands: Commands) {
    let quality = Quality(ShadowMaps::at_start(&crate::ui::options::load()));
    info!("sun's shadow maps on the vanilla path: {:?}", quality.0.maps());
    commands.insert_resource(quality);
}

/// The sun of the vanilla path: a light that gives no light, there for its shadow maps, which the
/// level's shaders read. `going` is the way its light travels, in the game's axes.
#[derive(Component)]
pub struct VanillaSun {
    going: Vec3,
}

/// A mesh whose model node casts into the sun's maps (MMHMeshCastRuntimeShadow, the node's casts-shadow slot
/// 0x0055B450): on the vanilla path these cast and no other mesh does. Inserted where a model's mesh is spawned.
#[derive(Component)]
pub struct CastsShadow;

/// A mesh already sorted (a dome or not).
#[derive(Component)]
struct Sorted;

/// Each room's dynamic shadow (EnvRoomDynShadowEnabled, DynamicShadowVectorGame), read from its `.rml`: the focus
/// room's is what a room level's shadows follow.
pub fn dyn_shadow_of(rml: &[u8]) -> Option<paragon_core::rendering::lights::sun::DynShadow> {
    let gff = paragon_assets::Gff4::parse(rml).ok()?;
    let enabled = gff.int(&[], 3055)? != 0;
    let v = gff.floats(&[], 3107);
    Some(paragon_core::rendering::lights::sun::DynShadow {
        enabled,
        vector: [*v.first()?, *v.get(1)?, *v.get(2)?, v.get(3).copied().unwrap_or(0.0)],
    })
}

/// The vanilla sun's way: the scene's light manager's shadow way (`GetShadowDirection` 0x00462290, prepared this frame
/// by render/lights.rs `prepare_lights`), in a room level, where it follows the focus room's dynamic shadow; a terrain
/// level's sun keeps the way it was spawned with, its sun's. The cascades' frame (`fit`) takes it.
fn steer_sun(
    lights: Option<Res<crate::world::level::lights::LevelLights>>,
    mut suns: Query<(&mut VanillaSun, &mut Transform)>,
) {
    let Some(lights) = lights else { return };
    if crate::movement::ground::walk_scene().is_none_or(|g| g.chunked()) {
        return;
    }
    let going = lights.scene.manager.shadow_direction().glam();
    for (mut sun, mut transform) in &mut suns {
        if sun.going != going {
            sun.going = going;
            *transform = Transform::default().looking_to(going.normalize_or(Vec3::NEG_Z), Vec3::Z);
        }
    }
}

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

/// Sorts each new mesh once, after its hierarchy is built: only flagged meshes outside the sky dome cast.
fn classify(
    mut commands: Commands,
    meshes: Query<(Entity, Has<CastsShadow>), (With<Mesh3d>, Without<Sorted>)>,
    parents: Query<&ChildOf>,
    domes: Query<(), With<crate::render::sky::SkyDome>>,
) {
    for (mesh, casts) in &meshes {
        let dome = parents.iter_ancestors(mesh).any(|a| domes.contains(a));
        let mut entity = commands.entity(mesh);
        entity.insert(Sorted);
        if dome || !casts {
            entity.insert(NotShadowCaster);
        } else {
            entity.remove::<NotShadowCaster>();
        }
    }
}

/// The far map's reach as the exe's globals hold it: the override a playing cut's shadow range puts there (0x007E21A0)
/// and the far reach squared `UpdateSplits` reads (0x00453761), core's [`ShadowReach`].
#[derive(Resource, Default)]
pub struct Reach(pub ShadowReach);

/// One `ShadowMaps::Update` (0x00453900) of the far reach: `UpdateSplits` (0x00453740) gives the far map its far from
/// the far reach squared, then `ResetMatrices` (0x00452CB0) lets a cut's range override it. With the maps off only the
/// first frame runs `ResetMatrices` (core's `ShadowReach::update_frame`). A level changed while the game runs stores
/// its far first (`SetDetailLevel` 0x004556E0). The far is held to the camera's far in `fit`, where the maps are set to
/// the figures. Both reaches move out by the camera's float +0x138 ([`SplitBlend`], which `CClientExoApp::FrameUpdate`
/// 0x005D7560 has set for the frame before the scene is drawn) where it is above 0.4 (0x00453778 on: core's
/// `update_splits_widened`).
fn far_reach(
    quality: Res<Quality>,
    blend: Res<SplitBlend>,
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
    // `Update` (0x00453900): the maps off run no splits (core's `update_frame`).
    let Some(far) = reach.0.update_frame(level_near, quality.0.enabled()) else {
        return;
    };
    let (near, far) = paragon_core::rendering::shadow_maps::update_splits_widened(level_near, far, blend.0);
    for (sun, mut cascades) in &mut suns {
        if sun.shadow_maps_enabled && level_near > 0.0 && cascades.bounds[..] != [near, far] {
            cascades.bounds = vec![near, far];
        }
    }
}

/// The maps are the options' size (or there are none).
fn apply(
    quality: Res<Quality>,
    library: Res<ShadowLibrary>,
    mut shaders: ResMut<Assets<Shader>>,
    mut map: ResMut<DirectionalLightShadowMap>,
    mut suns: Query<(&mut DirectionalLight, &mut CascadeShadowConfig, Ref<VanillaSun>)>,
) {
    let maps = quality.0.maps();
    for (mut sun, mut cascades, vanilla) in &mut suns {
        if vanilla.is_added() || quality.is_changed() {
            sun.shadow_maps_enabled = maps.is_some();
            // A level changed while the game runs gives the reaches by the level (`SetDetailLevel` 0x004556E0, tables
            // near 0/5/7/10, far 0/15/20/30, written at 0x00455728); level 0 has no maps.
            let (near, far) = quality.0.reaches();
            if maps.is_some() && near > 0.0 {
                cascades.bounds = vec![near, far];
            }
        }
    }
    if quality.is_changed()
        && let Some(mut shader) = shaders.get_mut(&library.0)
    {
        let blur = maps.is_some_and(|m| m.near_blurred);
        shader.shader_defs = vec![ShaderDefVal::Bool(NEAR_BLUR.into(), blur)];
    }
    if quality.is_changed() {
        // 512 is the side with no maps (0x00455580), as the level 1 and 2 give.
        map.size = maps.map_or(SIDE, |m| m.size);
    }
}

/// The cascade of a map over `casters` in the sun's frame `axes` (the game's axes), for Bevy: its
/// depth 1 at the sun's side (reverse Z), so the game's depth is 1 less it.
fn cascade_of(axes: &[Vec3; 3], world_from_level: Mat4, casters: &CasterBounds, texels: f32) -> Cascade {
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

/// Replaces the vanilla sun's cascades, as Bevy fits them to the view, with the engine's fit to the
/// figures (0x00453240), for each view and each of the two maps.
fn fit(
    map: Res<DirectionalLightShadowMap>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    views: Query<(&GlobalTransform, &Projection)>,
    casters: Query<(Entity, &GlobalTransform, &Aabb, &InheritedVisibility), With<CastsShadow>>,
    parents: Query<&ChildOf>,
    objects: Query<(), Or<(With<DrawnAs>, With<Player>)>>,
    mut suns: Query<(&VanillaSun, &DirectionalLight, &CascadeShadowConfig, &mut Cascades)>,
    mut last: Local<HashMap<(Entity, usize), CasterBounds>>,
    mut cameras: Local<HashMap<Entity, (paragon_core::math::Vec3, paragon_core::math::Vec3)>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let world_from_level = root.to_matrix();
    let level_from_world = root.affine().inverse();
    // One sphere an object (MarkObjectInPartition 0x00454BD0, core's `mark_object_in_partition`): about its shown
    // meshes' own spheres, with its casting meshes as its nodes (a mesh not shown is a hidden node).
    let mut parts: HashMap<Entity, (Vec<(Vec3, f32)>, Vec<PartitionNode>)> = HashMap::new();
    for (mesh, global, aabb, shown) in &casters {
        // The object is the creature or the hero above the mesh (or the mesh itself).
        let object = if objects.contains(mesh) {
            mesh
        } else {
            parents
                .iter_ancestors(mesh)
                .find(|&a| objects.contains(a))
                .unwrap_or(mesh)
        };
        let (spheres, nodes) = parts.entry(object).or_default();
        nodes.push(PartitionNode {
            casts: true,
            hidden: !shown.get(),
        });
        if shown.get() {
            let centre = global.transform_point(Vec3::from(aabb.center));
            let radius = Vec3::from(aabb.half_extents).length() * global.scale().max_element();
            spheres.push((level_from_world.transform_point3(centre), radius));
        }
    }
    let marked: Vec<(Option<(Vec3, f32)>, Vec<PartitionNode>)> = parts
        .into_values()
        .map(|(parts, nodes)| {
            if parts.is_empty() {
                return (None, nodes);
            }
            let (min, max) = parts
                .iter()
                .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(l, h), p| {
                    (l.min(p.0), h.max(p.0))
                });
            let centre = 0.5 * (min + max);
            let radius = parts.iter().map(|&(c, r)| c.distance(centre) + r).fold(0.0, f32::max);
            (Some((centre, radius)), nodes)
        })
        .collect();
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
        let view_entities: Vec<Entity> = cascades.cascades.keys().copied().collect();
        for view in view_entities {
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
            let mut map_cascades = Vec::with_capacity(slices.len());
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
                for (sphere, nodes) in &marked {
                    let sphere = *sphere;
                    // Only an object the light camera's query reports is marked (`MarkObjectInPartition` 0x00454BD0 is
                    // the query's callback): here, one whose sphere the camera meets.
                    if sphere.is_some_and(|(centre, radius)| !camera.meets_sphere(centre.core(), radius)) {
                        continue;
                    }
                    let sphere = sphere.map(|(centre, radius)| (centre.core(), radius));
                    cast |= mark_object_in_partition(&mut box_, &hull, margin, &sun_frame, sphere, nodes);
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
            cascades.cascades.insert(view, map_cascades);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `UpdateSplits` (0x00453740) reads the camera's float +0x138 (its slot 0x98, at 0x00453751) that `FrameUpdate`
    /// (0x005D7560) set this frame: at the camera's 0 the sun's maps reach 10 and 30 m, at 1 (the tactical view) 20 and
    /// 40, and back at 0 (a cutscene, a conversation) 10 and 30 again.
    #[test]
    fn the_suns_maps_reach_further_by_the_cameras_float() {
        let mut app = App::new();
        app.insert_resource(Quality(ShadowMaps::default()))
            .init_resource::<Reach>()
            .init_resource::<SplitBlend>()
            .add_systems(Update, far_reach);
        let sun = app
            .world_mut()
            .spawn((
                DirectionalLight {
                    shadow_maps_enabled: true,
                    ..default()
                },
                CascadeShadowConfig::default(),
                VanillaSun { going: Vec3::NEG_Z },
            ))
            .id();
        let bounds = |app: &mut App, blend: f32| {
            app.world_mut().resource_mut::<SplitBlend>().0 = blend;
            app.update();
            app.world().get::<CascadeShadowConfig>(sun).unwrap().bounds.clone()
        };
        assert_eq!(bounds(&mut app, 0.0), [NEAR_REACH, FAR_REACH]);
        assert_eq!(bounds(&mut app, 1.0), [20.0, 40.0]);
        assert_eq!(bounds(&mut app, 0.5), [15.0, 35.0]);
        assert_eq!(bounds(&mut app, 0.0), [NEAR_REACH, FAR_REACH]);
    }

    #[test]
    fn the_cascade_spans_whole_metres_with_the_sun_side_at_one() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let casters = caster_bounds(Vec3::new(0.2, -1.4, 2.0), Vec3::new(1.5, 0.1, 4.0), true);
        let c = cascade_of(&axes, Mat4::IDENTITY, &casters, 1024.0);
        let at = |p: Vec3| c.clip_from_world.project_point3(p);
        assert!((at(Vec3::new(0.0, -2.0, 4.0)) - Vec3::new(-1.0, -1.0, 1.0)).length() < 1e-5);
        assert!((at(Vec3::new(2.0, 1.0, 2.0)) - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-5);
    }

    /// The sun's frame for a sun going down and to the side, the game's way (`SetLightDirection` 0x00452A90): no axis
    /// along the level's own.
    fn tilted_sun() -> [Vec3; 3] {
        set_light_direction(Vec3::new(0.3, -0.4, -1.0).core()).map(ToGlam::glam)
    }

    /// A point's place in the sun's frame: its dot with each of the frame's rows (the view at 0x00C1E830).
    fn in_sun_frame(axes: &[Vec3; 3], p: Vec3) -> Vec3 {
        Vec3::new(axes[0].dot(p), axes[1].dot(p), axes[2].dot(p))
    }

    /// `BuildShadowMatrices` (0x004523B0, Multiply 0x00451B60 at 0x004523CA with the partition as A): the map's matrix
    /// (+0x40) is the projection times the sun's view, so a point goes into the sun's frame first and through the
    /// projection after.
    #[test]
    fn the_maps_matrix_is_the_projection_after_the_suns_view() {
        let axes = tilted_sun();
        let casters = caster_bounds(Vec3::new(-2.0, -3.0, -4.0), Vec3::new(3.0, 2.0, 5.0), true);
        let c = cascade_of(&axes, Mat4::IDENTITY, &casters, 512.0);
        for p in [Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0), Vec3::new(-2.5, 0.5, 1.5)] {
            let got = c.clip_from_world.project_point3(p);
            let expected = c.clip_from_cascade.project_point3(in_sun_frame(&axes, p));
            assert!((got - expected).length() < 1e-5, "{p}: {got} against {expected}");
        }
        // The other order (the sun's view after the projection) is not it.
        let p = Vec3::new(1.0, 2.0, 3.0);
        let swapped = Mat4::from_cols(axes[0].extend(0.0), axes[1].extend(0.0), axes[2].extend(0.0), Vec4::W)
            .transpose()
            * c.clip_from_cascade;
        assert!((swapped.project_point3(p) - c.clip_from_world.project_point3(p)).length() > 1e-3);
    }

    /// 0x004523B0 over FitProjection's box (0x00453240, OrthographicOffCenter 0x004524D0): with the sun tilted, a world
    /// point at the box's least x and y in the sun's frame lands at clip (-1, -1) and one at its greatest at (1, 1).
    #[test]
    fn the_maps_matrix_takes_the_boxs_corners_in_the_suns_frame_to_the_maps_edges() {
        let axes = tilted_sun();
        let casters = caster_bounds(Vec3::new(-2.0, -3.0, -4.0), Vec3::new(3.0, 2.0, 5.0), true);
        let c = cascade_of(&axes, Mat4::IDENTITY, &casters, 512.0);
        let world = |x: f32, y: f32, z: f32| axes[0] * x + axes[1] * y + axes[2] * z;
        let low = c.clip_from_world.project_point3(world(-2.0, -3.0, 1.0));
        let high = c.clip_from_world.project_point3(world(3.0, 2.0, 1.0));
        assert!((low.truncate() - Vec2::new(-1.0, -1.0)).length() < 1e-5, "{low}");
        assert!((high.truncate() - Vec2::new(1.0, 1.0)).length() < 1e-5, "{high}");
    }

    #[test]
    fn mesh_classification_uses_the_completed_hierarchy_once() {
        let mut app = App::new();
        app.add_systems(PostUpdate, classify);
        let dome = app.world_mut().spawn(crate::render::sky::SkyDome).id();
        let parent = app.world_mut().spawn(ChildOf(dome)).id();
        let sky = app.world_mut().spawn((Mesh3d::default(), CastsShadow)).id();
        // The hierarchy can be supplied after the mesh is inserted, before PostUpdate.
        app.world_mut().entity_mut(sky).insert(ChildOf(parent));
        let caster = app
            .world_mut()
            .spawn((Mesh3d::default(), CastsShadow, NotShadowCaster))
            .id();
        let receiver = app.world_mut().spawn(Mesh3d::default()).id();
        app.update();
        assert!(app.world().get::<NotShadowCaster>(sky).is_some());
        assert!(app.world().get::<NotShadowCaster>(caster).is_none());
        assert!(app.world().get::<NotShadowCaster>(receiver).is_some());
        // Classification is not repeated on reparenting or a later change of the caster flag.
        app.world_mut().entity_mut(sky).remove::<ChildOf>();
        app.world_mut().entity_mut(receiver).insert(CastsShadow);
        app.update();
        assert!(app.world().get::<NotShadowCaster>(sky).is_some());
        assert!(app.world().get::<NotShadowCaster>(receiver).is_some());
        // Meshes created on a later frame are classified too.
        let later = app.world_mut().spawn((Mesh3d::default(), CastsShadow)).id();
        app.update();
        assert!(app.world().get::<Sorted>(later).is_some());
        assert!(app.world().get::<NotShadowCaster>(later).is_none());
    }

    /// The body of `map_place` in dao_shadow.wesl, where the receivers' matrix (+0x80) is applied.
    fn map_place_body() -> &'static str {
        crate::render::shader_fn_body(include_str!("shaders/dao_shadow.wesl"), "map_place")
    }

    /// The body of `sun_shadow_taps` in dao_shadow.wesl, which reads the constants `StopPartition` (0x00452D40) loads.
    fn sun_shadow_taps_body() -> &'static str {
        crate::render::shader_fn_body(include_str!("shaders/dao_shadow.wesl"), "sun_shadow_taps")
    }

    /// `StopPartition` 0x00452D40 to 0x00452D56: with the maps off nothing is loaded for the receivers, which then read
    /// every place as lit (1).
    #[test]
    fn stop_partition_with_the_maps_off_leaves_every_place_lit() {
        let body = sun_shadow_taps_body();
        let guard = body
            .find("(lights.directional_lights[0].flags & 1u) == 0u")
            .expect("the maps' switch is read");
        let lit = body[guard..].find("return 1.0;").expect("lit when off");
        let near = body.find("near_shadow(").expect("the near map's read");
        assert!(guard + lit < near, "the switch is read before any map: {body}");
    }

    /// Each map is read at its own partition's receivers' matrix (+0x80).
    #[test]
    fn stop_partition_gives_each_map_its_partitions_matrix() {
        let body = sun_shadow_taps_body();
        for (case, read) in [
            // 0x00452D93 to 0x00452DA3: c12 to c15 are the near partition's receivers' matrix (+0x80), so the near map
            // is read at the near cascade's place, in the sun's first layer.
            (
                "the near map at cascade 0",
                "near_shadow(base, map_place(0u, world), single)",
            ),
            // 0x00452DE7 to 0x00452DF1: c16 to c19 are the far partition's receivers' matrix (+0x80), so the far map is
            // read at the far cascade's place, in the sun's second layer.
            (
                "the far map at cascade 1",
                "far_shadow(base + 1, map_place(1u, world), single)",
            ),
        ] {
            assert!(body.contains(read), "{case}: {body}");
        }
    }

    /// 0x00452DA5 to 0x00452DE2: c20 is the near partition's plane (+0x160, normal minus forward, BuildFrustum
    /// 0x00451DB0): the near reach less the view depth (view z is minus the depth), the near map read where it is
    /// positive and the far map where it is not.
    #[test]
    fn stop_partition_splits_the_maps_at_the_near_partitions_plane() {
        let body = sun_shadow_taps_body();
        assert!(body.contains("view.view_from_world[0].z"), "the view's z: {body}");
        let plane = body.find("let d = near_reach + view_z;").expect("the plane's value");
        let split = body.find("if (d > 0.0) {").expect("the near side where positive");
        let near = body.find("near_shadow(").expect("the near map's read");
        let far = body.find("far_shadow(").expect("the far map's read");
        assert!(plane < split && split < near && near < far, "{body}");
    }

    /// 0x00452DF3 to 0x00452DFF: c19.w is partition 0's far (+0xC4) less partition 1's (+0x794), and the far map fades
    /// by saturate((c19.w - d) / (0.25 c19.w)): with 10 and 30 m, whole to 25 m and gone at 30.
    #[test]
    fn stop_partition_fades_the_far_map_by_the_near_reach_less_the_far() {
        let body = sun_shadow_taps_body();
        assert!(body.contains("let reach = near_reach - far_reach;"), "c19.w: {body}");
        assert!(
            body.contains("let fade = saturate((reach - d) / (0.25 * reach));"),
            "the fade: {body}"
        );
        assert!(
            body.contains("return fade * (far_shadow(") && body.contains(") - 1.0) + 1.0;"),
            "the far map's shade scaled by the fade: {body}"
        );
        // The fade over the created reaches, at view depths 25 and 30 m.
        let fade = |depth: f32| {
            let reach = NEAR_REACH - FAR_REACH;
            let d = NEAR_REACH - depth;
            ((reach - d) / (0.25 * reach)).clamp(0.0, 1.0)
        };
        assert_eq!(fade(25.0), 1.0);
        assert_eq!(fade(30.0), 0.0);
    }

    /// 0x00452DF3: the reaches are the partitions' own far planes as `UpdateSplits` (0x00453740) left them: the
    /// cascades' far bounds, which `far_reach` widens with the camera's float.
    #[test]
    fn stop_partition_takes_the_reaches_from_the_partitions_far_planes() {
        let body = sun_shadow_taps_body();
        assert!(
            body.contains("let near_reach = (*sun).cascades[0].far_bound;"),
            "{body}"
        );
        assert!(body.contains("let far_reach = (*sun).cascades[1].far_bound;"), "{body}");
    }

    /// 0x00452423 to 0x0045244B: the receivers' matrix (+0x80) is the texture matrix times the map's matrix, x to
    /// 0.5x + 0.5 and y to -0.5y + 0.5 (0x00AE7104, 0x00AE7100, 0x00AE70F8): clip (-1, 1) reads the map's top left. The
    /// receivers project by the map's matrix (`clip_from_world`) and then take the texture matrix's rows.
    #[test]
    fn the_receivers_read_the_map_at_half_clip_flipped_in_y() {
        let body = map_place_body();
        assert!(
            body.contains("cascades[cascade].clip_from_world * world"),
            "the receivers project by the map's matrix: {body}"
        );
        assert!(
            body.contains("out.uv = clip.xy * vec2<f32>(0.5, -0.5) + 0.5;"),
            "x by 0.5 and y by -0.5, both offset by 0.5: {body}"
        );
    }

    /// 0x00452461 to 0x00452467: the texture matrix's third row is (0, 0, 1, 0) and its fourth (0, 0, 0, 1), so the
    /// depth a receiver compares is the map's own clip depth, not scaled or offset (1 less it only turns Bevy's reverse
    /// Z into the game's).
    #[test]
    fn the_receivers_depth_is_the_maps_own() {
        let body = map_place_body();
        assert!(
            body.contains("out.depth = saturate(1.0 - clip.z);"),
            "the depth is the clip depth as it is: {body}"
        );
    }

    /// 0x004523D5 to 0x004524B5: only the two products are written; the projection (+0x00) is the box's alone, whatever
    /// the sun's way, and the map's matrix is built from it.
    #[test]
    fn the_projection_is_left_as_the_fit_made_it() {
        let casters = caster_bounds(Vec3::new(-2.0, -3.0, -4.0), Vec3::new(3.0, 2.0, 5.0), true);
        let level = cascade_of(&[Vec3::X, Vec3::Y, Vec3::Z], Mat4::IDENTITY, &casters, 512.0);
        let tilted = cascade_of(&tilted_sun(), Mat4::IDENTITY, &casters, 512.0);
        assert_eq!(level.clip_from_cascade, tilted.clip_from_cascade);
        assert_ne!(level.clip_from_world, tilted.clip_from_world);
    }

    /// FitProjection (0x00453240) eases the bounds before it calls 0x004523B0: the map's matrix is over the eased
    /// bounds, so the eased least corner lands at clip (-1, -1), not this frame's.
    #[test]
    fn the_maps_matrix_is_over_the_eased_bounds() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let was = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 10.0), true);
        let now = caster_bounds(Vec3::new(-20.0, -20.0, 0.0), Vec3::new(10.0, 10.0, 10.0), true);
        let kept = fit_projection(Some(&was), now);
        let c = cascade_of(&axes, Mat4::IDENTITY, &kept, 512.0);
        let eased = -20.0 * paragon_core::rendering::shadow_partition::EASE;
        let at = c
            .clip_from_world
            .project_point3(Vec3::new(eased.floor(), eased.floor(), 5.0));
        assert!((at.truncate() - Vec2::new(-1.0, -1.0)).length() < 1e-5, "{at}");
        let fresh = c.clip_from_world.project_point3(Vec3::new(-20.0, -20.0, 5.0));
        assert!(
            fresh.x < -1.0 && fresh.y < -1.0,
            "this frame's corner is off the map: {fresh}"
        );
    }

    /// A box of whole metres, so that the caller's floor and ceil (0x00453240) leave it as it is.
    fn ortho_of(min: Vec3, max: Vec3) -> Mat4 {
        let casters = caster_bounds(min, max, true);
        cascade_of(&[Vec3::X, Vec3::Y, Vec3::Z], Mat4::IDENTITY, &casters, 512.0).clip_from_cascade
    }

    const BOX_MIN: Vec3 = Vec3::new(-3.0, 1.0, 2.0);
    const BOX_MAX: Vec3 = Vec3::new(5.0, 4.0, 7.0);

    /// `Matrix4x4f::OrthographicOffCenter` (0x004524D0): x scaled by 2/(right-left) and offset by
    /// -(left+right)/(right-left), so left goes to -1 and right to +1.
    #[test]
    fn the_orthographic_takes_left_to_minus_one_and_right_to_one() {
        let m = ortho_of(BOX_MIN, BOX_MAX);
        assert_eq!(m.x_axis.x, 2.0 / 8.0);
        assert_eq!(m.w_axis.x, -(-3.0 + 5.0) / 8.0);
        assert!((m.project_point3(Vec3::new(-3.0, 2.0, 3.0)).x + 1.0).abs() < 1e-6);
        assert!((m.project_point3(Vec3::new(5.0, 2.0, 3.0)).x - 1.0).abs() < 1e-6);
    }

    /// 0x004524D0: y by 2/(bottom-top) and -(top+bottom)/(bottom-top); FitProjection (0x00453240) gives top floor(min
    /// y) and bottom ceil(max y), so min y goes to -1 and max y to +1.
    #[test]
    fn the_orthographic_takes_the_boxs_min_y_to_minus_one_and_max_y_to_one() {
        let m = ortho_of(BOX_MIN, BOX_MAX);
        assert_eq!(m.y_axis.y, 2.0 / 3.0);
        assert_eq!(m.w_axis.y, -(1.0 + 4.0) / 3.0);
        assert!((m.project_point3(Vec3::new(0.0, 1.0, 3.0)).y + 1.0).abs() < 1e-6);
        assert!((m.project_point3(Vec3::new(0.0, 4.0, 3.0)).y - 1.0).abs() < 1e-6);
        // Floor and ceil of a box off the metres (0x00453240): y from 1 to 4 again.
        let off = ortho_of(Vec3::new(-2.5, 1.2, 2.0), Vec3::new(4.1, 3.4, 7.0));
        assert_eq!(off.y_axis.y, m.y_axis.y);
        assert_eq!(off.w_axis.y, m.w_axis.y);
        assert_eq!(off.x_axis.x, m.x_axis.x);
    }

    /// 0x004524D0: depth by 1/(zFar-zNear) and -zNear/(zFar-zNear), so near goes to 0 and far to 1, unrounded.
    #[test]
    fn the_orthographic_takes_near_to_zero_and_far_to_one() {
        let m = ortho_of(Vec3::new(-3.0, 1.0, 2.5), Vec3::new(5.0, 4.0, 7.5));
        assert_eq!(m.z_axis.z, 1.0 / 5.0);
        assert_eq!(m.w_axis.z, -2.5 / 5.0);
        assert!(m.project_point3(Vec3::new(0.0, 2.0, 2.5)).z.abs() < 1e-6);
        assert!((m.project_point3(Vec3::new(0.0, 2.0, 7.5)).z - 1.0).abs() < 1e-6);
    }

    /// 0x004524D0: the rest is the identity's (copied first, 0x004524D6), w kept at 1 (0x0045255A): no perspective.
    #[test]
    fn the_orthographic_is_the_identity_elsewhere() {
        let m = ortho_of(BOX_MIN, BOX_MAX);
        let d = [m.x_axis.x, m.y_axis.y, m.z_axis.z];
        let t = [m.w_axis.x, m.w_axis.y, m.w_axis.z];
        let expected = Mat4::from_cols(
            Vec4::new(d[0], 0.0, 0.0, 0.0),
            Vec4::new(0.0, d[1], 0.0, 0.0),
            Vec4::new(0.0, 0.0, d[2], 0.0),
            Vec4::new(t[0], t[1], t[2], 1.0),
        );
        assert_eq!(m, expected);
    }

    fn caster_bounds(min: Vec3, max: Vec3, cast: bool) -> CasterBounds {
        CasterBounds {
            min: min.core(),
            max: max.core(),
            cast,
        }
    }

    /// 0x00453367 and 0x0045335D: the depth is the bounds' own min z to max z, unrounded and with no least thickness,
    /// so an inverted z gives a negative depth scale.
    #[test]
    fn the_depth_is_the_bounds_own_even_inverted() {
        let thin = ortho_of(Vec3::new(0.0, 0.0, 2.0), Vec3::new(1.0, 1.0, 2.0001));
        assert!((thin.z_axis.z - 1.0 / (2.0001f32 - 2.0)).abs() < 1.0);
        let inverted = ortho_of(Vec3::new(0.0, 0.0, 3.0), Vec3::new(1.0, 1.0, 1.0));
        assert_eq!(inverted.z_axis.z, -0.5);
        assert_eq!(inverted.w_axis.z, 1.5);
    }

    /// 0x004533C3: with no caster the map's matrix maps nothing of the bounds into the map: it is empty.
    #[test]
    fn a_map_without_casters_holds_nothing_of_the_bounds() {
        let none = caster_bounds(Vec3::splat(-5.0), Vec3::splat(5.0), false);
        let c = cascade_of(&[Vec3::X, Vec3::Y, Vec3::Z], Mat4::IDENTITY, &none, 512.0);
        for p in [Vec3::ZERO, Vec3::splat(-5.0), Vec3::splat(5.0)] {
            let q = c.clip_from_world.project_point3(p);
            let inside = q.x.abs() <= 1.0 && q.y.abs() <= 1.0 && (0.0..=1.0).contains(&q.z);
            assert!(!inside, "{p} lands in the map at {q}");
        }
    }

    /// Fixture: the level at the world's origin, a view at the origin looking along +x (z up), a sun going straight
    /// down with the maps reaching 10 and 30 m, and one caster, a 1 m cube; `fit` alone runs. The view's key starts
    /// empty.
    fn sun_app(enabled: bool, caster: Vec3) -> (App, Entity, Entity, Entity) {
        let mut app = App::new();
        app.add_systems(Update, fit);
        app.insert_resource(DirectionalLightShadowMap { size: 512 });
        app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));
        let view = app
            .world_mut()
            .spawn((
                GlobalTransform::from(Transform::IDENTITY.looking_to(Vec3::X, Vec3::Z)),
                Projection::Perspective(PerspectiveProjection {
                    aspect_ratio: 1.0,
                    ..default()
                }),
            ))
            .id();
        let mut cascades = Cascades::default();
        cascades.cascades.insert(view, Vec::new());
        let sun = app
            .world_mut()
            .spawn((
                VanillaSun { going: Vec3::NEG_Z },
                DirectionalLight {
                    shadow_maps_enabled: enabled,
                    ..default()
                },
                CascadeShadowConfig {
                    bounds: vec![10.0, 30.0],
                    ..default()
                },
                cascades,
            ))
            .id();
        let mesh = app
            .world_mut()
            .spawn((
                CastsShadow,
                GlobalTransform::from_translation(caster),
                Aabb {
                    center: Vec3::ZERO.into(),
                    half_extents: Vec3::splat(0.5).into(),
                },
                InheritedVisibility::VISIBLE,
            ))
            .id();
        (app, view, sun, mesh)
    }

    fn maps_of(app: &App, sun: Entity, view: Entity) -> Vec<Mat4> {
        app.world().get::<Cascades>(sun).unwrap().cascades[&view]
            .iter()
            .map(|c| c.clip_from_world)
            .collect()
    }

    /// A caster across the 10 m cut: the near map clamps it to the near slice and the far map to the far, so the two
    /// maps' bounds differ.
    const ACROSS_THE_CUT: Vec3 = Vec3::new(9.5, 0.0, 0.0);
    /// The same caster 3 m to the side.
    const TO_THE_SIDE: Vec3 = Vec3::new(9.5, 3.0, 0.0);

    /// `StartPartition` (0x00453440 to 0x00453447): with the maps off no partition is started, so nothing is eased or
    /// kept; once on again, a map eases from the bounds it had before (FitProjection 0x00453240), not from where a
    /// caster went while the maps were off.
    #[test]
    fn with_the_maps_off_no_partition_is_started() {
        let (mut off, view, sun, _) = sun_app(false, ACROSS_THE_CUT);
        off.update();
        assert!(maps_of(&off, sun, view).is_empty(), "no map made while off");

        let (mut app, view, sun, mesh) = sun_app(true, ACROSS_THE_CUT);
        app.update();
        let first = maps_of(&app, sun, view);
        assert_eq!(first.len(), 2);
        app.world_mut()
            .get_mut::<DirectionalLight>(sun)
            .unwrap()
            .shadow_maps_enabled = false;
        *app.world_mut().get_mut::<GlobalTransform>(mesh).unwrap() = GlobalTransform::from_translation(TO_THE_SIDE);
        app.update();
        assert_eq!(
            maps_of(&app, sun, view),
            first,
            "the maps are left as they were while off"
        );
        app.world_mut()
            .get_mut::<DirectionalLight>(sun)
            .unwrap()
            .shadow_maps_enabled = true;
        app.update();
        let eased = maps_of(&app, sun, view);

        let (mut fresh, view, sun, _) = sun_app(true, TO_THE_SIDE);
        fresh.update();
        assert_ne!(
            eased[0],
            maps_of(&fresh, sun, view)[0],
            "the near map eases from its bounds before the maps went off"
        );
    }

    /// 0x00453473 to 0x00453484: each start fits its own partition, which eases from its own last bounds. A still
    /// caster leaves each map as its first frame made it, though the two maps' bounds differ.
    #[test]
    fn each_map_eases_from_its_own_last_bounds() {
        let (mut app, view, sun, _) = sun_app(true, ACROSS_THE_CUT);
        app.update();
        let first = maps_of(&app, sun, view);
        assert_eq!(first.len(), 2);
        assert_ne!(first[0], first[1], "the two maps' bounds differ");
        app.update();
        assert_eq!(maps_of(&app, sun, view), first);
    }

    /// `Partition::SetUmbraCameraParameters` (0x00451790): the light's camera sees a square image, the map's size (the
    /// descriptor's +4) a side both ways (pushed twice, 0x004517AB and 0x004517AC). So one texel is the same either
    /// way: the box's longer side over the map's size, whether the box is wide or tall, 512 at levels 1 and 2 and 1024
    /// at 3.
    #[test]
    fn the_light_cameras_image_is_square_at_the_maps_size() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let wide = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 2.0, 1.0), true);
        let tall = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 4.0, 1.0), true);
        for (level, side) in [(1, 512), (2, 512), (3, 1024)] {
            let mut maps = ShadowMaps::default();
            maps.set_graphics_detail_level(level);
            let size = maps.maps().expect("maps at a level above 0").size;
            assert_eq!(size, side, "level {level}");
            for casters in [&wide, &tall] {
                let c = cascade_of(&axes, Mat4::IDENTITY, casters, size as f32);
                assert_eq!(c.texel_size, 4.0 / side as f32, "level {level}");
            }
        }
    }
}
