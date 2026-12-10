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
use crate::render::enhancements::{GraphicsEnhancements, ShadowMode};
use crate::vector::ToGlam;
use bevy::asset::embedded_asset;
use bevy::light::{
    CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap, NotShadowCaster, SimulationLightSystems,
};
use bevy::prelude::*;
use bevy::shader::{ShaderDefVal, ShaderSettings};
use paragon_core::rendering::shadow_maps::{ShadowMaps, ShadowReach};
use paragon_core::rendering::shadow_partition::SIDE;

mod fitting;
#[cfg(test)]
mod tests;

use fitting::fit;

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
                sync_fadeout_casters
                    .after(classify)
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
/// Switch for the enhanced 16-tap Vogel-disk bilinear PCF shadow path.
const ENHANCED_SHADOWS: &str = "ENHANCED_SHADOWS";

fn shadow_defs(blur: bool, enhanced: bool) -> Vec<ShaderDefVal> {
    vec![
        ShaderDefVal::Bool(NEAR_BLUR.into(), blur),
        ShaderDefVal::Bool(ENHANCED_SHADOWS.into(), enhanced),
    ]
}

fn load_library(
    mut commands: Commands,
    assets: Res<AssetServer>,
    quality: Res<Quality>,
    enhancements: Option<Res<GraphicsEnhancements>>,
) {
    let maps = quality.0.maps();
    let enhanced = maps.is_some() && enhancements.as_ref().is_some_and(|e| e.shadows != ShadowMode::Vanilla);
    let blur = maps.is_some_and(|maps| maps.near_blurred) && !enhanced;
    commands.insert_resource(ShadowLibrary(
        assets
            .load_builder()
            .with_settings(move |settings: &mut ShaderSettings| {
                settings.shader_defs = shadow_defs(blur, enhanced);
            })
            .load("embedded://paragon_engine/render/shaders/dao_shadow.wesl"),
    ));
}

/// The sun's maps: the flag and level the options give (`paragon_core::rendering::shadow_maps`: `SetEnabled`
/// 0x00451800, set at the start and again where the options change, `CClientOptions::ApplyChangedOptions` 0x005E1370 in
/// ui/options_menu.rs); from them the maps' side and the near map's blur are core's `ShadowMaps::maps`.
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct Quality(pub ShadowMaps);

/// VideoOptions.GraphicsDetailLevel, clamped to 0 to 3 as the start-up's reader does before giving it (0x0040E4F0).
pub fn graphics_detail() -> i32 {
    graphics_detail_from(crate::ui::options::env_options_file().as_deref())
}

pub(crate) fn graphics_detail_from(options_file: Option<&std::path::Path>) -> i32 {
    paragon_core::rendering::shadow_maps::graphics_detail_of(&crate::ui::options::load_from(options_file))
}

