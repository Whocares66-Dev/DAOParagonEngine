//! What a level's meshes are drawn with and how the camera is set up (dev/FEASIBILITY.md, "Decisions"): the game's
//! shaders ported family by family, each mesh carrying its [`Vanilla`] material ([`PathMaterials`]), which is put on
//! the entity as the mesh's `MeshMaterial3d` (the game's shader where its family is ported, Bevy's own material
//! otherwise). The forward camera renders in linear HDR.

use crate::render::material::character::DaoCharacter;
use crate::render::material::distortion::DaoDistortion;
use crate::render::material::sky::{DaoClouds, DaoCloudsParams, DaoSky, DaoSkyParams};
use crate::render::material::static_mesh::{DaoStatic, StaticInstance};
use crate::render::material::terrain::{DaoTerrain, DaoVista};
use crate::render::material::tree::DaoTree;
use crate::render::material::water::{DaoFlowingWater, DaoLava, DaoWater};
use bevy::camera::{CameraMainTextureUsages, Hdr};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::light::ShadowFilteringMethod;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::occlusion_culling::OcclusionCulling;
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::{DebandDither, Msaa, Tonemapping};

pub struct RenderPathPlugin;

impl Plugin for RenderPathPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(crate::world::level::live_material::rebind)
            .init_resource::<AreaLight>()
            .init_resource::<AreaLook>()
            .add_plugins((
                ExtractResourcePlugin::<AreaLook>::default(),
                crate::render::sun_shafts::SunShaftsPlugin,
            ))
            .init_resource::<FogOverride>()
            .init_resource::<AreaLayout>()
            .init_resource::<SkyRedraw>()
            .add_message::<SetFogOverride>()
            // The area's ambient light is given by the vanilla shader itself, so Bevy's own is only for the stand-in
            // materials.
            .insert_resource(GlobalAmbientLight {
                color: Color::WHITE,
                brightness: 0.3,
                affects_lightmapped_meshes: false,
            })
            .add_systems(
                Update,
                (
                    set_up_cameras,
                    (atmosphere_sets.pipe(script_atmosphere), update_sky).chain(),
                ),
            )
            // Attach `MeshMaterial3d` after all `Update` figure spawns/redraws (such as `CutsceneDressSet`
            // redrawing the hero when a conversation begins) so newly spawned meshes render on the same frame.
            .add_systems(PostUpdate, apply_materials.before(TransformSystems::Propagate));
        if !app.is_plugin_added::<crate::render::light_halos::LightHalosPlugin>() {
            app.add_plugins(crate::render::light_halos::LightHalosPlugin);
        }
        if !app.is_plugin_added::<crate::render::ssr::WaterSsrPlugin>() {
            app.add_plugins(crate::render::ssr::WaterSsrPlugin);
        }
    }
}

/// The light an area gives every surface in it, as the game's files say: its ambient colour
/// (g_vLightParams[4], in the game's gamma space).
#[derive(Resource, Clone, Copy, Default, Debug)]
pub struct AreaLight {
    pub ambient: Vec3,
}

/// What a level's layout (`<level>.arl`) says of its look: the sun, the fog, the
/// sky and the water. Colours are stored in working linear light (`atmosphere.rs`); the sun's
/// direction is the way its light travels in the level's space (Z up).
#[derive(Resource, ExtractResource, Clone, Copy, Default, Debug)]
#[extract_app(RenderApp)]
pub struct AreaLook {
    /// The sun on level meshes (direction, the way the light travels, and colour): a chunked area's
    /// alone (LightManager's GetSun 0x004625D0; a room level's is black, lib-agent-2, #78).
    pub sun: Option<(Vec3, Vec3)>,
    /// The sun on figures: the same direction, its colour EnvAreaSunlightColorChar; none in a room level.
    pub sun_char: Option<(Vec3, Vec3)>,
    /// Colour, intensity (per metre) and cap.
    pub fog: Option<(Vec3, f32, f32)>,
    /// `AtmoFogTacticalMultiplier`: scales fog intensity in tactical view (`SplitBlend` 0..1).
    pub fog_tactical_multiplier: Option<f32>,
    /// The sky's constants, where the level has a sky dome.
    pub sky: Option<DaoSkyParams>,
    /// The clouds' constants, where the level has a sky dome.
    pub clouds: Option<DaoCloudsParams>,
    /// The sky constants the water reads (mml_vSkyParams), whether or not the level has a dome.
    pub water_sky: DaoSkyParams,
    /// mml_vWaterFogParams: x the density, y the least kept.
    pub water_fog: Vec4,
}

