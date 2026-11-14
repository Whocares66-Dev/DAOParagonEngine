//! The sun's shadows on the vanilla path (#81), as the engine makes them. Read in DAOrigins.exe
//! (GOG; Renderer::ShadowMaps and the functions about it, 0x00451790 to 0x00455800) and in the
//! listings DAOElgaraShaders keeps (build/scratch/materials/listings):
//!
//! - The frame's order is `ShadowMaps::Update` 0x00453900 (the sun's way, `UpdateSplits`, `ResetMatrices`, the blur width reset to 0.35),
//!   then per map `StartPartition` 0x00453440 (the eased fit), `Partition::BeginFrame` 0x00453710 and `ComputeLightSpaceBounds`
//!   0x004534A0 (the slice's box in the sun's frame, which the caster box is clamped to), each below.
//! - Two maps of the sun, `kShadowMaps_SetPartitions` (0x00455580 asks Renderer::ShadowMaps::
//!   SetPartitions, 0x00455420): a near one for the view from the camera's near plane to 10 m and
//!   a far one from 10 m to 30 m (sqrt of the 900 at 0x00BF20B4), 512 a side at graphics detail 1
//!   and 2 and 1024 at 3, none at 0 (0x00BF20E0, set from VideoOptions.GraphicsDetailLevel by
//!   SetGraphicsDetailLevel 0x00458EB0 through SetDetailLevel 0x004556E0). The options' detail is
//!   given at start-up (0x0040E5F9, in 0x0040E4F0) before the renderer starts (the same function's
//!   call of IGraphicsInternal slot 1, StartRenderer 0x00529C70, which makes the maps: Create at
//!   0x00529DD1), so SetDetailLevel only stores it (0x004557A0) and Create takes its size from it and
//!   always the reaches 10 and 30 (0x004555E6). Only a detail changed while the game runs gives the
//!   reaches 5 and 15, 7 and 20, 10 and 30 for 1 to 3 (0x004556E0); Paragon's `apply` follows them
//!   (core's `ShadowMaps::reaches`). UpdateSplits (0x00453740) widens the reaches (n' = n + d, f' = f + d, d = a*(20-n))
//!   only when the camera's float +0x138 `a` is above 0.4; that float is 0 from the camera's constructor (0x00465E71) and its
//!   writer, SetFloat138 (0x00465690), is the camera's slot 0x24, which `CClientExoApp::FrameUpdate` (0x005D7560) calls each
//!   frame through the scene camera's own slot 0x24 (0x005377D0): 0 in a cutscene or a conversation, 1 less the explore
//!   camera's eased zoom while it orbits. So the reaches stay 10 and 30 in the close view and go out once the eased zoom
//!   (0 tactical to 1 close) is under 0.6, to 20 and 40 in the tactical view (`far_reach`).
//! - Who casts is each mesh's own flag (#425): `MarkNodeInPartition` 0x00454D70 takes a node with a sphere, no flag 0x400
//!   and its casts-shadow slot true (+0x20; for a mesh 0x0055B450, the model's MMHMeshCastRuntimeShadow read by
//!   `ReadMeshBlueprint` 0x00594F5A, DAOLib #322), drawn by pssmmesh.vsh and pssmskinmesh.vsh. A figure's meshes
//!   set it (hm_arm_medd's ArmorM1); a placeable's that sets it casts too, a room's or a level model's never (`casts_into_sun_maps`); the pssmtree* shaders
//!   exist and never draw, and a building's shadow is the lightmaps' alpha. The
//!   level's shaders read them (static1 and its variants, prop1, terrain1 to 3, spt_branch and
//!   spt_fronds: dao_shadow.wesl), the figures' own do not.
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
//! Stand-ins: the maps are Bevy's cascades of a shadow-only sun, their matrices replaced by the
//! engine's fit; which objects the light's camera reports is Umbra's (occlusion and cells included,
//! 0x00452E90) and is here every caster whose sphere meets the camera's box (own design, standing in for Umbra, whose query is
//! closed: the box is the one `SetUpLightCamera` 0x00452F90 builds, the spheres are those of the objects the exe marks with `MarkObjectInPartition`
//! 0x00454BD0, one a creature and one a mesh for any other model); a figure's
//! sphere is the sphere about its meshes' bounds (figure_light.rs takes them; the engine asks the
//! object, vfunction 0x88, not read); an invisible caster (flag 0x10000, drawn into the map and not the main
//! pass: ADNodeInvisibleShadowCasterAffinity::Matches 0x0046E750) is only a node the main camera does not see
//! (MarkNodeInPartition 0x00454E75 sets it when the camera's visibility bit 0x20 is clear), which Bevy's shadow pass already draws
//! from outside the main view. What a script or the engine hides has node flags 0x100 or 0x200, which make the node
//! invisible to Umbra (SyncUmbraProperties 0x0053AD40), so the sun's camera never reports it and it casts nothing, here as
//! there. Nothing keeps a hidden node a caster. Bevy's shadow pass culls back
//! faces, the game's front (CULL_CW). PARAGON_NO_SUN_SHADOWS leaves them out.