fn read_quality(mut commands: Commands, settings: Option<Res<crate::settings::Settings>>) {
    let options = crate::ui::options::load_from(settings.as_ref().and_then(|s| s.options_file.as_deref()));
    let quality = Quality(ShadowMaps::at_start(&options));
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
#[component(storage = "SparseSet")]
pub struct CastsShadow;

/// A mesh already sorted (a dome or not).
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(crate) struct Sorted;

/// Marks a mesh currently carrying the `fadeoutobject` submission attribute (`0x10`, `AnimBase::ApplyModelOpacity`
/// 0x00A61280): `dadefaultsub.sub.xml` excludes `attribute fadeoutobject` from `Shadow0_*` and `Shadow1_*`.
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(crate) struct FadeoutObject;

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

/// The vanilla sun's way: the scene's light manager's shadow way (`GetShadowDirection` 0x00462290, prepared this frame
/// by render/lights.rs `prepare_lights`), in a room level, where it follows the focus room's dynamic shadow; a terrain
/// level's sun keeps the way it was spawned with, its sun's. The cascades' frame (`fit`) takes it.
fn steer_sun(
    lights: Option<Res<crate::world::level::lights::LevelLights>>,
    mut suns: Query<(&mut VanillaSun, &mut Transform, &mut GlobalTransform, Option<&ChildOf>)>,
    parents: Query<&GlobalTransform, Without<VanillaSun>>,
) {
    let Some(lights) = lights else { return };
    if crate::movement::ground::walk_scene().is_none_or(|g| g.chunked()) {
        return;
    }
    let going = lights.scene.manager.shadow_direction().glam();
    for (mut sun, mut transform, mut global, parent) in &mut suns {
        let parent_global = parent.and_then(|p| parents.get(p.parent()).ok());
        apply_sun_direction(&mut sun, &mut transform, &mut global, parent_global, going);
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
    meshes: Query<
        (Entity, Has<CastsShadow>, Has<NotShadowCaster>, Has<FadeoutObject>),
        (With<Mesh3d>, Without<Sorted>),
    >,
    parents: Query<&ChildOf>,
    domes: Query<(), With<crate::render::sky::SkyDome>>,
) {
    for (mesh, casts, has_not_caster, fadeout) in &meshes {
        let mut entity = commands.entity(mesh);
        if !casts || fadeout || parents.iter_ancestors(mesh).any(|a| domes.contains(a)) {
            entity.insert((Sorted, NotShadowCaster));
        } else {
            entity.insert(Sorted);
            if has_not_caster {
                entity.remove::<NotShadowCaster>();
            }
        }
    }
}

/// Syncs `NotShadowCaster` as `FadeoutObject` (`attribute fadeoutobject`, 0x10) is added or removed on shadow casters,
/// matching `dadefaultsub.sub.xml`'s `exclude attribute fadeoutobject` on `Shadow0_*` and `Shadow1_*`.
fn sync_fadeout_casters(
    mut commands: Commands,
    added: Query<(Entity, Has<NotShadowCaster>), (With<CastsShadow>, With<Sorted>, Added<FadeoutObject>)>,
    mut removed: RemovedComponents<FadeoutObject>,
    casters: Query<(Has<CastsShadow>, Has<Sorted>, Has<FadeoutObject>, Has<NotShadowCaster>)>,
    parents: Query<&ChildOf>,
    domes: Query<(), With<crate::render::sky::SkyDome>>,
) {
    for (mesh, has_not_caster) in &added {
        if !has_not_caster {
            commands.entity(mesh).try_insert(NotShadowCaster);
        }
    }
    for mesh in removed.read() {
        if let Ok((true, true, false, true)) = casters.get(mesh)
            && !parents.iter_ancestors(mesh).any(|a| domes.contains(a))
        {
            commands.entity(mesh).try_remove::<NotShadowCaster>();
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
    enhancements: Option<Res<GraphicsEnhancements>>,
    blend: Res<SplitBlend>,
    mut reach: ResMut<Reach>,
    mut far_writes_taken: Local<u32>,
    mut suns: Query<(&DirectionalLight, &mut CascadeShadowConfig), With<VanillaSun>>,
) {
    let shadow_mode = enhancements.as_ref().map_or(ShadowMode::Vanilla, |e| e.shadows);
    let reaches = quality.0.reaches();
    if *far_writes_taken != quality.0.far_writes() {
        *far_writes_taken = quality.0.far_writes();
        reach.0.set_detail_far(reaches.1);
    }
    let (level_near, _) = reaches;
    // `Update` (0x00453900): the maps off run no splits (core's `update_frame`).
    let Some(vanilla_far) = reach.0.update_frame(level_near, quality.0.enabled()) else {
        return;
    };
    let (near, far) = match shadow_mode.base_reaches() {
        Some((enh_near, enh_far)) if level_near > 0.0 => {
            paragon_core::rendering::shadow_maps::update_splits_widened(enh_near, enh_far.max(vanilla_far), blend.0)
        }
        _ => paragon_core::rendering::shadow_maps::update_splits_widened(level_near, vanilla_far, blend.0),
    };
    for (sun, mut cascades) in &mut suns {
        if sun.shadow_maps_enabled && level_near > 0.0 && cascades.bounds[..] != [near, far] {
            set_reaches(&mut cascades.bounds, near, far);
        }
    }
}

fn set_reaches(bounds: &mut Vec<f32>, near: f32, far: f32) {
    bounds.clear();
    bounds.extend([near, far]);
}

/// The maps are the options' size (or there are none).
fn apply(
    quality: Res<Quality>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    library: Res<ShadowLibrary>,
    mut shaders: ResMut<Assets<Shader>>,
    mut map: ResMut<DirectionalLightShadowMap>,
    mut suns: Query<(&mut DirectionalLight, &mut CascadeShadowConfig, Ref<VanillaSun>)>,
) {
    let maps = quality.0.maps();
    let shadow_mode = enhancements.as_ref().map_or(ShadowMode::Vanilla, |e| e.shadows);
    let settings_changed = quality.is_changed() || enhancements.as_ref().is_some_and(DetectChanges::is_changed);
    let reaches = if maps.is_some() {
        shadow_mode.base_reaches().unwrap_or_else(|| quality.0.reaches())
    } else {
        quality.0.reaches()
    };
    for (mut sun, mut cascades, vanilla) in &mut suns {
        if vanilla.is_added() || settings_changed {
            if sun.shadow_maps_enabled != maps.is_some() {
                sun.shadow_maps_enabled = maps.is_some();
            }
            // A level changed while the game runs gives the reaches by the level (`SetDetailLevel` 0x004556E0, tables
            // near 0/5/7/10, far 0/15/20/30, written at 0x00455728); level 0 has no maps.
            let (near, far) = reaches;
            if maps.is_some() && near > 0.0 && cascades.bounds[..] != [near, far] {
                set_reaches(&mut cascades.bounds, near, far);
            }
        }
    }
    if settings_changed {
        let enhanced = maps.is_some() && shadow_mode != ShadowMode::Vanilla;
        let blur = maps.is_some_and(|m| m.near_blurred) && !enhanced;
        let expected_defs = shadow_defs(blur, enhanced);
        if shaders
            .get(&library.0)
            .is_some_and(|shader| shader.shader_defs != expected_defs)
            && let Some(mut shader) = shaders.get_mut(&library.0)
        {
            shader.shader_defs = expected_defs;
        }
        // 512 is the side with no maps (0x00455580), as the level 1 and 2 give.
        let size = maps.map_or(SIDE, |m| shadow_mode.map_size().unwrap_or(m.size));
        if map.size != size {
            map.size = size;
        }
    }
}