/// A fog the atmosphere is given over the area's own: the record `Graphics::SetFogOverride` (0x005389B0) copies into
/// its globals (0x005389BE sets the flag 0x00C31882, then colour at 0x00C318B0, intensity 0x00C318C0, cap 0x00C318C4,
/// zenith 0x00C318C8), a cutscene's SetFog action's (`ActionSetFog::Update` passes it, `Reset` passes none).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogRecord {
    pub colour: Vec3,
    pub intensity: f32,
    pub cap: f32,
    /// In degrees, as the area's AtmoFogZenith is (`AtmosphereSky::Recompute` turns it to radians, x 0.01745328).
    pub zenith: f32,
}

/// The fog override asked for, or none (`SetFogOverride`'s null): what a cutscene gives (conversation/cutscene.rs).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct SetFogOverride(pub Option<FogRecord>);

/// The atmosphere's fog override (flag 0x00C31882 and the record): while one stands, `UpdateSky` (0x00538FA0 at
/// 0x00538FFC) puts it over the area's atmosphere each frame and recomputes, so the area's own fog does not show.
#[derive(Resource, Default, Debug)]
pub struct FogOverride(pub Option<FogRecord>);

impl AreaLook {
    /// The fog in force: the override's where one stands, else the area's own (colour, intensity, cap).
    pub fn fog_now(&self, over: &FogOverride) -> Option<(Vec3, f32, f32)> {
        over.0.map(|f| (f.colour, f.intensity, f.cap)).or(self.fog)
    }

    /// The fog in force scaled by `AtmoFogTacticalMultiplier` for the camera's tactical blend (`0` close to `1` tactical).
    pub fn fog_for_blend(&self, over: &FogOverride, split_blend: f32) -> Option<(Vec3, f32, f32)> {
        if let Some(f) = over.0 {
            return Some((f.colour, f.intensity, f.cap));
        }
        let (colour, intensity, cap) = self.fog?;
        let scale = self.tactical_fog_scale(split_blend);
        Some((colour, intensity * scale, cap))
    }

    fn tactical_fog_scale(&self, split_blend: f32) -> f32 {
        let Some(mult) = self.fog_tactical_multiplier else {
            return 1.0;
        };
        if (mult - 1.0).abs() <= f32::EPSILON {
            return 1.0;
        }
        let blend = split_blend.clamp(0.0, 1.0);
        // Quantize intermediate zoom blends to 20 steps to avoid churning material uniforms on tiny float deltas.
        let quantized = if blend <= 0.0 {
            0.0
        } else if blend >= 1.0 {
            1.0
        } else {
            (blend * 20.0).round() / 20.0
        };
        1.0 + (mult - 1.0) * quantized
    }
}

/// The level's layout as its load read it (`spawn_level`), none before a level or where its file did not load: what a
/// script's atmosphere sets are written over ([`script_atmosphere`]).
#[derive(Resource, Default)]
pub struct AreaLayout(pub Option<paragon_assets::LevelLayout>);

/// Set when the area's look was made again from its live atmosphere: [`update_sky`] then writes the fog in force to the
/// materials, whether or not an override stands, and clears it.
#[derive(Resource, Default)]
pub struct SkyRedraw(pub bool);