use crate::camera::projection::SplitBlend;
use crate::vector::ToCore;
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
use paragon_core::shadow_maps::{ShadowMaps, ShadowReach};

/// The vanilla path's near and far maps reach, in metres (kShadowMaps_SetPartitions, 0x004555E6),
/// at every detail the game starts with.
const NEAR_REACH: f32 = paragon_core::shadow_maps::CREATED_REACHES.0;
const FAR_REACH: f32 = paragon_core::shadow_maps::CREATED_REACHES.1;
/// The most a sun's way is from straight up before it is held there (0x00BF2090), in radians.
const STEEPEST: f32 = 0.6;
/// The slice's depth in the sun's frame that a caster may pass it by on the light's side (0x00453DD5).
const NEAR_MARGIN: f32 = 3.0;
/// The least thickness of the caster box in x and y (the literal 1.0 at the end of `AddSphere`, 0x00452570, from 0x00452824), in metres.
const LEAST_THICKNESS: f32 = 1.0;
/// The share of the way a map's bounds move to the frame's each frame (0x00BF2088).
const EASE: f32 = 0.35;

pub struct SunShadowPlugin;

impl Plugin for SunShadowPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_shadow.wesl");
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
            .init_resource::<LightManager>()
            .add_systems(
                PostUpdate,
                steer_sun.before(SimulationLightSystems::UpdateDirectionalLightCascades),
            );
    }
}

/// The level's shaders' shadow module (dao_shadow.wesl), held so their imports resolve, and given its blur switch again where
/// the level changes.
#[derive(Resource)]
struct ShadowLibrary(Handle<Shader>);

/// The shadow module's switch for the near map's blur (BlurPartition 0x004518E0). A module's own
/// shader defs are given to every shader that imports it, so the level's materials all see it.
const NEAR_BLUR: &str = "SHADOW_NEAR_BLUR";

fn load_library(mut commands: Commands, assets: Res<AssetServer>, quality: Res<Quality>) {
    let blur = quality.maps().is_some_and(|maps| maps.near_blurred);
    commands.insert_resource(ShadowLibrary(
        assets
            .load_builder()
            .with_settings(move |settings: &mut ShaderSettings| {
                settings.shader_defs = vec![ShaderDefVal::Bool(NEAR_BLUR.into(), blur)];
            })
            .load("embedded://paragon/render/shaders/dao_shadow.wesl"),
    ));
}

/// The sun's maps: the flag and level the options give (`paragon_core::shadow_maps`: `SetEnabled` 0x00451800, set at the start and
/// again where the options change, `CClientOptions::ApplyChangedOptions` 0x005E1370 in ui/options_menu.rs), and from them the maps'
/// side, level 1 and 2 giving 512 and 3 giving 1024, the reaches 10 and 30 m at each, none at level 0. The near map is blurred at
/// 2 and 3 (0x004518E0).
#[derive(Resource, Clone, Copy, PartialEq, Eq)]
pub struct Quality(pub ShadowMaps);

#[derive(Clone, Copy, Debug)]
struct Maps {
    size: usize,
    near_blurred: bool,
}

impl Quality {
    fn maps(&self) -> Option<Maps> {
        match self.0.detail() {
            _ if !self.0.enabled() => None,
            0 => None,
            detail => Some(Maps {
                // The sides by the level (0x00455580, the level stored first by 0x004556E0).
                size: if detail == 3 { 1024 } else { 512 },
                // The near map's blur (0x004518E0).
                near_blurred: detail >= 2,
            }),
        }
    }
}

/// VideoOptions.GraphicsDetailLevel, clamped to 0 to 3 as the start-up's reader does before giving it (0x0040E4F0).
pub fn graphics_detail() -> i32 {
    detail_of(&crate::ui::options::load())
}

pub fn detail_of(options: &crate::ui::options::Options) -> i32 {
    paragon_core::shadow_maps::graphics_detail_of(options)
}

fn read_quality(mut commands: Commands) {
    let quality = Quality(ShadowMaps::at_start(&crate::ui::options::load()));
    info!("sun's shadow maps on the vanilla path: {:?}", quality.maps());
    commands.insert_resource(quality);
}

/// The sun of the vanilla path: a light that gives no light, there for its shadow maps, which the
/// level's shaders read. `going` is the way its light travels, in the game's axes.
#[derive(Component)]
pub struct VanillaSun {
    going: Vec3,
}