/// The area's live atmosphere as a script set it (`SetAtmosphere` 0x00664A10, `SetAtmosphereRGB` 0x00664D60,
/// `ResetAtmosphere` 0x00664E80: each marks the live block changed, +0x84, and `UpdateSky` 0x00538FA0 draws from it):
/// when the sets on the controlled creature's area change, or a new level's layout comes while sets stand, the area's
/// look is made again from the layout with the sets over it (core's `rendering::atmosphere::live_value`), the sky
/// dome's and the clouds' materials take their constants, and [`update_sky`] is told to write the fog. Not written: the
/// water's sky and fog constants and the trees' and effects' materials, which keep the look they were made with. The
/// sets are read from the rules by [`atmosphere_sets`]; none where there are no rules.
fn script_atmosphere(
    In(sets): In<Option<Vec<(i32, [f32; 3])>>>,
    layout: Res<AreaLayout>,
    mut applied: Local<Vec<(i32, [f32; 3])>>,
    mut look: ResMut<AreaLook>,
    mut redraw: ResMut<SkyRedraw>,
    mut skies: ResMut<Assets<DaoSky>>,
    mut clouds: ResMut<Assets<DaoClouds>>,
) {
    let Some(sets) = sets else { return };
    let sets = sets.as_slice();
    let same = sets == applied.as_slice();
    // Nothing set and nothing to undo: the look is the layout's own, as the load made it.
    if same && (!layout.is_changed() || sets.is_empty()) {
        return;
    }
    *applied = sets.to_vec();
    let Some(level) = layout.0.as_ref() else { return };
    *look = crate::world::level::lights::area_look_live(level, sets);
    if let Some(sky) = look.sky {
        for (_, m) in skies.iter_mut() {
            m.params = sky;
        }
    }
    if let Some(made) = look.clouds {
        for (_, m) in clouds.iter_mut() {
            // The material's own opacity multiplier (its object's mml_fOpacityMultiplier) stays.
            m.params.sky = made.sky;
            m.params.cloud = made.cloud;
        }
    }
    redraw.0 = true;
}

/// The live atmosphere's sets on the controlled creature's area (`GetControlledArea`, core's
/// `party::selection::get_controlled_area`), for [`script_atmosphere`]; none where there are no rules.
fn atmosphere_sets(
    interface: Option<Res<paragon_core::gui::Interface>>,
    party: Option<Res<paragon_core::game::party::PartyData>>,
    table: Option<Res<paragon_core::world::state::object_table::Objects>>,
    objects: Query<&paragon_core::world::state::object::Object>,
    places: Query<&paragon_core::world::state::object::place::Place>,
) -> Option<Vec<(i32, [f32; 3])>> {
    use paragon_core::game::party::selection::controlled;
    use paragon_core::world::state::object::ObjectType;

    let (interface, party, table) = (interface?, party?, table?);
    let area = (|| {
        if party.membership.active().is_empty() {
            return None;
        }
        let creature = table.entity(controlled(&party))?;
        if objects.get(creature).ok()?.kind != ObjectType::Creature {
            return None;
        }
        let area = places.get(creature).ok()?.area;
        (objects.get(table.entity(area)?).ok()?.kind == ObjectType::Area).then_some(area)
    })();
    Some(interface.atmosphere_of(area).to_vec())
}