/// Where a mesh comes from, for whether it can reach the sun's maps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CasterSource {
    /// A room's own model or a model placed in a room (the level's geometry, its ground included).
    Level,
    /// An object's model: a creature, the hero, a placeable.
    Model,
}

/// Whether a mesh is drawn into the sun's maps. The sun's light camera reports the objects it sees and the exe marks a node only
/// when its instance's object carries one of two flags, and then only if the mesh's own casts-shadow slot is true (the
/// module's note on who casts). The level's geometry is no such object: its shadows are its lightmaps (DAOElgaraShaders:
/// drawing the level by the sun's matrix wrote 1375 of 262144 samples; Terrain1, Terrain3, Static2 and the props have no
/// shadow variant). Drawn in, the ground shaded itself by its own unbiased depth and flickered (#452).
/// The rule leaves out only the level's own geometry (the measured case); every object's own model keeps its flag.
pub fn casts_into_sun_maps(source: CasterSource, mesh_flag: bool) -> bool {
    mesh_flag && source == CasterSource::Model
}

/// A mesh whose model node casts into the sun's maps (MMHMeshCastRuntimeShadow, the node's casts-shadow slot
/// 0x0055B450): on the vanilla path these cast and no other mesh does. Inserted where a model's mesh is spawned.
#[derive(Component)]
pub struct CastsShadow;

/// A mesh already sorted (a dome or not).
#[derive(Component)]
struct Sorted;

/// A mesh of the sky dome, which casts none (it is about the eye, and would shade the world).
#[derive(Component)]
struct Dome;

/// The scene's light manager's shadow direction (`LightManagerDefault` +0xC0, light.rs in the core), steered each frame
/// by [`steer_sun`] as `PrepareFrame` (0x00462360) does.
#[derive(Resource, Default)]
pub struct LightManager(paragon_core::light::ShadowDirection);

/// Each room's dynamic shadow (EnvRoomDynShadowEnabled, DynamicShadowVectorGame), read from its `.rml`: the focus room's
/// is what a room level's shadows follow.
pub fn dyn_shadow_of(rml: &[u8]) -> Option<paragon_core::light::DynShadow> {
    let gff = daolib_sys::Gff4::parse(rml).ok()?;
    let enabled = gff.int(&[], 3055)? != 0;
    let v = gff.floats(&[], 3107);
    Some(paragon_core::light::DynShadow {
        enabled,
        vector: [*v.first()?, *v.get(1)?, *v.get(2)?, v.get(3).copied().unwrap_or(0.0)],
    })
}

/// `LightManagerDefault::PrepareFrame` (0x00462360) for the vanilla sun: the scene's focus is the room of the controlled
/// creature (`CCArea::SetFocusObject`, from `CCCreature::SetLocation`), its position the scene's player position
/// (`CCCreature::OnPositionChanged` -> `SetPlayerPosition` 0x005387B0); a room level's way comes from that room's dynamic
/// shadow, a terrain level's is its sun's (set at the spawn). The sun's light, and the cascades' frame (`fit`), take it.
fn steer_sun(
    lights: Option<Res<crate::world::level::LevelLights>>,
    script: Option<Res<crate::scripting::ScriptWorld>>,
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    creatures: Query<(&Transform, &crate::scripting::ScriptObject)>,
    mut manager: ResMut<LightManager>,
    mut suns: Query<(&mut VanillaSun, &mut Transform), Without<crate::scripting::ScriptObject>>,
) {
    let (Some(lights), Some(script), Some(ground)) = (lights, script, crate::movement::ground::current()) else {
        return;
    };
    if ground.chunked() {
        return;
    }
    let controlled = paragon_core::controlled(&script.0);
    let Some((at, _)) = creatures.iter().find(|(_, o)| o.0 == controlled) else {
        return;
    };
    let at = at.translation;
    manager.0.set_player_position([at.x, at.y, at.z, 1.0]);
    let camera = cutscenes
        .as_ref()
        .and_then(|c| c.playing.as_ref())
        .and_then(|p| p.camera)
        .map(|(eye, _, _)| eye);
    let focus = ground
        .room_at(focus_place(at, camera).to_array())
        .and_then(|room| lights.shadow_rooms.get(&room).copied());
    manager
        .0
        .prepare_frame(paragon_core::light::SceneLayout::Rooms { focus });
    let [x, y, z, _] = manager.0.get_shadow_direction();
    let going = Vec3::new(x, y, z);
    for (mut sun, mut transform) in &mut suns {
        if sun.going != going {
            sun.going = going;
            *transform = Transform::default().looking_to(going.normalize_or(Vec3::NEG_Z), Vec3::Z);
        }
    }
}