/// Takes the fog in force to the materials that were made with the area's (`UpdateSky` applies it to the atmosphere
/// every frame; the materials here carry it as their constants, set as they are made, so a change is written to them):
/// when a cutscene gives or ends an override, or a new area's look comes. The static, terrain, vista and tree materials
/// take it whole (mml_vFogParams: colour and the intensity squared, one less the cap, the flag), the sky dome's its
/// colour, cap and zenith, a character's only where it was made fogged (a portrait's scene has none: portrait.rs), the
/// VFX materials' as `fog_to_materials` has them. Materials made while an override stands have the area's own until the
/// next change.
fn update_sky(
    mut asked: MessageReader<SetFogOverride>,
    mut over: ResMut<FogOverride>,
    look: Res<AreaLook>,
    split_blend: Option<Res<crate::camera::projection::SplitBlend>>,
    mut last_tactical_scale: Local<Option<f32>>,
    mut redraw: ResMut<SkyRedraw>,
    mut statics: ResMut<Assets<DaoStatic>>,
    mut terrains: ResMut<Assets<DaoTerrain>>,
    mut vistas: ResMut<Assets<DaoVista>>,
    mut trees: ResMut<Assets<DaoTree>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    mut skies: ResMut<Assets<DaoSky>>,
) {
    let blend = split_blend.map_or(0.0, |b| b.0);
    let tactical_scale = look.tactical_fog_scale(blend);
    // A new area's look matters only while an override stands (the materials are made with the area's own otherwise),
    // or when the tactical multiplier scales the area's fog away from 1.0.
    let mut changed = look.is_changed() && (over.0.is_some() || (tactical_scale - 1.0).abs() > f32::EPSILON);
    // A script changed the area's live atmosphere: the fog in force is written whether or not an override stands.
    if redraw.0 {
        redraw.0 = false;
        changed = true;
    }
    if over.0.is_none() && last_tactical_scale.is_some_and(|prev| prev.to_bits() != tactical_scale.to_bits()) {
        changed = true;
    }
    *last_tactical_scale = Some(tactical_scale);
    for SetFogOverride(record) in asked.read() {
        if over.0 != *record {
            over.0 = *record;
            changed = true;
        }
    }
    if !changed {
        return;
    }
    let fog = look.fog_for_blend(&over, blend);
    // The constants the level's shaders take (the spawn's own: level.rs, `self.look.fog`): the colour and the intensity
    // squared, one less the cap, the flag; none: the made-without default.
    let (colour, cap_less, flag) = match fog {
        Some((colour, intensity, cap)) => (colour.extend(intensity * intensity), 1.0 - cap, 1.0),
        None => (Vec4::ZERO, 0.0, 0.0),
    };
    macro_rules! level_fog {
        ($assets:expr, $only_fogged:expr) => {
            for (_, m) in $assets.iter_mut() {
                if !$only_fogged || m.params.fog.y > 0.0 {
                    m.params.fog_colour = colour;
                    m.params.fog.x = cap_less;
                    m.params.fog.y = flag;
                }
            }
        };
    }
    level_fog!(statics, false);
    level_fog!(terrains, false);
    level_fog!(vistas, false);
    level_fog!(trees, false);
    // A character's only where it was made fogged: a portrait's scene has none (portrait.rs), and a material made in a
    // level without fog is not told from it.
    level_fog!(characters, true);
    // The sky dome: its colour (alpha 1), one less the cap and the zenith in radians (`sky_params`).
    if let Some((colour, _, cap)) = fog {
        let zenith = over
            .0
            .map_or_else(|| look.sky.map_or(0.0, |s| s.fog.z), |f| f.zenith.to_radians());
        for (_, m) in skies.iter_mut() {
            m.params.fog_colour = colour.extend(1.0);
            m.params.fog.x = 1.0 - cap;
            m.params.fog.z = zenith;
        }
    }
}

/// A mesh's vanilla material: the game's shader where its family is ported, a stand-in otherwise.
#[derive(Clone, Debug)]
pub enum Vanilla {
    Static(Handle<DaoStatic>),
    Character(Handle<DaoCharacter>),
    Terrain(Handle<DaoTerrain>),
    Sky(Handle<DaoSky>),
    Clouds(Handle<DaoClouds>),
    Vista(Handle<DaoVista>),
    Distortion(Handle<DaoDistortion>),
    Water(Handle<DaoWater>),
    FlowingWater(Handle<DaoFlowingWater>),
    Lava(Handle<DaoLava>),
    Tree(Handle<DaoTree>),
    Standard(Handle<StandardMaterial>),
}

/// A mesh's material.
#[derive(Component, Clone, Debug)]
pub struct PathMaterials {
    pub vanilla: Vanilla,
    /// The mesh's row of the static materials' storage buffer (`StaticInstance`), set as its `MeshTag`.
    pub instance: Option<u32>,
}

impl PathMaterials {
    pub(crate) fn private_character(handle: Handle<DaoCharacter>) -> (Self, MeshMaterial3d<DaoCharacter>) {
        (
            Self {
                vanilla: Vanilla::Character(handle.clone()),
                instance: None,
            },
            MeshMaterial3d(handle),
        )
    }
}

/// A mesh's Bevy lightmap, on the entity as `Lightmap` only where Bevy reads it: Bevy's own materials. The game's
/// ported shaders bind the lightmap themselves, and Bevy makes a mesh bind group per lightmap and metadata slab every
/// frame (`prepare_mesh_bind_groups`, 4 to 5 ms of the render thread in Eamon's hall).
#[derive(Component, Clone)]
#[component(storage = "SparseSet")]
pub struct PathLightmap(pub bevy::pbr::Lightmap);

/// The camera the game is drawn with (extracted: the distortion mask draws for it, distortion_mask.rs).
#[derive(Component, bevy::render::extract_component::ExtractComponent, Clone)]
#[extract_app(bevy::render::RenderApp)]
pub struct PathCamera;