/// The place whose room is the scene's focus: the controlled creature's, and while a cut runs the camera rig's
/// (`GameModeCutscene::Update` 0x00692C60 compares the scene's focus with `CCArea::RoomAt` of the rig's place, rig +0x70, at
/// 0x00692CCD and sets it where they differ, every update the cut is running).
fn focus_place(creature: Vec3, cutscene_camera: Option<Vec3>) -> Vec3 {
    cutscene_camera.unwrap_or(creature)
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

/// Sorts each new mesh: the sky dome's meshes cast none.
fn classify(
    mut commands: Commands,
    meshes: Query<Entity, (With<Mesh3d>, Without<Sorted>)>,
    parents: Query<&ChildOf>,
    domes: Query<(), With<crate::render::sky::SkyDome>>,
) {
    for mesh in &meshes {
        if parents.iter_ancestors(mesh).any(|a| domes.contains(a)) {
            commands.entity(mesh).insert((Sorted, Dome, NotShadowCaster));
        } else {
            commands.entity(mesh).insert(Sorted);
        }
    }
}

/// The far map's reach as the exe's globals hold it: the override a playing cut's shadow range puts there (0x007E21A0) and the far
/// reach squared `UpdateSplits` reads (0x00453761), core's [`ShadowReach`].
#[derive(Resource, Default)]
pub struct Reach(pub ShadowReach);

/// One `ShadowMaps::Update` (0x00453900) of the far reach: `UpdateSplits` (0x00453740) gives the far map its far from the far
/// reach squared, then `ResetMatrices` (0x00452CB0) lets a cut's range override it. A level changed while the game runs stores its
/// far first (`SetDetailLevel` 0x004556E0). The far is held to the camera's far in `fit`, where the maps are set to the figures.
/// Both reaches move out by the camera's float +0x138 ([`SplitBlend`], which `CClientExoApp::FrameUpdate` 0x005D7560 has set
/// for the frame before the scene is drawn) where it is above 0.4 (0x00453778 on: core's `update_splits_widened`).
fn far_reach(
    quality: Res<Quality>,
    blend: Res<SplitBlend>,
    mut reach: ResMut<Reach>,
    mut level_reaches: Local<Option<(f32, f32)>>,
    mut suns: Query<(&DirectionalLight, &mut CascadeShadowConfig), With<VanillaSun>>,
) {
    let reaches = quality.0.reaches();
    if *level_reaches.get_or_insert(paragon_core::shadow_maps::CREATED_REACHES) != reaches {
        *level_reaches = Some(reaches);
        reach.0.set_detail_far(reaches.1);
    }
    let (level_near, _) = reaches;
    let (near, far) = paragon_core::shadow_maps::update_splits_widened(level_near, reach.0.update(level_near), blend.0);
    for (sun, mut cascades) in &mut suns {
        if sun.shadow_maps_enabled && level_near > 0.0 && cascades.bounds[..] != [near, far] {
            cascades.bounds = vec![near, far];
        }
    }
}

/// Only a mesh with [`CastsShadow`] casts, and the maps are the options' size (or there are none).
fn apply(
    mut commands: Commands,
    quality: Res<Quality>,
    library: Res<ShadowLibrary>,
    mut shaders: ResMut<Assets<Shader>>,
    mut map: ResMut<DirectionalLightShadowMap>,
    mut suns: Query<(&mut DirectionalLight, &mut CascadeShadowConfig, Ref<VanillaSun>)>,
    added: Query<(Entity, Has<CastsShadow>), (Added<Sorted>, Without<Dome>)>,
) {
    let maps = quality.maps();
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
        map.size = maps.map_or(512, |m| m.size);
    }
    for (entity, casts) in &added {
        if casts {
            commands.entity(entity).remove::<NotShadowCaster>();
        } else {
            commands.entity(entity).insert(NotShadowCaster);
        }
    }
}

/// A map's bounds in the sun's frame as last kept (the partition's +0x640 and +0x650), and whether
/// any figure was in them (+0x678).
#[derive(Clone, Copy)]
struct CasterBounds {
    min: Vec3,
    max: Vec3,
    cast: bool,
}