/// Marks a mesh whose initial [`PathMaterials`] has already been materialized into its concrete `MeshMaterial3d`.
#[derive(Component, Clone, Copy)]
#[component(storage = "SparseSet")]
pub(crate) struct AppliedMaterial;

/// Inserts `extra`, `materials`, its concrete `MeshMaterial3d` / `MeshTag` / `Lightmap`, and its initial shadow
/// classification (`Sorted` + `CastsShadow` or `NotShadowCaster`) in a single ECS command so newly spawned meshes
/// land directly in their final table instead of migrating across empty intermediate tables on later frames.
pub(crate) fn insert_rendered_mesh(
    entity: &mut EntityCommands,
    extra: impl Bundle,
    materials: PathMaterials,
    lightmap: Option<bevy::pbr::Lightmap>,
    casts_shadow: bool,
) {
    let tag = materials.instance.map(bevy::mesh::MeshTag::with_type::<StaticInstance>);
    let standard_lightmap = lightmap
        .as_ref()
        .filter(|_| matches!(materials.vanilla, Vanilla::Standard(_)))
        .cloned();
    let path_lightmap = lightmap.map(PathLightmap);
    macro_rules! insert_one {
        ($mat:expr) => {
            match (tag, standard_lightmap, casts_shadow) {
                (Some(tag), Some(lm), true) => {
                    entity.insert((
                        extra,
                        materials,
                        $mat,
                        tag,
                        lm,
                        AppliedMaterial,
                        crate::render::shadow::Sorted,
                        crate::render::shadow::CastsShadow,
                    ));
                }
                (Some(tag), Some(lm), false) => {
                    entity.insert((
                        extra,
                        materials,
                        $mat,
                        tag,
                        lm,
                        AppliedMaterial,
                        crate::render::shadow::Sorted,
                        bevy::light::NotShadowCaster,
                    ));
                }
                (Some(tag), None, true) => {
                    entity.insert((
                        extra,
                        materials,
                        $mat,
                        tag,
                        AppliedMaterial,
                        crate::render::shadow::Sorted,
                        crate::render::shadow::CastsShadow,
                    ));
                }
                (Some(tag), None, false) => {
                    entity.insert((
                        extra,
                        materials,
                        $mat,
                        tag,
                        AppliedMaterial,
                        crate::render::shadow::Sorted,
                        bevy::light::NotShadowCaster,
                    ));
                }
                (None, Some(lm), true) => {
                    entity.insert((
                        extra,
                        materials,
                        $mat,
                        lm,
                        AppliedMaterial,
                        crate::render::shadow::Sorted,
                        crate::render::shadow::CastsShadow,
                    ));
                }
                (None, Some(lm), false) => {
                    entity.insert((
                        extra,
                        materials,
                        $mat,
                        lm,
                        AppliedMaterial,
                        crate::render::shadow::Sorted,
                        bevy::light::NotShadowCaster,
                    ));
                }
                (None, None, true) => {
                    entity.insert((
                        extra,
                        materials,
                        $mat,
                        AppliedMaterial,
                        crate::render::shadow::Sorted,
                        crate::render::shadow::CastsShadow,
                    ));
                }
                (None, None, false) => {
                    entity.insert((
                        extra,
                        materials,
                        $mat,
                        AppliedMaterial,
                        crate::render::shadow::Sorted,
                        bevy::light::NotShadowCaster,
                    ));
                }
            }
        };
    }
    match materials.vanilla.clone() {
        Vanilla::Static(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Character(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Terrain(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Sky(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Clouds(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Vista(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Distortion(m) => insert_one!(crate::render::distortion_mask::DistortionDraw(m)),
        Vanilla::Water(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::FlowingWater(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Lava(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Tree(m) => insert_one!(MeshMaterial3d(m)),
        Vanilla::Standard(m) => insert_one!(MeshMaterial3d(m)),
    }
    if let Some(lm) = path_lightmap {
        entity.insert(lm);
    }
}

/// Puts each mesh's material on its entity as the `MeshMaterial3d` of its kind, as it is given or changed.
#[allow(clippy::type_complexity)]
fn apply_materials(
    mut commands: Commands,
    added: Query<
        (
            Entity,
            Ref<PathMaterials>,
            Option<&PathLightmap>,
            Has<AppliedMaterial>,
            Has<bevy::pbr::Lightmap>,
            Has<MeshMaterial3d<DaoStatic>>,
            Has<MeshMaterial3d<DaoCharacter>>,
            Has<MeshMaterial3d<StandardMaterial>>,
        ),
        Changed<PathMaterials>,
    >,
) {
    for (entity, materials, lightmap, applied, has_lightmap, has_static, has_char, has_std) in &added {
        if materials.is_added() && applied {
            continue;
        }
        let mut entity = commands.entity(entity);
        let standard_lightmap = match lightmap {
            Some(PathLightmap(lightmap)) if matches!(materials.vanilla, Vanilla::Standard(_)) => Some(lightmap.clone()),
            _ => {
                if has_lightmap {
                    entity.remove::<bevy::pbr::Lightmap>();
                }
                None
            }
        };
        let same_family = (has_static && matches!(materials.vanilla, Vanilla::Static(_)))
            || (has_char && matches!(materials.vanilla, Vanilla::Character(_)))
            || (has_std && matches!(materials.vanilla, Vanilla::Standard(_)));
        if has_static && materials.instance.is_none() {
            entity.remove::<bevy::mesh::MeshTag>();
        }
        if !same_family {
            entity.remove::<(
                MeshMaterial3d<DaoStatic>,
                MeshMaterial3d<DaoCharacter>,
                MeshMaterial3d<DaoTerrain>,
                MeshMaterial3d<DaoSky>,
                MeshMaterial3d<DaoClouds>,
                MeshMaterial3d<DaoVista>,
                crate::render::distortion_mask::DistortionDraw,
                MeshMaterial3d<DaoWater>,
                MeshMaterial3d<DaoFlowingWater>,
                MeshMaterial3d<DaoLava>,
                MeshMaterial3d<DaoTree>,
                MeshMaterial3d<StandardMaterial>,
            )>();
        }
        let tag = materials.instance.map(bevy::mesh::MeshTag::with_type::<StaticInstance>);
        macro_rules! insert_mat {
            ($mat:expr) => {
                match (tag, standard_lightmap) {
                    (Some(tag), Some(lm)) => {
                        entity.insert(($mat, tag, lm, AppliedMaterial));
                    }
                    (Some(tag), None) => {
                        entity.insert(($mat, tag, AppliedMaterial));
                    }
                    (None, Some(lm)) => {
                        entity.insert(($mat, lm, AppliedMaterial));
                    }
                    (None, None) => {
                        entity.insert(($mat, AppliedMaterial));
                    }
                }
            };
        }
        match &materials.vanilla {
            Vanilla::Static(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Character(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Terrain(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Sky(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Clouds(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Vista(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Distortion(m) => insert_mat!(crate::render::distortion_mask::DistortionDraw(m.clone())),
            Vanilla::Water(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::FlowingWater(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Lava(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Tree(m) => insert_mat!(MeshMaterial3d(m.clone())),
            Vanilla::Standard(m) => insert_mat!(MeshMaterial3d(m.clone())),
        }
    }
}

/// The multisampling the game's device is made with: VideoOptions.AntialiasingLevel, the sample count of the back
/// buffer (DragonAge.ini; 0 or 1 none), as far as Bevy has it (2, 4, 8).
fn game_msaa(options_file: Option<&std::path::Path>) -> Msaa {
    match crate::ui::options::load_from(options_file).number("VideoOptions.AntialiasingLevel") as u32 {
        0 | 1 => Msaa::Off,
        2 | 3 => Msaa::Sample2,
        4..=7 => Msaa::Sample4,
        _ => Msaa::Sample8,
    }
}

fn set_camera_frame_space(camera: &mut EntityCommands) {
    // DAO rolls off highlights in linear light before Bevy's linear pass applies native dithering.
    camera.insert((Hdr, Tonemapping::Linear, DebandDither::Enabled));
}

fn set_up_cameras(
    mut commands: Commands,
    added: Query<Entity, Added<PathCamera>>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    for camera in &added {
        let mut camera = commands.entity(camera);
        set_camera_frame_space(&mut camera);
        camera.insert((
            CameraMainTextureUsages::default().with(TextureUsages::COPY_DST),
            game_msaa(settings.as_ref().and_then(|s| s.options_file.as_deref())),
            ShadowFilteringMethod::Hardware2x2,
            // The game's frame effects, the grade among them (frame.rs).
            crate::render::frame::GameFrameEffects,
        ));
        if settings.as_ref().is_none_or(|s| !s.graphics.no_occlusion_culling) {
            // Bevy 0.20's experimental/depth.rs selects a multisampled Hi-Z pipeline,
            // reducing all samples conservatively. prepass/node.rs copies depth to a
            // texture with the same sample count (core_3d/mod.rs).
            // Forward rendering is required; do not combine with DeferredPrepass.
            camera.insert((DepthPrepass, OcclusionCulling));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_uses_linear_hdr_with_dithering() {
        let mut world = World::new();
        let camera = world.spawn(Camera3d::default()).id();
        set_camera_frame_space(&mut world.commands().entity(camera));
        world.flush();
        let camera = world.entity(camera);
        assert!(camera.contains::<Hdr>());
        assert_eq!(camera.get::<Tonemapping>(), Some(&Tonemapping::Linear));
        assert_eq!(camera.get::<DebandDither>(), Some(&DebandDither::Enabled));
    }

    /// Fixture: the area's fog intensity.
    const AREA_INTENSITY: f32 = 0.5;
    /// Fixture: the area fog's cap.
    const AREA_CAP: f32 = 0.25;
    /// Fixture: the override record's intensity, cap and zenith.
    const RECORD_INTENSITY: f32 = 2.0;
    /// Fixture: the record's cap.
    const RECORD_CAP: f32 = 0.75;
    /// Fixture: the record's zenith in degrees.
    const RECORD_ZENITH: f32 = 30.0;

    /// `Graphics::SetFogOverride` 0x005389B0: a record sets the override flag (0x005389BE) and the atmosphere shows it
    /// over the area's own fog; none clears the flag and the area's fog shows again.
    #[test]
    fn set_fog_override_puts_its_record_over_the_areas_fog() {
        let area = Some((Vec3::X, AREA_INTENSITY, AREA_CAP));
        let look = AreaLook {
            fog: area,
            ..Default::default()
        };
        assert_eq!(
            look.fog_now(&FogOverride(Some(record()))),
            Some((Vec3::Y, RECORD_INTENSITY, RECORD_CAP))
        );
        assert_eq!(look.fog_now(&FogOverride(None)), area);
    }

    /// An app with the area's fog and the atmosphere's override as the render path keeps them, no device: the asset
    /// stores `update_sky` writes to are plain, empty resources.
    fn atmosphere() -> App {
        let mut app = App::new();
        app.insert_resource(AreaLook {
            fog: Some((Vec3::X, AREA_INTENSITY, AREA_CAP)),
            ..Default::default()
        })
        .init_resource::<FogOverride>()
        .init_resource::<SkyRedraw>()
        .add_message::<SetFogOverride>()
        .insert_resource(Assets::<DaoStatic>::default())
        .insert_resource(Assets::<DaoTerrain>::default())
        .insert_resource(Assets::<DaoVista>::default())
        .insert_resource(Assets::<DaoTree>::default())
        .insert_resource(Assets::<DaoCharacter>::default())
        .insert_resource(Assets::<DaoSky>::default())
        .add_systems(Update, update_sky);
        app
    }

    /// Asks for an override (or none, the null) and lets the atmosphere take it.
    fn ask(app: &mut App, record: Option<FogRecord>) {
        app.world_mut().write_message(SetFogOverride(record));
        app.update();
    }

    /// The fog in force once the atmosphere has taken what was asked.
    fn fog_in_force(app: &App) -> Option<(Vec3, f32, f32)> {
        app.world()
            .resource::<AreaLook>()
            .fog_now(app.world().resource::<FogOverride>())
    }

    fn record() -> FogRecord {
        FogRecord {
            colour: Vec3::Y,
            intensity: RECORD_INTENSITY,
            cap: RECORD_CAP,
            zenith: RECORD_ZENITH,
        }
    }

    /// 0x005389BE: a record sets the flag, and the atmosphere's fog is the record's, not the area's.
    #[test]
    fn a_record_turns_the_override_on_over_the_areas_fog() {
        let mut app = atmosphere();
        assert_eq!(fog_in_force(&app), Some((Vec3::X, AREA_INTENSITY, AREA_CAP)));
        ask(&mut app, Some(record()));
        assert!(app.world().resource::<FogOverride>().0.is_some(), "the flag is set");
        assert_eq!(fog_in_force(&app), Some((Vec3::Y, RECORD_INTENSITY, RECORD_CAP)));
    }

    /// 0x005389C5..0x005389E4: the record's colour, intensity, cap and zenith are what the override holds, each as
    /// given.
    #[test]
    fn the_override_keeps_the_records_colour_intensity_cap_and_zenith() {
        let mut app = atmosphere();
        let given = FogRecord {
            colour: Vec3::new(0.1, 0.2, 0.3),
            intensity: 4.0,
            cap: 0.6,
            zenith: 45.0,
        };
        ask(&mut app, Some(given));
        assert_eq!(app.world().resource::<FogOverride>().0, Some(given));
        assert_eq!(fog_in_force(&app), Some((given.colour, 4.0, 0.6)));
    }

    /// Every field is written on each call: a second record replaces the first whole, none of the first's left.
    #[test]
    fn a_later_record_replaces_the_earlier_whole() {
        let mut app = atmosphere();
        ask(&mut app, Some(record()));
        let later = FogRecord {
            colour: Vec3::Z,
            intensity: 1.0,
            cap: 0.5,
            zenith: 10.0,
        };
        ask(&mut app, Some(later));
        assert_eq!(app.world().resource::<FogOverride>().0, Some(later));
        assert_eq!(fog_in_force(&app), Some((Vec3::Z, 1.0, 0.5)));
    }

    /// 0x005389B8: null clears the flag, and the area's own fog is in force again.
    #[test]
    fn null_clears_the_override_and_the_areas_fog_shows_again() {
        let mut app = atmosphere();
        ask(&mut app, Some(record()));
        ask(&mut app, None);
        assert_eq!(app.world().resource::<FogOverride>().0, None, "the flag is clear");
        assert_eq!(fog_in_force(&app), Some((Vec3::X, AREA_INTENSITY, AREA_CAP)));
    }

    /// After a null, a record puts the override on again with its own values: the one before the null does not show.
    #[test]
    fn a_record_after_null_turns_the_override_on_with_its_own_values() {
        let mut app = atmosphere();
        ask(&mut app, Some(record()));
        ask(&mut app, None);
        let next = FogRecord {
            colour: Vec3::ONE,
            intensity: 3.0,
            cap: 0.2,
            zenith: 60.0,
        };
        ask(&mut app, Some(next));
        assert_eq!(app.world().resource::<FogOverride>().0, Some(next));
        assert_eq!(fog_in_force(&app), Some((Vec3::ONE, 3.0, 0.2)));
    }

    /// Meshes spawned late in `Update` (e.g. `redraw_hero` inside `CutsceneDressSet`) must receive `MeshMaterial3d`
    /// in the same frame via `PostUpdate` so they never disappear for one frame.
    #[test]
    fn apply_materials_attaches_mesh_material_same_frame_after_update_spawn() {
        let mut app = App::new();
        app.add_plugins(RenderPathPlugin)
            .insert_resource(Assets::<DaoStatic>::default())
            .insert_resource(Assets::<DaoTerrain>::default())
            .insert_resource(Assets::<DaoVista>::default())
            .insert_resource(Assets::<DaoTree>::default())
            .insert_resource(Assets::<DaoCharacter>::default())
            .insert_resource(Assets::<DaoSky>::default())
            .insert_resource(Assets::<DaoClouds>::default());
        let spawned = std::sync::Arc::new(std::sync::Mutex::new(None));
        let slot = spawned.clone();
        app.add_systems(Update, move |mut commands: Commands| {
            let mut slot = slot.lock().unwrap();
            if slot.is_none() {
                let entity = commands
                    .spawn(PathMaterials {
                        vanilla: Vanilla::Character(Handle::default()),
                        instance: None,
                    })
                    .id();
                *slot = Some(entity);
            }
        });
        app.update();
        let entity = spawned.lock().unwrap().expect("mesh spawned in Update");
        assert!(
            app.world().get::<MeshMaterial3d<DaoCharacter>>(entity).is_some(),
            "MeshMaterial3d must be attached in the same frame after an Update spawn"
        );
    }
}