/// `Renderer::ShadowMaps::Partition::FitProjection` (0x00453240), its bounds: when the last frame had casters (+0x678),
/// min and max move from the last frame's `EASE` of the way to this frame's (0x00453266 to 0x004532F5); else they are
/// this frame's as they are. What it returns is kept as the next frame's last (0x640 to 0x66C), its `cast` this frame's
/// (HasCasters 0x004517D0, at 0x0045342B); `cascade_of` makes the map's projection over it.
fn fit_projection(last: Option<&CasterBounds>, now: CasterBounds) -> CasterBounds {
    match last {
        Some(was) if was.cast => CasterBounds {
            min: was.min + EASE * (now.min - was.min),
            max: was.max + EASE * (now.max - was.max),
            cast: now.cast,
        },
        _ => now,
    }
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

/// A box in the sun's frame: the slice's hull, or the casters' box being built.
#[derive(Clone, Copy)]
struct Bounds {
    min: Vec3,
    max: Vec3,
}

impl Bounds {
    fn of(points: &[Vec3]) -> Self {
        points.iter().fold(
            Bounds {
                min: Vec3::splat(f32::MAX),
                max: Vec3::splat(f32::MIN),
            },
            |b, &p| Bounds {
                min: b.min.min(p),
                max: b.max.max(p),
            },
        )
    }
}

/// `Renderer::ShadowMaps::Partition::ComputeLightSpaceBounds` (0x004534A0): the slice's hull, the box of its eight
/// corners (level frame) taken through the sun's frame `axes` (the light's view rows at 0x00C1E830, 0x00453509): x and y
/// their least and greatest, z their range toward the sun. The exe stores z's greatest with the mins (+0x288) and its
/// least with the maxes (+0x298), and AddSphere (0x00452570) reads it so; here min and max are true.
fn compute_light_space_bounds(axes: &[Vec3; 3], corners: &[Vec3; 8]) -> Bounds {
    let [across, up, toward_sun] = axes;
    Bounds::of(&corners.map(|p| Vec3::new(across.dot(p), up.dot(p), toward_sun.dot(p))))
}

/// The casters' box before any sphere (`BuildLightSpaceHull` 0x00453680: inverted extremes of 1e33).
const EMPTY: Bounds = Bounds {
    min: Vec3::splat(1.0e33),
    max: Vec3::splat(-1.0e33),
};

/// `Partition::AddSphere` (0x00452570): a sphere (centre, radius, in the sun's frame) into the casters'
/// box, x and y held in the slice's `hull`, z's light side (the sun's, +z here) allowed `margin` past
/// it, the far side held in it, then x and y at least `LEAST_THICKNESS` thick, grown on the min side.
fn add_sphere(casters: &mut Bounds, hull: &Bounds, margin: f32, c: Vec3, r: f32) {
    casters.min.x = hull.min.x.max(casters.min.x.min(c.x - r));
    casters.max.x = hull.max.x.min(casters.max.x.max(c.x + r));
    casters.min.y = hull.min.y.max(casters.min.y.min(c.y - r));
    casters.max.y = hull.max.y.min(casters.max.y.max(c.y + r));
    casters.max.z = (hull.max.z + margin).min(casters.max.z.max(c.z + r));
    casters.min.z = hull.min.z.max(casters.min.z.min(c.z - r));
    // The end of AddSphere (0x00452570, from 0x00452824): in x and y, min = min(min, max - 1), then max = max(max, min + 1),
    // so a thin box (or an inverted one, a sphere outside the hull) grows on its min side only. z's two lines of the same
    // shape leave it as it is (max(z, z + 1) written with its arguments crossed).
    for axis in 0..2 {
        casters.min[axis] = casters.min[axis].min(casters.max[axis] - LEAST_THICKNESS);
        casters.max[axis] = casters.max[axis].max(casters.min[axis] + LEAST_THICKNESS);
    }
}

/// The cascade of a map over `casters` in the sun's frame `axes` (the game's axes), for Bevy: its
/// depth 1 at the sun's side (reverse Z), so the game's depth is 1 less it.
fn cascade_of(axes: &[Vec3; 3], world_from_level: Mat4, casters: &CasterBounds, texels: f32) -> Cascade {
    let level_from_light = Mat4::from_cols(axes[0].extend(0.0), axes[1].extend(0.0), axes[2].extend(0.0), Vec4::W);
    let world_from_cascade = world_from_level * level_from_light;
    // A map with no figure in it: one far below the world, which draws nothing and shades nothing.
    let (min, max) = if casters.cast {
        (casters.min, casters.max)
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
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let world_from_level = root.to_matrix();
    let level_from_world = root.affine().inverse();
    // One sphere an object (MarkObjectInPartition 0x00454BD0): about its meshes' own spheres.
    let mut parts: HashMap<Entity, Vec<(Vec3, f32)>> = HashMap::new();
    for (mesh, global, aabb, shown) in &casters {
        if shown.get() {
            let centre = global.transform_point(Vec3::from(aabb.center));
            let radius = Vec3::from(aabb.half_extents).length() * global.scale().max_element();
            // The object is the creature or the hero above the mesh (or the mesh itself).
            let object = if objects.contains(mesh) {
                mesh
            } else {
                parents
                    .iter_ancestors(mesh)
                    .find(|&a| objects.contains(a))
                    .unwrap_or(mesh)
            };
            parts
                .entry(object)
                .or_default()
                .push((level_from_world.transform_point3(centre), radius));
        }
    }
    let spheres: Vec<(Vec3, f32)> = parts
        .values()
        .map(|parts| {
            let centres: Vec<Vec3> = parts.iter().map(|p| p.0).collect();
            let boxed = Bounds::of(&centres);
            let centre = 0.5 * (boxed.min + boxed.max);
            (
                centre,
                parts.iter().map(|&(c, r)| c.distance(centre) + r).fold(0.0, f32::max),
            )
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
            let mut map_cascades = Vec::with_capacity(slices.len());
            for (index, (near, far)) in slices.into_iter().enumerate() {
                let corners = projection
                    .get_frustum_corners(-near, -far)
                    .map(|c| level_from_world.transform_point3(eye.transform_point(Vec3::from(c))));
                // The slice's hull in the sun's frame (`ComputeLightSpaceBounds` 0x004534A0: the box of the slice's eight corners
                // through the light's view), and the light camera about its centre (0x00452F90).
                let to_sun = |p: Vec3| Vec3::new(axes[0].dot(p), axes[1].dot(p), axes[2].dot(p));
                let hull = compute_light_space_bounds(&axes, &corners);
                let margin = ((hull.max.z - hull.min.z) * NEAR_MARGIN).abs();
                let forward = level_from_world.transform_vector3(Vec3::from(eye.forward()));
                let eye_at = level_from_world.transform_point3(eye.translation());
                // The slice's centre (`BuildFrustum` 0x004522CB: the near plus half (the double at 0x00AE70F8) of the way to the far, along the view).
                let middle_level = eye_at + forward * (near + 0.5 * (far - near));
                // The slice's light camera (`SetUpLightCamera` 0x00452F90, core's `light_camera`), its axes the exe's: not the
                // sun frame's.
                let [.., toward_sun] = axes;
                let [_, _, _, _, far_corner, ..] = corners;
                let camera = paragon_core::light_camera::set_up_light_camera(
                    (-toward_sun).core(),
                    middle_level.core(),
                    far_corner.core(),
                );
                let mut box_ = EMPTY;
                let mut cast = false;
                for &(centre, radius) in &spheres {
                    let at = to_sun(centre);
                    if !camera.meets_sphere(centre.core(), radius) {
                        continue;
                    }
                    add_sphere(&mut box_, &hull, margin, at, radius);
                    cast = true;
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

    /// Fixture: the controlled creature's place.
    const CREATURE_PLACE: Vec3 = Vec3::new(1.0, 2.0, 3.0);
    /// Fixture: the cut's camera.
    const CAMERA_EYE: Vec3 = Vec3::new(40.0, 50.0, 60.0);

    /// `UpdateSplits` (0x00453740) reads the camera's float +0x138 (its slot 0x98, at 0x00453751) that `FrameUpdate`
    /// (0x005D7560) set this frame: at the camera's 0 the sun's maps reach 10 and 30 m, at 1 (the tactical view) 20 and 40,
    /// and back at 0 (a cutscene, a conversation) 10 and 30 again.
    #[test]
    fn the_suns_maps_reach_further_by_the_cameras_float() {
        let mut app = App::new();
        app.insert_resource(Quality(ShadowMaps::at_start(&Default::default())))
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

    /// `GameModeCutscene::Update` (0x00692C60, 0x00692CCD): a running cut's focus room is the camera rig's place's, not the
    /// controlled creature's.
    #[test]
    fn the_focus_follows_the_cuts_camera_rig() {
        let (creature, eye) = (CREATURE_PLACE, CAMERA_EYE);
        assert_eq!(focus_place(creature, None), creature);
        assert_eq!(focus_place(creature, Some(eye)), eye);
    }

    #[test]
    fn the_levels_geometry_never_casts_into_the_sun_maps() {
        assert!(!casts_into_sun_maps(CasterSource::Level, true));
        assert!(!casts_into_sun_maps(CasterSource::Level, false));
    }

    /// A model's mesh casts exactly when its own casts-shadow slot is set (`GetByte_0x48` 0x0055B450, the node's +0x48,
    /// MMHMeshCastRuntimeShadow): the flag decides, and nothing else changes it.
    #[test]
    fn a_models_mesh_casts_exactly_when_its_casts_shadow_slot_is_set() {
        assert!(casts_into_sun_maps(CasterSource::Model, true));
        assert!(!casts_into_sun_maps(CasterSource::Model, false));
    }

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
    fn a_sphere_is_held_in_the_slice_but_for_the_light_side_of_z() {
        let hull = Bounds {
            min: Vec3::new(-5.0, -5.0, 0.0),
            max: Vec3::new(5.0, 5.0, 2.0),
        };
        let margin = 6.0;
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(4.0, 0.0, 30.0), 3.0);
        // x never leaves the hull; z's sun side passes it by 3 depths.
        assert_eq!((box_.min.x, box_.max.x, box_.max.z), (1.0, 5.0, 8.0));
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(1.0, 1.0, -9.0), 1.0);
        assert_eq!(box_.min.z, 0.0, "the far side is held in the hull");
        assert!((box_.max.x - box_.min.x - 2.0).abs() < 1e-6);
    }

    #[test]
    fn a_thin_box_grows_to_a_metre_on_its_min_side() {
        let hull = Bounds {
            min: Vec3::splat(-9.0),
            max: Vec3::splat(9.0),
        };
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, 0.0, Vec3::ZERO, 0.1);
        assert!((box_.max.x - box_.min.x - 1.0).abs() < 1e-6);
        assert!((box_.max.y - box_.min.y - 1.0).abs() < 1e-6);
        // 0x00452570's tail: max stays the sphere's far side (0.1), min goes to max - 1.
        assert!((box_.max.x - 0.1).abs() < 1e-6 && (box_.min.x + 0.9).abs() < 1e-6);
    }

    #[test]
    fn the_cascade_spans_whole_metres_with_the_sun_side_at_one() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let casters = CasterBounds {
            min: Vec3::new(0.2, -1.4, 2.0),
            max: Vec3::new(1.5, 0.1, 4.0),
            cast: true,
        };
        let c = cascade_of(&axes, Mat4::IDENTITY, &casters, 1024.0);
        let at = |p: Vec3| c.clip_from_world.project_point3(p);
        assert!((at(Vec3::new(0.0, -2.0, 4.0)) - Vec3::new(-1.0, -1.0, 1.0)).length() < 1e-5);
        assert!((at(Vec3::new(2.0, 1.0, 2.0)) - Vec3::new(1.0, 1.0, 0.0)).length() < 1e-5);
    }

    /// A box of whole metres, so that the caller's floor and ceil (0x00453240) leave it as it is.
    fn ortho_of(min: Vec3, max: Vec3) -> Mat4 {
        let casters = CasterBounds { min, max, cast: true };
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

    /// 0x004524D0: y by 2/(bottom-top) and -(top+bottom)/(bottom-top); FitProjection (0x00453240) gives top floor(min y)
    /// and bottom ceil(max y), so min y goes to -1 and max y to +1.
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
        CasterBounds { min, max, cast }
    }

    /// `FitProjection` (0x00453240, 0x00453266 to 0x004532F5): after a frame with casters, each of min and max x, y, z is the
    /// last's plus 0.35 (0x00BF2088) of the way to this frame's.
    #[test]
    fn the_bounds_ease_from_the_last_frames_with_casters() {
        let was = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 10.0), true);
        let now = caster_bounds(Vec3::new(10.0, -10.0, 20.0), Vec3::new(30.0, 0.0, 10.0), true);
        let got = fit_projection(Some(&was), now);
        assert_eq!(got.min, was.min + EASE * (now.min - was.min));
        assert_eq!(got.max, was.max + EASE * (now.max - was.max));
        assert!((got.min - Vec3::new(3.5, -3.5, 7.0)).length() < 1e-5);
        assert!((got.max - Vec3::new(17.0, 6.5, 10.0)).length() < 1e-5);
        assert!(got.cast);
    }

    /// 0x00453260: after a frame without casters, or with no last frame, the bounds are this frame's as they are.
    #[test]
    fn the_bounds_are_the_frames_own_after_a_frame_without_casters() {
        let was = caster_bounds(Vec3::ZERO, Vec3::splat(10.0), false);
        let now = caster_bounds(Vec3::new(10.0, -10.0, 20.0), Vec3::new(30.0, 0.0, 21.0), true);
        for last in [Some(&was), None] {
            let got = fit_projection(last, now);
            assert_eq!((got.min, got.max, got.cast), (now.min, now.max, true));
        }
    }

    /// 0x00453367 and 0x0045335D: the depth is the bounds' own min z to max z, unrounded and with no least thickness, so an
    /// inverted z gives a negative depth scale.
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

    /// 0x00453266 and 0x0045342B: what a frame fits is the next's last, and its casters decide whether the next eases: casters,
    /// casters (eased), none, casters (not eased).
    #[test]
    fn the_next_frame_eases_only_after_a_frame_with_casters() {
        let a = caster_bounds(Vec3::ZERO, Vec3::splat(10.0), true);
        let b = caster_bounds(Vec3::splat(10.0), Vec3::splat(20.0), true);
        let first = fit_projection(None, a);
        let second = fit_projection(Some(&first), b);
        assert!((second.min - Vec3::splat(3.5)).length() < 1e-5);
        let third = fit_projection(
            Some(&second),
            caster_bounds(Vec3::splat(1.0e33), Vec3::splat(-1.0e33), false),
        );
        assert!(!third.cast);
        let fourth = fit_projection(Some(&third), b);
        assert_eq!((fourth.min, fourth.max), (b.min, b.max));
    }

    /// Fixture: the level at the world's origin, a view at the origin looking along +x (z up), a sun going straight down
    /// with the maps reaching 10 and 30 m, and one caster, a 1 m cube; `fit` alone runs. The view's key starts empty.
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

    /// `StartPartition` (0x00453440 to 0x00453447): with the maps off no partition is started, so nothing is eased or kept;
    /// once on again, a map eases from the bounds it had before (FitProjection 0x00453240), not from where a caster went
    /// while the maps were off.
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

    /// 0x00453473 to 0x00453484: each start fits its own partition, which eases from its own last bounds. A still caster
    /// leaves each map as its first frame made it, though the two maps' bounds differ.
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

    /// Fixture: a slice's eight corners, a box from (0, -2, -1) to (4, 2, 1) in the level.
    fn slice_corners() -> [Vec3; 8] {
        let (lo, hi) = (Vec3::new(0.0, -2.0, -1.0), Vec3::new(4.0, 2.0, 1.0));
        std::array::from_fn(|i| {
            Vec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            )
        })
    }

    /// `ComputeLightSpaceBounds` (0x004534A0): the hull is the corners' box in the sun's frame (the light's view rows,
    /// 0x00C1E830), not in the level's: a slanted sun gives the box of the corners' dot products with its rows.
    #[test]
    fn the_hull_is_the_corners_box_in_the_suns_frame() {
        let axes = sun_axes(Vec3::new(1.0, 1.0, -2.0));
        let corners = slice_corners();
        let hull = compute_light_space_bounds(&axes, &corners);
        for (axis, row) in axes.iter().enumerate() {
            let dots = corners.map(|c| row.dot(c));
            let least = dots.iter().copied().fold(f32::MAX, f32::min);
            let most = dots.iter().copied().fold(f32::MIN, f32::max);
            assert_eq!((hull.min[axis], hull.max[axis]), (least, most), "axis {axis}");
        }
        let level_box = Bounds::of(&corners);
        assert_ne!(
            hull.max.x - hull.min.x,
            level_box.max.x - level_box.min.x,
            "not the level's box"
        );
    }

    /// 0x00453535 to 0x00453593: x and y are the corners' own extremes, and a caster's x and y are held in them
    /// (AddSphere 0x00452570).
    #[test]
    fn the_hull_holds_the_casters_x_and_y() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let hull = compute_light_space_bounds(&axes, &slice_corners());
        assert_eq!((hull.min.x, hull.max.x, hull.min.y, hull.max.y), (0.0, 4.0, -2.0, 2.0));
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, 0.0, Vec3::new(3.0, 1.0, 0.0), 2.0);
        assert_eq!((box_.min.x, box_.max.x, box_.min.y, box_.max.y), (1.0, 4.0, -1.0, 2.0));
    }

    /// 0x00453597 to 0x004535BF: z is the corners' range toward the sun (greatest at +0x288, least at +0x298). The caster
    /// box's sun side is capped at the greatest plus the margin (AddSphere 0x0045276E), its far side held at the least
    /// (0x004527E6).
    #[test]
    fn the_hulls_depth_caps_the_casters_sides() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let hull = compute_light_space_bounds(&axes, &slice_corners());
        assert_eq!((hull.min.z, hull.max.z), (-1.0, 1.0));
        let margin = (hull.max.z - hull.min.z) * NEAR_MARGIN;
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(2.0, 0.0, 0.0), 20.0);
        assert_eq!((box_.min.z, box_.max.z), (-1.0, 1.0 + margin));
    }

    /// `Partition::SetUmbraCameraParameters` (0x00451790): the light's camera sees a square image, the map's size (the
    /// descriptor's +4) a side both ways (pushed twice, 0x004517AB and 0x004517AC). So one texel is the same either way:
    /// the box's longer side over the map's size, whether the box is wide or tall, 512 at levels 1 and 2 and 1024 at 3.
    #[test]
    fn the_light_cameras_image_is_square_at_the_maps_size() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let wide = CasterBounds {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(4.0, 2.0, 1.0),
            cast: true,
        };
        let tall = CasterBounds {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(2.0, 4.0, 1.0),
            cast: true,
        };
        for (level, side) in [(1, 512), (2, 512), (3, 1024)] {
            let mut maps = ShadowMaps::at_start(&Default::default());
            maps.set_graphics_detail_level(level);
            let size = Quality(maps).maps().expect("maps at a level above 0").size;
            assert_eq!(size, side, "level {level}");
            for casters in [&wide, &tall] {
                let c = cascade_of(&axes, Mat4::IDENTITY, casters, size as f32);
                assert_eq!(c.texel_size, 4.0 / side as f32, "level {level}");
            }
        }
    }
}
