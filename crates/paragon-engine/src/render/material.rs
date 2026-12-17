//! The game's materials as Bevy materials, one per shader family as the game's `.mat` files
//! split them (dev/FEASIBILITY.md, "Rendering"). [`DaoStatic`] is static.mat's "Default"
//! semantic, the game's Static1 shaders ported (`shaders/dao_static.wesl` says from what);
//! [`DaoTerrain`] Terrain.mat's "HighLod", Terrain1 (`shaders/dao_terrain.wesl`); [`DaoTree`] the
//! SpeedTree materials' branches, fronds and leaf cards (`shaders/dao_tree.wesl`).

use crate::render::enhancements::GraphicsEnhancements;
use crate::render::material::character::{
    CharacterLights, face_heads, flush_character_lights_after_lights, sync_character_lights, write_character_lights,
};
use crate::render::material::effects::{DaoVfx, DaoVfxMesh};
use crate::render::material::scene_fog::{SceneFogs, sync_scene_fog, write_scene_fog};
use crate::render::material::sky::{DaoClouds, DaoSky};
use crate::render::material::static_mesh::{
    DynamicLights, SceneLights, StaticInstances, flush_static_lighting_after_lights, reclaim_static_instances,
    upload_static_lighting, write_dynamic_lights, write_scene_lights, write_static_instances,
};
use crate::render::material::terrain::{DaoTerrain, DaoVista};
use crate::render::material::tree::{DaoTree, TreeInstances, sync_tree_instances, write_tree_instances};
use crate::render::material::water::{DaoFlowingWater, DaoLava, DaoWater};
use crate::render::state::Draw;
use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::{ExtractSchedule, RenderApp};
use bevy::shader::{ShaderDefVal, ShaderSettings};

/// Gives a material its pass's render state as the key its pipeline is specialised on (`state::Draw`, from
/// `MaterialObject.state`): the material holds `state` and has `#[bind_group_data(Draw)]`; its `specialize` and
/// `alpha_mode` are `state_pipeline!`'s.
macro_rules! draw_state {
    ($material:ty) => {
        impl From<&$material> for crate::render::state::Draw {
            fn from(material: &$material) -> Self {
                material.state
            }
        }
    };
}

/// Delegate the layout and binding machinery to the derived bindings, keeping Draw as the pipeline key.
macro_rules! delegate_draw_bindings {
    ($material:ident, $bindings:ident, |$m:ident| $build:expr) => {
        impl AsBindGroup for $material {
            type Data = Draw;
            type Param = <$bindings as AsBindGroup>::Param;

            fn label() -> &'static str {
                stringify!($material)
            }

            fn bind_group_data(&self) -> Draw {
                self.state
            }

            fn build_bind_group(
                &self,
                layout: &BindGroupLayout,
                render_device: &RenderDevice,
                param: &mut SystemParamItem<'_, '_, Self::Param>,
                force_no_bindless: bool,
                output: &mut BindGroupBuilder,
            ) -> Result<(), AsBindGroupError> {
                let $m = self;
                let bindings: $bindings = $build;
                bindings.build_bind_group(layout, render_device, param, force_no_bindless, output)
            }

            fn bind_group_layout_entries(device: &RenderDevice, force_no_bindless: bool) -> Vec<BindGroupLayoutEntry> {
                $bindings::bind_group_layout_entries(device, force_no_bindless)
            }
        }
    };
}

/// A family's `specialize`, its pass's render state applied (`state::apply`), and its `alpha_mode` the state's: written
/// in the family's `impl Material`, `(specialize)` for a family whose alpha mode is its own.
macro_rules! state_pipeline {
    () => {
        fn alpha_mode(&self) -> bevy::prelude::AlphaMode {
            self.state.alpha_mode()
        }

        state_pipeline!(specialize);
    };
    (specialize) => {
        fn specialize(
            _pipeline: &bevy::pbr::MaterialPipeline,
            descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
            _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
            key: bevy::pbr::MaterialPipelineKey<Self>,
        ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
            crate::render::state::apply(descriptor, &key.bind_group_data);
            crate::render::material::apply_opaque_no_discard(descriptor, key.mesh_key);
            Ok(())
        }
    };
    (specialize_cutout) => {
        fn specialize(
            _pipeline: &bevy::pbr::MaterialPipeline,
            descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
            _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
            key: bevy::pbr::MaterialPipelineKey<Self>,
        ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
            crate::render::state::apply(descriptor, &key.bind_group_data);
            crate::render::material::apply_opaque_no_discard(descriptor, key.mesh_key);
            crate::render::material::apply_alpha_to_coverage(descriptor, key.mesh_key, &key.bind_group_data);
            Ok(())
        }
    };
}

/// Enables hardware Alpha-to-Coverage (A2C) on multisampled, unblended, color-writing cutout passes
/// (`AlphaMode::Mask` -> `MAY_DISCARD`) so foliage, punch-through props, and cutout hair/armor get
/// smooth MSAA sub-pixel silhouettes instead of binary aliased cutouts. On the corresponding
/// multisampled depth prepass (`PREPASS_PIPELINE`), marks `A2C_PREPASS_CORE` so only 100%-covered
/// interior pixels write depth while the 1-px silhouette fringe stays free for A2C sub-pixel blending.
pub(super) fn apply_alpha_to_coverage(
    descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
    mesh_key: bevy::pbr::MeshPipelineKey,
    draw: &crate::render::state::Draw,
) {
    if descriptor.multisample.count <= 1
        || !mesh_key.contains(bevy::pbr::MeshPipelineKey::MAY_DISCARD)
        || (mesh_key & bevy::pbr::MeshPipelineKey::BLEND_RESERVED_BITS) != bevy::pbr::MeshPipelineKey::BLEND_OPAQUE
        || draw.blend.is_some()
        || draw.color_write_mask == 0
        || !draw.depth_write
    {
        return;
    }
    let is_prepass = descriptor
        .vertex
        .shader_defs
        .iter()
        .any(|def| matches!(def, ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"));
    if is_prepass {
        if let Some(fragment) = descriptor.fragment.as_mut() {
            fragment
                .shader_defs
                .push(ShaderDefVal::Bool("A2C_PREPASS_CORE".into(), true));
        }
        return;
    }
    if let Some(fragment) = descriptor.fragment.as_mut()
        && fragment.targets.first().is_some_and(Option::is_some)
    {
        descriptor.multisample.alpha_to_coverage_enabled = true;
        fragment
            .shader_defs
            .push(ShaderDefVal::Bool("ALPHA_TO_COVERAGE".into(), true));
    }
}

/// Elides unreachable `discard` instructions from main-pass opaque shaders so GPU drivers (especially Apple Silicon
/// TBDR / Metal) enable hardware Early-Z and Hidden Surface Removal across solid architecture and characters.
pub(super) fn apply_opaque_no_discard(
    descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
    mesh_key: bevy::pbr::MeshPipelineKey,
) {
    let is_prepass = descriptor
        .vertex
        .shader_defs
        .iter()
        .any(|def| matches!(def, ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"));
    if is_prepass
        || mesh_key.contains(bevy::pbr::MeshPipelineKey::MAY_DISCARD)
        || (mesh_key & bevy::pbr::MeshPipelineKey::BLEND_RESERVED_BITS) != bevy::pbr::MeshPipelineKey::BLEND_OPAQUE
    {
        return;
    }
    if let Some(fragment) = descriptor.fragment.as_mut() {
        fragment.shader_defs.push(ShaderDefVal::Bool("NO_DISCARD".into(), true));
    }
}

/// Identifies shadow maps among prepass pipelines. Bevy keys a shadow view with
/// its light's projection (`check_views_lights_need_specialization`, bevy_pbr render/light.rs: orthographic for a
/// directional light, perspective for a point or spot light), while the camera's prepass key holds only its MSAA and
/// prepass bits (`check_prepass_views_need_specialization`, bevy_pbr prepass/mod.rs), whose projection reads as
/// `VIEW_PROJECTION_NONSTANDARD`.
fn is_shadow_pass(
    descriptor: &bevy::render::render_resource::RenderPipelineDescriptor,
    mesh_key: bevy::pbr::MeshPipelineKey,
) -> bool {
    use bevy::pbr::MeshPipelineKey;

    let is_prepass = descriptor
        .vertex
        .shader_defs
        .iter()
        .any(|def| matches!(def, ShaderDefVal::Bool(name, true) if name == "PREPASS_PIPELINE"));
    is_prepass
        && mesh_key.intersection(MeshPipelineKey::VIEW_PROJECTION_RESERVED_BITS)
            != MeshPipelineKey::VIEW_PROJECTION_NONSTANDARD
}

pub(crate) mod character;
pub(crate) mod distortion;
pub(crate) mod effects;
pub(crate) mod scene_fog;
pub(crate) mod sky;
pub(crate) mod static_mesh;
pub(crate) mod terrain;
pub(crate) mod tree;
pub(crate) mod water;

pub(crate) use character::DaoCharacter;
#[cfg(test)]
pub(crate) use character::DaoCharacterParams;
pub(crate) use static_mesh::DaoStatic;

/// Holds the shared module alive so Bevy can resolve imports from every world material.
#[derive(Resource, Deref)]
struct CommonShaderLibrary(Handle<Shader>);

const ENHANCED_RELIEF: &str = "ENHANCED_RELIEF";

fn common_defs(relief: bool) -> Vec<ShaderDefVal> {
    vec![ShaderDefVal::Bool(ENHANCED_RELIEF.into(), relief)]
}

fn load_common_library(
    mut commands: Commands,
    assets: Res<AssetServer>,
    enhancements: Option<Res<GraphicsEnhancements>>,
) {
    let relief = enhancements.as_ref().is_some_and(|e| e.relief);
    commands.insert_resource(CommonShaderLibrary(
        assets
            .load_builder()
            .with_settings(move |settings: &mut ShaderSettings| {
                settings.shader_defs = common_defs(relief);
            })
            .load("embedded://paragon_engine/render/shaders/dao_common.wesl"),
    ));
}

fn sync_common_shader_defs(
    enhancements: Option<Res<GraphicsEnhancements>>,
    library: Option<Res<CommonShaderLibrary>>,
    mut shaders: ResMut<Assets<Shader>>,
) {
    let (Some(enhancements), Some(library)) = (enhancements, library) else {
        return;
    };
    if !enhancements.is_changed() {
        return;
    }
    let expected = common_defs(enhancements.relief);
    if shaders
        .get(&library.0)
        .is_some_and(|shader| shader.shader_defs != expected)
        && let Some(mut shader) = shaders.get_mut(&library.0)
    {
        shader.shader_defs = expected;
    }
}

pub struct DaoMaterialPlugin;

impl Plugin for DaoMaterialPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_common.wesl");
        embedded_asset!(app, "shaders/dao_static.wesl");
        embedded_asset!(app, "shaders/dao_static_prepass.wesl");
        embedded_asset!(app, "shaders/dao_character.wesl");
        embedded_asset!(app, "shaders/dao_character_prepass.wesl");
        embedded_asset!(app, "shaders/dao_terrain.wesl");
        embedded_asset!(app, "shaders/dao_sky.wesl");
        embedded_asset!(app, "shaders/dao_clouds.wesl");
        embedded_asset!(app, "shaders/dao_vista.wesl");
        embedded_asset!(app, "shaders/dao_water.wesl");
        embedded_asset!(app, "shaders/dao_flowing_water.wesl");
        embedded_asset!(app, "shaders/dao_lava.wesl");
        embedded_asset!(app, "shaders/dao_vfx.wesl");
        embedded_asset!(app, "shaders/dao_vfx_composite.wesl");
        embedded_asset!(app, "shaders/dao_vfx_mesh.wesl");
        embedded_asset!(app, "shaders/dao_tree.wesl");
        app.init_resource::<StaticInstances>()
            .init_resource::<SceneLights>()
            .init_resource::<DynamicLights>()
            .init_resource::<CharacterLights>()
            .init_resource::<SceneFogs>()
            .init_resource::<TreeInstances>()
            .init_resource::<crate::world::level::loader::AreaRenderCache>();
        app.add_plugins((
            MaterialPlugin::<DaoStatic>::default(),
            MaterialPlugin::<DaoCharacter>::default(),
            MaterialPlugin::<DaoTerrain>::default(),
            MaterialPlugin::<DaoSky>::default(),
            MaterialPlugin::<DaoClouds>::default(),
            MaterialPlugin::<DaoVista>::default(),
            MaterialPlugin::<DaoWater>::default(),
            MaterialPlugin::<DaoFlowingWater>::default(),
            MaterialPlugin::<DaoLava>::default(),
            MaterialPlugin::<DaoVfx>::default(),
            MaterialPlugin::<DaoVfxMesh>::default(),
            MaterialPlugin::<DaoTree>::default(),
        ))
        .add_systems(
            PreStartup,
            (
                make_defaults,
                upload_static_lighting,
                sync_character_lights,
                sync_scene_fog,
                sync_tree_instances,
            ),
        )
        .add_systems(Startup, load_common_library)
        .add_systems(
            PostUpdate,
            sync_common_shader_defs.before(bevy::asset::AssetEventSystems),
        )
        // Commit any `Last`/`Update` buffer resizes (level loads, spawned figures/placeables) BEFORE
        // `AssetEventSystems` flushes `AssetEvent<ShaderBuffer>` and `AssetEvent<DaoStatic>` /
        // `AssetEvent<DaoCharacter>`, so materials whose textures are already GPU-cached never draw
        // Frame 1 against the previous level's smaller storage buffers (which caused Apple Silicon Metal
        // MMU page faults and permanent device blacklisting on Resume / level transitions).
        .add_systems(
            PostUpdate,
            (
                (reclaim_static_instances, upload_static_lighting)
                    .chain()
                    .after(crate::render::render_path::apply_materials),
                sync_character_lights,
                sync_scene_fog,
                sync_tree_instances,
            )
                .before(bevy::asset::AssetEventSystems),
        )
        .add_systems(
            PostUpdate,
            face_heads
                .after(TransformSystems::Propagate)
                .before(flush_character_lights_after_lights),
        )
        // Flush same-frame in-place updates from `LightApplySet` (`flicker_statics`, `fill_figures`,
        // `light_level_meshes`) and `face_heads` so `ExtractSchedule` uploads them via `queue.write_buffer` this frame.
        .add_systems(
            PostUpdate,
            (flush_static_lighting_after_lights, flush_character_lights_after_lights)
                .after(crate::render::lights::LightApplySet),
        );
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            // Bevy's `MaterialPlugin` registers `prepare_erased_assets::<MeshMaterial3d<M>>` without ordering it
            // after `prepare_assets::<GpuImage>` or `prepare_assets::<GpuShaderBuffer>`, so newly created materials
            // referencing newly inserted textures (such as character creation face bakes or armor) can randomly lose
            // the race, return `RetryNextUpdate`, and vanish for one frame.
            order_materials_after_textures(render);
            render.add_systems(
                ExtractSchedule,
                (
                    write_static_instances,
                    write_scene_lights,
                    write_dynamic_lights,
                    write_character_lights,
                    write_scene_fog,
                    write_tree_instances,
                ),
            );
        }
    }
}

fn wait_for_material_assets() {}

fn order_materials_after_textures(render: &mut SubApp) {
    use bevy::render::{
        Render, RenderSystems, erased_render_asset::prepare_erased_assets, render_asset::prepare_assets,
        storage::GpuShaderBuffer, texture::GpuImage,
    };
    render.add_systems(
        Render,
        (
            wait_for_material_assets
                .in_set(RenderSystems::PrepareAssets)
                .after(prepare_assets::<GpuImage>)
                .after(prepare_assets::<GpuShaderBuffer>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoStatic>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoCharacter>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoTerrain>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoSky>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoClouds>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoVista>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoWater>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoFlowingWater>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoLava>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoVfx>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoVfxMesh>>)
                .before(prepare_erased_assets::<MeshMaterial3d<DaoTree>>),
            enable_depth_only_opaque_prepass
                .in_set(RenderSystems::PrepareAssets)
                .after(prepare_erased_assets::<MeshMaterial3d<DaoStatic>>)
                .after(prepare_erased_assets::<MeshMaterial3d<DaoCharacter>>),
        ),
    );
}

/// Strips `PrepassFragmentShader` from prepared `DaoStatic` and `DaoCharacter` materials whose
/// resolved `AlphaMode` is `Opaque`, restoring Bevy 0.20's depth-only opaque prepass and shadow
/// batching (`is_depth_only_opaque = true`, `material_bind_group_index = None`).
///
/// Bevy's `Material::prepass_fragment_shader` is type-level (not per-instance), and
/// `MaterialPropertiesExt::prepass_reads_material` treats any registered `PrepassFragmentShader`
/// as requiring the material's bind group in both `Opaque3dPrepass` and `Shadow` passes, splitting
/// every opaque static and character material into its own batch set. Both
/// `dao_static_prepass.wesl` and `dao_character_prepass.wesl` only discard fragments for
/// `AlphaMode::Mask(_)` materials; `AlphaMode::Opaque` materials never discard and produce the
/// exact same depth (and world normal, when `NORMAL_PREPASS` is active) via Bevy's default
/// prepass shader. Keeping `PrepassFragmentShader` on masked instances preserves alpha-tested
/// cutouts and dynamic `Opaque <-> Mask <-> Blend` transitions cleanly.
fn enable_depth_only_opaque_prepass(
    mut prepared_materials: ResMut<bevy::render::erased_render_asset::ErasedRenderAssets<bevy::pbr::PreparedMaterial>>,
) {
    if !prepared_materials.is_changed() {
        return;
    }
    strip_opaque_prepass_fragment_shaders(&mut prepared_materials);
}

fn strip_opaque_prepass_fragment_shaders(
    prepared_materials: &mut bevy::render::erased_render_asset::ErasedRenderAssets<bevy::pbr::PreparedMaterial>,
) {
    use bevy::material::labels::ShaderLabel;
    use bevy::pbr::PrepassFragmentShader;
    use std::any::TypeId;
    use std::sync::Arc;

    let static_type = TypeId::of::<DaoStatic>();
    let character_type = TypeId::of::<DaoCharacter>();
    let prepass_frag = PrepassFragmentShader.intern();
    for (id, prepared) in prepared_materials.iter_mut() {
        let ty = id.type_id();
        if ty != static_type && ty != character_type {
            continue;
        }
        if prepared.properties.alpha_mode != AlphaMode::Opaque {
            continue;
        }
        if !prepared
            .properties
            .shaders
            .iter()
            .any(|(label, _)| *label == prepass_frag)
        {
            continue;
        }
        if let Some(properties) = Arc::get_mut(&mut prepared.properties) {
            properties.shaders.retain(|(label, _)| *label != prepass_frag);
        }
    }
}

#[derive(Clone, Copy)]
struct AsciiIgnoreCase<'a>(&'a str);

impl PartialEq for AsciiIgnoreCase<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(other.0)
    }
}

impl Eq for AsciiIgnoreCase<'_> {}

impl std::hash::Hash for AsciiIgnoreCase<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        for byte in self.0.bytes() {
            state.write_u8(byte.to_ascii_lowercase());
        }
        state.write_u8(0xff);
    }
}

/// The value of each parameter a material object's pass reads, by lower-case name, as
/// `MaterialObject::ApplyParamDefaults` (0x005028C0) leaves them: the object's own where it has one of the pass
/// parameter's kind (the engine keeps one table per kind and asks `Has*Parameter` of that one, the name as written:
/// core's `has_float_parameter` 0x004FF3F0 and its kin), else what the definition's parameter holds unset (`Pass
/// parameter::unset`: a Float its Default or 0, a Vector4f its one group or zeros, an array its groups cut to Size or
/// zeros, a matrix its Default or the identity, a texture its default's name). A parameter of the object the pass does
/// not have is kept as written. Internal parameters, which the engine fills, are left out. The instance's own values,
/// of the pass parameter's name and kind, are over the object's (`ApplyPassParameters` 0x004F3340, which asks the
/// instance first, 0x004F339A; core's `apply_pass_parameters`).
pub fn parameter_values(
    pass: &[paragon_assets::PassParameter],
    object: &[paragon_assets::MaoParameter],
    instance: &[paragon_assets::MaoParameter],
) -> bevy::platform::collections::HashMap<String, String> {
    let mut values = bevy::platform::collections::HashMap::with_capacity(object.len() + pass.len());
    for p in object {
        values.insert(p.name.to_ascii_lowercase(), p.value.clone());
    }
    let mut filled = std::collections::HashSet::with_capacity(pass.len());
    for p in pass.iter().filter(|p| !p.internal) {
        // `pass` is in the order `ApplyMaterialDefaults` 0x00502BB0 visits (the last semantic's last pass first): a
        // name of a kind is filled at its first visit, and the object has it from then on (0x00502C84).
        let first = filled.insert((p.name.as_str(), AsciiIgnoreCase(&p.kind)));
        if first && !p.unset.is_empty() {
            let own = paragon_core::rendering::material_instance::has_float_parameter(
                object
                    .iter()
                    .filter(|o| o.kind.eq_ignore_ascii_case(&p.kind))
                    .map(|o| o.name.as_str()),
                &p.name,
            );
            if !own {
                values.insert(p.name.to_ascii_lowercase(), p.unset.clone());
            }
        }
    }
    if !instance.is_empty() {
        let provided = paragon_core::rendering::material_instance::apply_pass_parameters(
            true,
            pass,
            |p| {
                instance
                    .iter()
                    .find(|i| i.name.eq_ignore_ascii_case(&p.name) && i.kind.eq_ignore_ascii_case(&p.kind))
                    .map(|i| Some(i.value.as_str()))
            },
            |p| values.contains_key(&p.name.to_ascii_lowercase()).then_some(None),
        );
        let mut resolved = std::collections::HashSet::with_capacity(provided.len());
        for (p, value) in provided.into_iter().rev() {
            if resolved.insert(AsciiIgnoreCase(&p.name))
                && let Some(value) = value
            {
                let key = p.name.to_ascii_lowercase();
                if let Some(existing) = values.get_mut(&key) {
                    existing.clear();
                    existing.push_str(value);
                } else {
                    values.insert(key, value.to_owned());
                }
            }
        }
    }
    values
}

/// The textures a material's definition names as defaults ("Default_black", "Default_FlatNM",
/// "Default_SpecularMask"), for a material object that leaves a slot empty.
#[derive(Resource, Clone)]
pub struct DefaultTextures {
    /// default_black.dds as the install has it (core textures.erf, 4x4 B8G8R8A8, read 2026-10-24): every texel
    /// (0, 0, 0, 255). What every .mat's Default_Black (any case) is: the tint, emissive, heraldry, emotion, tattoo
    /// and decal masks, the lightmap of Static.mat. Not zero alpha (#257).
    pub black: Handle<Image>,
    /// default_blackzero.dds (every texel 0, alpha 0): named by no .mat of the install's materials.erf.
    pub black_zero: Handle<Image>,
    /// Default_Gray50 (default_gray50.dds, 24-bit, every texel 128): Static.mat's relief map.
    pub gray50: Handle<Image>,
    /// Default_White (the distortion modifiers' default): every texel (255, 255, 255, 255).
    pub white: Handle<Image>,
    pub flat_normal: Handle<Image>,
    /// Default_SpecularMask: the engine binds the install's default_specularmask.dds for it (the unmodified
    /// tower's frame captured by Eluvian's frame_capture, 2026-10-23: smpSpecularMask on the apprentice robe's
    /// ArmourSkinTint draw, whose .mao names none, and on the rugs' Static1 draws), every texel of which is
    /// (0, 0, 0, 12): no highlight colour of its own, and an exponent of 12/255 x 255 + 1 = 13.
    pub specular_mask: Handle<Image>,
    /// A cube of black, for an object with no probe's cube: no reflection.
    pub black_cube: Handle<Image>,
    /// Default_Missing, default_missing.dds as the install has it (32x32, read 2026-10-24): flat grey, texels
    /// (128, 128, 128, 255) (DAOLib dev/CHARACTERS.md "A model's level of detail", 9dfe1ce): the default of every
    /// .mat's diffuse, HairAlpha.mat's packed texture and tint noise (as uh_har_h01a_l3 names none), the terrain's
    /// palette, the vistas' lightmap.
    pub missing: Handle<Image>,
    /// A 1 x 1 x 1 volume of white, `smpGore` where the install's gore_default.dds does not read: no blood anywhere.
    pub gore: Handle<Image>,
}

impl DefaultTextures {
    /// The texture a .mat parameter's default names (`Default_Black`, any case), where it is one of the install's
    /// default_*.dds this resource holds.
    pub fn named(&self, name: &str) -> Option<&Handle<Image>> {
        let trimmed = name.trim();
        let bytes = trimmed.as_bytes();
        if bytes.len() < 13 || !bytes[..8].eq_ignore_ascii_case(b"default_") {
            return None;
        }
        let rest = &trimmed[8..];
        Some(if rest.eq_ignore_ascii_case("black") {
            &self.black
        } else if rest.eq_ignore_ascii_case("blackzero") {
            &self.black_zero
        } else if rest.eq_ignore_ascii_case("white") {
            &self.white
        } else if rest.eq_ignore_ascii_case("missing") {
            &self.missing
        } else if rest.eq_ignore_ascii_case("flatnm") {
            &self.flat_normal
        } else if rest.eq_ignore_ascii_case("specularmask") {
            &self.specular_mask
        } else if rest.eq_ignore_ascii_case("gray50") {
            &self.gray50
        } else {
            return None;
        })
    }
}

/// A texture one texel wide and high, of `layers` layers, every texel `texel`.
fn filled(layers: u32, dimension: TextureDimension, texel: &[u8], format: TextureFormat) -> Image {
    let size = Extent3d {
        width: 1,
        height: 1,
        depth_or_array_layers: layers,
    };
    Image::new_fill(size, dimension, texel, format, RenderAssetUsages::RENDER_WORLD)
}

fn make_defaults(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut black_cube = filled(6, TextureDimension::D2, &[0, 0, 0, 255], TextureFormat::Rgba8Unorm);
    black_cube.texture_view_descriptor = Some(bevy::render::render_resource::TextureViewDescriptor {
        dimension: Some(bevy::render::render_resource::TextureViewDimension::Cube),
        ..default()
    });
    let black_cube = images.add(black_cube);
    let gore = images.add(filled(1, TextureDimension::D3, &[255], TextureFormat::R8Unorm));
    let missing = images.add(filled(
        1,
        TextureDimension::D2,
        &[128, 128, 128, 255],
        TextureFormat::Rgba8UnormSrgb,
    ));
    let mut one = |rgba: [u8; 4]| images.add(filled(1, TextureDimension::D2, &rgba, TextureFormat::Rgba8Unorm));
    commands.insert_resource(DefaultTextures {
        gore,
        black_cube,
        black: one([0, 0, 0, 255]),
        black_zero: one([0, 0, 0, 0]),
        gray50: one([128, 128, 128, 255]),
        white: one([255, 255, 255, 255]),
        missing,
        // default_flatnm.dds, DXT5 (one block, read 2026-10-24): alpha 127 (x), the colour block's 2/3 point (126, 127,
        // 126) (y in green): the normal straight out.
        flat_normal: one([126, 127, 126, 127]),
        specular_mask: one([0, 0, 0, 12]),
    });
}

/// Reads a material object's "x y z w" vector parameter ([`paragon_core::rendering::material_instance::vector`]).
pub fn vector(value: &str) -> Option<Vec4> {
    paragon_core::rendering::material_instance::vector(value).map(Vec4::from_array)
}

/// The draw state of a pass by its state file's name ("Clouds.sta"): the file over DefaultState.sta mapped
/// (`state::draw`), or Direct3D's defaults where the install has no such file.
pub fn pass_draw(definitions: &paragon_assets::Materials, file: &str) -> Draw {
    definitions.state(file).map_or_else(
        || {
            crate::render::state::draw(&paragon_assets::RenderState {
                device: [None; paragon_assets::STATE_COUNT],
                samplers: [[None; paragon_assets::SAMPLER_STATE_COUNT]; paragon_assets::SAMPLER_STAGES],
            })
        },
        |state| crate::render::state::draw(&state),
    )
}

#[cfg(test)]
mod shader_tests {
    use std::path::PathBuf;

    #[test]
    #[ignore = "requires a graphics adapter for material layouts"]
    fn delegated_draw_layouts_match_derived_bindings() {
        use super::{effects::*, terrain::*, water::*};
        use bevy::render::{
            render_resource::AsBindGroup,
            renderer::{RenderDevice, initialize_renderer},
            settings::Backends,
        };

        fn compare<M: AsBindGroup<Data = super::Draw>, B: AsBindGroup>(device: &RenderDevice) {
            for force in [false, true] {
                assert_eq!(
                    M::bind_group_layout_entries(device, force),
                    B::bind_group_layout_entries(device, force)
                );
            }
        }
        let device = bevy::tasks::block_on(initialize_renderer(Backends::all(), None, &Default::default())).0;
        compare::<DaoVfx, DaoVfxBindings>(&device);
        compare::<DaoVfxMesh, DaoVfxMeshBindings>(&device);
        compare::<DaoTerrain, DaoTerrainBindings>(&device);
        compare::<DaoVista, DaoVistaBindings>(&device);
        compare::<DaoWater, DaoWaterBindings>(&device);
        compare::<DaoFlowingWater, DaoFlowingWaterBindings>(&device);
    }

    /// Our shaders (src/render/shaders/*.wesl): each one's path and text.
    fn shaders() -> Vec<(PathBuf, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/render/shaders");
        std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|e| e == "wesl"))
            .map(|path| {
                let text = std::fs::read_to_string(&path).unwrap();
                (path, text)
            })
            .collect()
    }

    /// Every shader of ours parses as WESL (the WGSL with imports Bevy compiles them as), with no GPU: a syntax slip in
    /// a shader would otherwise show only when its family first draws. Names and types are not checked; wgpu does that.
    #[test]
    fn every_shader_of_ours_parses() {
        let shaders = shaders();
        assert!(shaders.iter().any(|(path, _)| path.ends_with("dao_common.wesl")));
        let mut bad = Vec::new();
        for (path, text) in shaders {
            if let Err(e) = wgsl_parse::parse_str(&text) {
                bad.push(format!("{}: {e}", path.file_name().unwrap().to_string_lossy()));
            }
        }
        assert!(bad.is_empty(), "shaders that do not parse: {bad:#?}");
    }

    /// Exercise Bevy's real WESL linker with the embedded module path and all shared helpers.
    #[test]
    fn common_library_resolves_and_links() {
        use bevy::asset::Assets;
        use bevy::shader::{Shader, ShaderCache, ShaderCacheSource};

        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        let library = Shader::from_wesl(
            include_str!("shaders/dao_common.wesl"),
            "embedded://paragon_engine/render/shaders/dao_common.wesl",
        );
        let library_id = shaders.add(library.clone()).id();
        cache.set_shader(library_id, library);
        let caller = Shader::from_wesl(
            r#"
import paragon_engine::render::shaders::dao_common::{PI, Lit, blinn_phong_light, half_lambert_squared, probe_irradiance, apply_fog, apply_scene_fog, SceneFog, lamp_falloff, alpha_test_discard, unpack_dx9_normal, tint_divide, game_axes, dao_relief_factor, dao_calmed_exponent};

@fragment
fn fragment() -> @location(0) vec4<f32> {
    let n = unpack_dx9_normal(vec4<f32>(0.5));
    let relief = dao_relief_factor(n, n, vec3<f32>(0.0, -1.0, 0.0), true);
    let exp_calmed = dao_calmed_exponent(32.0, n);
    let lit: Lit = blinn_phong_light(n, n, n, vec3<f32>(1.0), exp_calmed + PI);
    let probe = probe_irradiance(array<vec4<f32>, 12>(), vec4<f32>(n, 1.0)) * relief;
    let diffuse = lit.diffuse * half_lambert_squared(1.0) * lamp_falloff(n, 2.0);
    let tinted = tint_divide(diffuse + lit.specular + probe, vec4<f32>(0.0));
    let fog = SceneFog(vec4<f32>(0.0), vec4<f32>(0.0));
    let colour = apply_scene_fog(apply_fog(tinted, game_axes(n), vec4<f32>(0.0), vec4<f32>(0.0)), game_axes(n), fog);
    if (alpha_test_discard(1.0, vec4<f32>(33.0, 0.0, 1.0, 0.0))) { discard; }
    return vec4<f32>(colour, 1.0);
}
"#,
            "shaders/common_caller.wesl",
        );
        let caller_id = shaders.add(caller.clone()).id();
        cache.set_shader(caller_id, caller);
        for relief in [false, true] {
            let compiled = cache
                .get(
                    0,
                    caller_id,
                    &[bevy::shader::ShaderDefVal::Bool("ENHANCED_RELIEF".into(), relief)],
                )
                .unwrap();
            assert!(compiled.contains("fn fragment"));
            wgsl_parse::parse_str(&compiled).unwrap();
        }
    }

    fn fragment_cache() -> (
        bevy::shader::ShaderCache<String, ()>,
        bevy::asset::Assets<bevy::shader::Shader>,
    ) {
        use bevy::asset::Assets;
        use bevy::shader::{Shader, ShaderCache, ShaderCacheSource};

        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        // The fragment's inputs and view bindings are normally provided by Bevy's mesh pipeline.
        for (path, source) in [
            (
                "embedded://bevy_pbr/render/forward_io.wesl",
                r#"struct VertexOutput {
                    @builtin(position) position: vec4<f32>,
                    @location(0) world_position: vec4<f32>,
                    @location(1) world_normal: vec3<f32>,
                    @location(2) uv: vec2<f32>,
                    @location(3) uv_b: vec2<f32>,
                    @location(4) world_tangent: vec4<f32>,
                    @location(6) @interpolate(flat) instance_index: u32,
                };"#,
            ),
            (
                "embedded://bevy_pbr/prepass/io.wesl",
                r#"struct VertexOutput {
                    @builtin(position) position: vec4<f32>,
                    @if(VERTEX_UVS_A) @location(0) uv: vec2<f32>,
                    @location(2) world_normal: vec3<f32>,
                    @location(4) world_position: vec4<f32>,
                    @location(6) unclipped_depth: f32,
                    @if(BINDLESS) @location(7) @interpolate(flat) instance_index: u32,
                };
                struct FragmentOutput {
                    @location(0) normal: vec4<f32>,
                    @builtin(frag_depth) frag_depth: f32,
                };"#,
            ),
            (
                "embedded://bevy_render/bindless.wesl",
                r#"enable wgpu_binding_array;
                   @group(constants::MATERIAL_BIND_GROUP) @binding(1) var bindless_samplers_filtering: binding_array<sampler>;
                   @group(constants::MATERIAL_BIND_GROUP) @binding(5) var bindless_textures_2d: binding_array<texture_2d<f32>>;"#,
            ),
            (
                "embedded://bevy_pbr/render/mesh_bindings.wesl",
                r#"struct Mesh { material_and_lightmap_bind_group_slot: u32 };
                   @group(2) @binding(0) var<storage> mesh: array<Mesh>;"#,
            ),
            (
                "embedded://bevy_pbr/render/mesh_functions.wesl",
                r#"fn get_tag(instance: u32) -> u32 { return instance; }
                   fn get_world_from_local(_instance: u32) -> mat4x4<f32> { return mat4x4<f32>(); }
                   fn mesh_normal_local_to_world(n: vec3<f32>, _instance: u32) -> vec3<f32> { return n; }
                   fn mesh_tangent_local_to_world(_m: mat4x4<f32>, t: vec4<f32>, _instance: u32) -> vec4<f32> { return t; }"#,
            ),
            (
                "embedded://bevy_render/view.wesl",
                r#"struct View {
                    clip_from_world: mat4x4<f32>,
                    world_from_view: mat4x4<f32>,
                    view_from_world: mat4x4<f32>,
                    world_position: vec3<f32>,
                };"#,
            ),
            (
                "embedded://bevy_render/globals.wesl",
                "struct Globals { time: f32, delta_time: f32, frame_count: u32 };",
            ),
            (
                "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
                r#"import bevy_render::{view::View, globals::Globals};
                   @group(0) @binding(0) var<uniform> view: View;
                   @group(0) @binding(1) var<uniform> lights: vec4<f32>;
                   @group(0) @binding(11) var<uniform> globals: Globals;"#,
            ),
            (
                "embedded://paragon_engine/render/shaders/dao_shadow.wesl",
                r#"fn sun_shadow_biased_fallback(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>, f: f32) -> f32 { return f; }
                   fn sun_shadow_biased(p: vec3<f32>, g: vec3<f32>, l: vec3<f32>) -> f32 { return 1.0; }
                   fn sun_shadow_taps(p: vec3<f32>, fast: bool) -> f32 { return 1.0; }
                   fn sun_shadow_foliage(p: vec3<f32>) -> f32 { return 1.0; }
                   fn sun_shadow_replaces_baked() -> bool { return false; }
                   fn sun_shadow_prefiltered(p: vec3<f32>, t: texture_2d<f32>, s: sampler) -> f32 { return 1.0; }
                   fn sun_shadow_to_light() -> vec3<f32> { return vec3<f32>(0.0, 1.0, 0.0); }
                   fn point_light_shadow(p: vec3<f32>, g: vec3<f32>, lp: vec3<f32>) -> f32 { return 1.0; }"#,
            ),
            (
                "embedded://paragon_engine/render/shaders/dao_ssr.wesl",
                r#"struct WaterRefraction { colour: vec3<f32>, shore_fade: f32, has_scene: f32, depth: f32 };
                   fn bevy_axes(v: vec3<f32>) -> vec3<f32> { return v; }
                   fn water_ssr_reflection(_wp: vec3<f32>, _r: vec3<f32>, _pos: vec4<f32>, _t: texture_2d<f32>, _s: sampler) -> vec4<f32> { return vec4<f32>(0.0); }
                   fn water_refraction_and_shore(_wp: vec3<f32>, _w: vec3<f32>, _pos: vec4<f32>, _t: texture_2d<f32>, _s: sampler) -> WaterRefraction { return WaterRefraction(vec3<f32>(0.0), 1.0, 0.0, 100.0); }"#,
            ),
            (
                "embedded://paragon_engine/render/shaders/dao_common.wesl",
                include_str!("shaders/dao_common.wesl"),
            ),
        ] {
            let shader = Shader::from_wesl(source, path);
            cache.set_shader(shaders.add(shader.clone()).id(), shader);
        }
        (cache, shaders)
    }

    #[test]
    fn cutout_prepasses_validate_all_binding_coverage_uv_and_output_modes() {
        use bevy::shader::{Shader, ShaderDefVal};
        use naga::valid::{Capabilities, ValidationFlags, Validator};

        let (mut cache, mut shaders) = fragment_cache();
        for (family, source) in [
            ("character", include_str!("shaders/dao_character_prepass.wesl")),
            ("static", include_str!("shaders/dao_static_prepass.wesl")),
        ] {
            let shader = Shader::from_wesl(
                source,
                format!("embedded://paragon_engine/render/shaders/dao_{family}_prepass.wesl"),
            );
            let id = shaders.add(shader.clone()).id();
            cache.set_shader(id, shader);
            for bindless in [false, true] {
                let caps = if bindless {
                    Capabilities::TEXTURE_AND_SAMPLER_BINDING_ARRAY
                        | Capabilities::TEXTURE_AND_SAMPLER_BINDING_ARRAY_NON_UNIFORM_INDEXING
                } else {
                    Capabilities::empty()
                };
                for a2c in [false, true] {
                    for uv in [false, true] {
                        for output in [false, true] {
                            let defs = [
                                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                                ShaderDefVal::Bool("BINDLESS".into(), bindless),
                                ShaderDefVal::Bool("A2C_PREPASS_CORE".into(), a2c),
                                ShaderDefVal::Bool("VERTEX_UVS_A".into(), uv),
                                ShaderDefVal::Bool("PREPASS_FRAGMENT".into(), output),
                                ShaderDefVal::Bool("NORMAL_PREPASS".into(), output),
                                ShaderDefVal::Bool("UNCLIPPED_DEPTH_ORTHO_EMULATION".into(), output),
                            ];
                            let wgsl = cache
                                .get(0, id, &defs)
                                .unwrap_or_else(|e| panic!("{family} {defs:?}: {e:?}"));
                            let module = naga::front::wgsl::parse_str(&wgsl)
                                .unwrap_or_else(|e| panic!("{family} {defs:?}: {}", e.emit_to_string(&wgsl)));
                            Validator::new(ValidationFlags::all(), caps)
                                .validate(&module)
                                .unwrap_or_else(|e| panic!("{family} {defs:?}: {}", e.emit_to_string(&wgsl)));
                            assert_eq!(module.entry_points[0].function.result.is_some(), output);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn fragments_link_and_validate_with_read_only_storage() {
        use bevy::shader::{Shader, ShaderDefVal};
        let (mut cache, mut shaders) = fragment_cache();
        for relief in [false, true] {
            for (path, source, storage_bindings) in [
                (
                    "embedded://paragon_engine/render/shaders/dao_static.wesl",
                    include_str!("shaders/dao_static.wesl"),
                    &[15u32, 16, 17, 18, 19][..],
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_static_prepass.wesl",
                    include_str!("shaders/dao_static_prepass.wesl"),
                    &[][..],
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_terrain.wesl",
                    include_str!("shaders/dao_terrain.wesl"),
                    &[16u32, 17, 40][..],
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_vista.wesl",
                    include_str!("shaders/dao_vista.wesl"),
                    &[40u32][..],
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_water.wesl",
                    include_str!("shaders/dao_water.wesl"),
                    &[40u32][..],
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_flowing_water.wesl",
                    include_str!("shaders/dao_flowing_water.wesl"),
                    &[40u32][..],
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_character.wesl",
                    include_str!("shaders/dao_character.wesl"),
                    &[31u32, 32, 33][..],
                ),
                (
                    "embedded://paragon_engine/render/shaders/dao_character_prepass.wesl",
                    include_str!("shaders/dao_character_prepass.wesl"),
                    &[][..],
                ),
            ] {
                let shader = Shader::from_wesl(source, path);
                let id = shaders.add(shader.clone()).id();
                cache.set_shader(id, shader);
                let wgsl = cache
                    .get(
                        0,
                        id,
                        &[
                            ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                            ShaderDefVal::Bool("ENHANCED_RELIEF".into(), relief),
                        ],
                    )
                    .unwrap();
                let module = naga::front::wgsl::parse_str(&wgsl)
                    .unwrap_or_else(|error| panic!("{}", error.emit_to_string(&wgsl)));
                let info = naga::valid::Validator::new(
                    naga::valid::ValidationFlags::all(),
                    naga::valid::Capabilities::empty(),
                )
                .validate(&module)
                .unwrap();

                for &binding in storage_bindings {
                    assert!(module.global_variables.iter().any(|(_, var)| {
                        var.binding == Some(naga::ResourceBinding { group: 3, binding })
                            && var.space
                                == naga::AddressSpace::Storage {
                                    access: naga::StorageAccess::LOAD,
                                }
                    }));
                }

                let spirv =
                    naga::back::spv::write_vec(&module, &info, &naga::back::spv::Options::default(), None).unwrap();
                assert_eq!(spirv[0], 0x0723_0203);
                let (_, translation) = naga::back::msl::write_string(
                    &module,
                    &info,
                    &naga::back::msl::Options::default(),
                    &Default::default(),
                )
                .unwrap();
                assert_eq!(translation.entry_point_names.len(), 1);
                assert!(translation.entry_point_names[0].is_ok());
            }
        }

        let tree_shader = Shader::from_wesl(
            include_str!("shaders/dao_tree.wesl"),
            "embedded://paragon_engine/render/shaders/dao_tree.wesl",
        );
        let tree_id = shaders.add(tree_shader.clone()).id();
        cache.set_shader(tree_id, tree_shader);
        for (prepass, prepass_fragment, leaf_mesh) in [
            (false, false, false),
            (false, false, true),
            (true, false, false),
            (true, false, true),
            (true, true, false),
            (true, true, true),
        ] {
            let mut defs = vec![ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3)];
            if prepass {
                defs.push(ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true));
            }
            if prepass_fragment {
                defs.push(ShaderDefVal::Bool("PREPASS_FRAGMENT".into(), true));
                defs.push(ShaderDefVal::Bool("NORMAL_PREPASS".into(), true));
                defs.push(ShaderDefVal::Bool("UNCLIPPED_DEPTH_ORTHO_EMULATION".into(), true));
            }
            if leaf_mesh {
                defs.push(ShaderDefVal::Bool("LEAF_MESH".into(), true));
            }
            let wgsl = cache.get(0, tree_id, &defs).unwrap();
            let module =
                naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|error| panic!("{}", error.emit_to_string(&wgsl)));
            let info =
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                    .validate(&module)
                    .unwrap();
            if prepass {
                // Prepass must bind Globals at @group(0) @binding(1), never main-pass @binding(11).
                assert!(
                    !module
                        .global_variables
                        .iter()
                        .any(|(_, var)| { var.binding == Some(naga::ResourceBinding { group: 0, binding: 11 }) })
                );
            } else {
                assert!(module.global_variables.iter().any(|(_, var)| {
                    var.binding == Some(naga::ResourceBinding { group: 3, binding: 40 })
                        && var.space
                            == naga::AddressSpace::Storage {
                                access: naga::StorageAccess::LOAD,
                            }
                }));
            }
            let spirv = naga::back::spv::write_vec(&module, &info, &naga::back::spv::Options::default(), None).unwrap();
            assert_eq!(spirv[0], 0x0723_0203);
            let (_, translation) = naga::back::msl::write_string(
                &module,
                &info,
                &naga::back::msl::Options {
                    lang_version: (2, 1),
                    ..Default::default()
                },
                &Default::default(),
            )
            .unwrap();
            assert_eq!(translation.entry_point_names.len(), 2);
            assert!(translation.entry_point_names.iter().all(Result::is_ok));
        }
    }

    /// `dao_vfx.wesl` links, validates, and translates to SPIR-V and MSL both with and without
    /// `DEPTH_PREPASS` (single-sampled, MSAA, perspective, and orthographic), matching Bevy's
    /// prepass bindings and `view_transformations::depth_ndc_to_view_z`.
    #[test]
    fn dao_vfx_shader_links_and_validates_with_and_without_depth_prepass() {
        use bevy::asset::Assets;
        use bevy::shader::{Shader, ShaderCache, ShaderCacheSource, ShaderDefVal};

        let mut cache = ShaderCache::new((), |_, source, _| match source {
            ShaderCacheSource::Wgsl(wgsl) => Ok(wgsl),
            _ => panic!("expected WGSL"),
        });
        let mut shaders = Assets::<Shader>::default();
        for (path, source) in [
            (
                "embedded://bevy_pbr/render/mesh_view_bindings.wesl",
                r#"struct View {
                    clip_from_view: mat4x4<f32>,
                    view_from_clip: mat4x4<f32>,
                    world_position: vec3<f32>,
                };
                @group(0) @binding(0) var<uniform> view: View;
                @if(MULTISAMPLED && DEPTH_PREPASS)
                @group(0) @binding(18) var depth_prepass_texture: texture_depth_multisampled_2d;
                @if(!MULTISAMPLED && DEPTH_PREPASS)
                @group(0) @binding(18) var depth_prepass_texture: texture_depth_2d;"#,
            ),
            (
                "embedded://bevy_pbr/render/mesh_functions.wesl",
                r#"fn get_world_from_local(instance_index: u32) -> mat4x4<f32> {
                    return mat4x4<f32>();
                }
                fn mesh_position_local_to_clip(world_from_local: mat4x4<f32>, vertex_position: vec4<f32>) -> vec4<f32> {
                    return world_from_local * vertex_position;
                }"#,
            ),
            (
                "embedded://bevy_pbr/prepass/utils.wesl",
                r#"import bevy_pbr::render::mesh_view_bindings as view_bindings;
                @if(DEPTH_PREPASS)
                fn prepass_depth(frag_coord: vec4<f32>, sample_index: u32) -> f32 {
                    @if(MULTISAMPLED)
                    return textureLoad(view_bindings::depth_prepass_texture, vec2<i32>(frag_coord.xy), i32(sample_index));
                    @else
                    return textureLoad(view_bindings::depth_prepass_texture, vec2<i32>(frag_coord.xy), 0);
                }"#,
            ),
            (
                "embedded://bevy_pbr/render/view_transformations.wesl",
                r#"import bevy_pbr::render::mesh_view_bindings as view_bindings;
                fn perspective_camera_near() -> f32 {
                    return view_bindings::view.clip_from_view[3][2];
                }
                fn depth_ndc_to_view_z(ndc_depth: f32) -> f32 {
                @if(VIEW_PROJECTION_PERSPECTIVE)
                    return -perspective_camera_near() / ndc_depth;
                @elif(VIEW_PROJECTION_ORTHOGRAPHIC)
                    return -(view_bindings::view.clip_from_view[3][2] - ndc_depth) / view_bindings::view.clip_from_view[2][2];
                @else {
                    let view_pos = view_bindings::view.view_from_clip * vec4(0.0, 0.0, ndc_depth, 1.0);
                    return view_pos.z / view_pos.w;
                }
                }"#,
            ),
            (
                "embedded://paragon_engine/render/shaders/dao_common.wesl",
                include_str!("shaders/dao_common.wesl"),
            ),
        ] {
            let shader = Shader::from_wesl(source, path);
            cache.set_shader(shaders.add(shader.clone()).id(), shader);
        }

        let vfx = Shader::from_wesl(
            include_str!("shaders/dao_vfx.wesl"),
            "embedded://paragon_engine/render/shaders/dao_vfx.wesl",
        );
        let vfx_id = shaders.add(vfx.clone()).id();
        cache.set_shader(vfx_id, vfx);

        let configs = [
            (false, false, true, false),
            (true, false, true, false),
            (true, true, true, false),
            (true, false, false, true),
        ];
        for (depth_prepass, multisampled, perspective, orthographic) in configs {
            let defs = [
                ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3),
                ShaderDefVal::Bool("DEPTH_PREPASS".into(), depth_prepass),
                ShaderDefVal::Bool("MULTISAMPLED".into(), multisampled),
                ShaderDefVal::Bool("VIEW_PROJECTION_PERSPECTIVE".into(), perspective),
                ShaderDefVal::Bool("VIEW_PROJECTION_ORTHOGRAPHIC".into(), orthographic),
            ];
            let wgsl = cache.get(0, vfx_id, &defs).unwrap();

            assert_eq!(
                wgsl.contains("depth_prepass_texture"),
                depth_prepass,
                "depth_prepass={depth_prepass} multisampled={multisampled}"
            );

            let module =
                naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|error| panic!("{}", error.emit_to_string(&wgsl)));
            let info =
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
                    .validate(&module)
                    .unwrap();
            assert!(module.global_variables.iter().any(|(_, var)| {
                var.binding == Some(naga::ResourceBinding { group: 3, binding: 40 })
                    && var.space
                        == naga::AddressSpace::Storage {
                            access: naga::StorageAccess::LOAD,
                        }
            }));

            let spirv = naga::back::spv::write_vec(&module, &info, &naga::back::spv::Options::default(), None).unwrap();
            assert_eq!(spirv[0], 0x0723_0203);
            let msl_options = naga::back::msl::Options {
                lang_version: (2, 1),
                ..Default::default()
            };
            let (_, translation) =
                naga::back::msl::write_string(&module, &info, &msl_options, &Default::default()).unwrap();
            assert_eq!(translation.entry_point_names.len(), 2);
            assert!(translation.entry_point_names.iter().all(Result::is_ok));
        }

        // Also validate `dao_vfx_mesh.wesl` with its shared `scene_fog` storage buffer binding.
        let mesh_fn = Shader::from_wesl(
            r#"fn get_world_from_local(instance_index: u32) -> mat4x4<f32> {
                return mat4x4<f32>();
            }
            fn mesh_position_local_to_clip(world_from_local: mat4x4<f32>, vertex_position: vec4<f32>) -> vec4<f32> {
                return world_from_local * vertex_position;
            }
            fn mesh_normal_local_to_world(normal: vec3<f32>, _instance_index: u32) -> vec3<f32> {
                return normal;
            }"#,
            "embedded://bevy_pbr/render/mesh_functions.wesl",
        );
        cache.set_shader(shaders.add(mesh_fn.clone()).id(), mesh_fn);
        let vfx_mesh = Shader::from_wesl(
            include_str!("shaders/dao_vfx_mesh.wesl"),
            "embedded://paragon_engine/render/shaders/dao_vfx_mesh.wesl",
        );
        let vfx_mesh_id = shaders.add(vfx_mesh.clone()).id();
        cache.set_shader(vfx_mesh_id, vfx_mesh);
        let wgsl = cache
            .get(0, vfx_mesh_id, &[ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), 3)])
            .unwrap();
        let module =
            naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|error| panic!("{}", error.emit_to_string(&wgsl)));
        let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .unwrap();
        assert!(module.global_variables.iter().any(|(_, var)| {
            var.binding == Some(naga::ResourceBinding { group: 3, binding: 40 })
                && var.space
                    == naga::AddressSpace::Storage {
                        access: naga::StorageAccess::LOAD,
                    }
        }));
        let spirv = naga::back::spv::write_vec(&module, &info, &naga::back::spv::Options::default(), None).unwrap();
        assert_eq!(spirv[0], 0x0723_0203);
        let msl_options = naga::back::msl::Options {
            lang_version: (2, 1),
            ..Default::default()
        };
        let (_, translation) =
            naga::back::msl::write_string(&module, &info, &msl_options, &Default::default()).unwrap();
        assert_eq!(translation.entry_point_names.len(), 2);
        assert!(translation.entry_point_names.iter().all(Result::is_ok));
    }

    /// A shader's `import paragon_engine::<path>::<module>::<item>` is the embedded file `src/<path>/<module>.wesl`
    /// (`embedded_asset!` keys each by its place under src/): a file moved without its importers fixed leaves the
    /// family that imports it uncompiled and its meshes undrawn (the rooms after #350's move), which nothing else
    /// checks.
    #[test]
    fn every_shader_import_of_ours_names_a_shader_there_is() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        for (path, text) in shaders() {
            for line in text.lines() {
                let Some(import) = line.trim().strip_prefix("import paragon_engine::") else {
                    continue;
                };
                // The path up to the item: the last segment, or a `{...}` list of items, is not part of the file's.
                let module = import
                    .split_once("::{")
                    .or_else(|| import.rsplit_once("::"))
                    .map_or("", |(module, _)| module);
                let file = module
                    .split("::")
                    .fold(src.clone(), |p, s| p.join(s))
                    .with_extension("wesl");
                if !file.exists() {
                    missing.push(format!(
                        "{}: paragon::{import}",
                        path.file_name().unwrap().to_string_lossy()
                    ));
                }
            }
        }
        assert!(missing.is_empty(), "shader imports naming no shader: {missing:?}");
    }
}

#[cfg(test)]
mod parameter_tests {
    use super::parameter_values;
    use paragon_assets::{MaoParameter, PassParameter};

    fn pass(name: &str, kind: &str, unset: &str) -> PassParameter {
        PassParameter {
            name: name.into(),
            kind: kind.into(),
            default: String::new(),
            unset: unset.into(),
            internal: false,
            sampler: None,
        }
    }

    fn object(name: &str, kind: &str, value: &str) -> MaoParameter {
        MaoParameter {
            kind: kind.into(),
            name: name.into(),
            value: value.into(),
        }
    }

    /// ApplyParamDefaults (0x005028C0): a parameter the object has in the table of its kind (HasFloatParameter
    /// 0x004FF3F0, HasVector4Parameter 0x004FF370) is set to nothing (0x0050299E, 0x005029FA): the object's value is
    /// kept.
    #[test]
    fn apply_param_defaults_0x005028c0_an_objects_own_value_of_the_kind_is_kept() {
        let pass = [pass("mml_fA", "Float", "0.5"), pass("mml_vB", "Vector4f", "0 0 0 0")];
        let given = [object("mml_fA", "Float", "2"), object("mml_vB", "Vector4f", "1 2 3 4")];
        let values = parameter_values(&pass, &given, &[]);
        assert_eq!(values["mml_fa"], "2");
        assert_eq!(values["mml_vb"], "1 2 3 4");
    }

    /// ApplyMaterialDefaults (0x00502BB0): an object whose flag is clear returns before the walk (0x00502BDE), so it
    /// holds only its own parameters. Its material has no technique, so no pass parameters reach here.
    #[test]
    fn apply_material_defaults_0x00502bb0_an_invalid_object_holds_only_its_own_parameters() {
        let values = parameter_values(&[], &[object("mml_fA", "Float", "2")], &[]);
        assert_eq!(values.len(), 1);
        assert_eq!(values["mml_fa"], "2");
    }

    /// ApplyMaterialDefaults (0x00502BB0) gives every semantic's passes to ApplyParamDefaults (0x00502C84), not only
    /// the pass the object draws with: each parameter the walk hands over that the object lacks is filled, of whatever
    /// kind, beside the object's own.
    #[test]
    fn apply_material_defaults_0x00502bb0_every_parameter_of_the_walk_is_filled() {
        let walk = [
            pass("mml_fDrawn", "Float", "0.5"),
            pass("mml_vOtherSemantic", "Vector4f", "1 2 3 4"),
            pass("mml_tOtherPass", "Texture", "Default_Missing"),
        ];
        let values = parameter_values(&walk, &[object("mml_fOwn", "Float", "2")], &[]);
        assert_eq!(values["mml_fdrawn"], "0.5");
        assert_eq!(values["mml_vothersemantic"], "1 2 3 4");
        assert_eq!(values["mml_totherpass"], "Default_Missing");
        assert_eq!(values["mml_fown"], "2");
    }

    /// ApplyMaterialDefaults (0x00502BB0) visits the last semantic's last pass first (0x00502C14, 0x00502C5B), and
    /// ApplyParamDefaults (0x005028C0) fills a name of a kind only where the object lacks it: the first visit's default
    /// holds, and a later pass's of the same name and kind sets nothing.
    #[test]
    fn apply_material_defaults_0x00502bb0_the_first_visit_of_a_name_and_kind_wins() {
        let walk = [pass("mml_fA", "Float", "0.5"), pass("mml_fA", "Float", "9")];
        let values = parameter_values(&walk, &[], &[]);
        assert_eq!(values["mml_fa"], "0.5");
    }

    /// ApplyParamDefaults (0x005028C0) asks only the table of the parameter's own kind: an object's value of another
    /// kind under the same name is another table's, so the definition's unset value is set (0x005015D0 for a Vector4f).
    #[test]
    fn apply_param_defaults_0x005028c0_a_value_of_another_kind_does_not_count() {
        let pass = [pass("mml_vB", "Vector4f", "0 0 0 0")];
        let values = parameter_values(&pass, &[object("mml_vB", "Float", "7")], &[]);
        assert_eq!(values["mml_vb"], "0 0 0 0");
    }

    /// ApplyParamDefaults asks HasFloatParameter (0x004FF3F0) by the definition's name as written: an object's
    /// parameter differing from it only in case is another name, so the definition's unset value holds.
    #[test]
    fn an_objects_value_in_another_case_is_not_the_definitions_parameter() {
        let pass = [pass("mml_fA", "Float", "0.5")];
        let values = parameter_values(&pass, &[object("mml_fa", "Float", "2")], &[]);
        assert_eq!(values["mml_fa"], "0.5");
    }

    /// A parameter the object leaves out holds the definition's unset value; one the pass has not is kept as written;
    /// an internal one is left out, and a pass parameter with nothing unset adds nothing.
    #[test]
    fn what_the_object_leaves_out_is_the_definitions() {
        let mut internal = pass("mml_mWorld", "Matrix4x4f", "");
        internal.internal = true;
        let pass = [pass("mml_fA", "Float", "0"), pass("mml_tX", "Texture", ""), internal];
        let values = parameter_values(&pass, &[object("extra", "Float", "3")], &[]);
        assert_eq!(values["mml_fa"], "0");
        assert_eq!(values["extra"], "3");
        assert!(!values.contains_key("mml_tx") && !values.contains_key("mml_mworld"));
    }

    #[test]
    fn instance_parameters_override_object_and_preserve_later_pass_precedence() {
        let pass = [
            pass("mml_fA", "Float", "0.5"),
            pass("mml_vB", "Vector4f", "0 0 0 0"),
            pass("mml_fA", "Vector4f", ""),
        ];
        let given = [object("mml_fA", "Float", "2"), object("mml_vB", "Vector4f", "1 2 3 4")];
        let inst = [object("mml_fa", "FLOAT", "9"), object("mml_vb", "vector4f", "5 6 7 8")];
        let values = parameter_values(&pass, &given, &inst);
        // The later Vector4f pass entry has no instance override, so it falls back to the existing lower-case entry.
        assert_eq!(values["mml_fa"], "2");
        assert_eq!(values["mml_vb"], "5 6 7 8");
    }

    #[test]
    fn default_textures_named_matches_case_insensitively_without_false_positives() {
        let mut images = bevy::asset::Assets::<bevy::image::Image>::default();
        let mut one = |v: u8| {
            images.add(super::filled(
                1,
                bevy::render::render_resource::TextureDimension::D2,
                &[v, v, v, 255],
                bevy::render::render_resource::TextureFormat::Rgba8Unorm,
            ))
        };
        let defaults = super::DefaultTextures {
            black: one(0),
            black_zero: one(1),
            gray50: one(2),
            white: one(3),
            flat_normal: one(4),
            specular_mask: one(5),
            black_cube: one(6),
            missing: one(7),
            gore: one(8),
        };
        assert_eq!(defaults.named("  Default_Black "), Some(&defaults.black));
        assert_eq!(defaults.named("DEFAULT_BLACKZERO"), Some(&defaults.black_zero));
        assert_eq!(defaults.named("default_white"), Some(&defaults.white));
        assert_eq!(defaults.named("Default_Missing"), Some(&defaults.missing));
        assert_eq!(defaults.named("Default_FlatNM"), Some(&defaults.flat_normal));
        assert_eq!(defaults.named("Default_SpecularMask"), Some(&defaults.specular_mask));
        assert_eq!(defaults.named("default_gray50"), Some(&defaults.gray50));
        assert_eq!(defaults.named("short"), None);
        assert_eq!(defaults.named("default_unknown"), None);
        assert_eq!(defaults.named("custom_black"), None);
    }

    #[test]
    fn opaque_static_and_character_materials_use_depth_only_prepass_while_masked_keep_discard_shader() {
        use super::{DaoCharacter, DaoStatic, DaoTree, enable_depth_only_opaque_prepass};
        use bevy::asset::{Assets, Handle};
        use bevy::material::MaterialProperties;
        use bevy::pbr::{MaterialFragmentShader, PreparedMaterial, PrepassFragmentShader, PrepassVertexShader};
        use bevy::prelude::{AlphaMode, App, Update};
        use bevy::render::erased_render_asset::ErasedRenderAssets;
        use bevy::shader::Shader;
        use std::sync::Arc;

        // Matches `bevy_pbr::material::MaterialPropertiesExt::prepass_reads_material`.
        let prepass_reads_material = |props: &MaterialProperties| {
            props.get_shader(PrepassVertexShader).is_some() || props.get_shader(PrepassFragmentShader).is_some()
        };

        let mut shaders = Assets::<Shader>::default();
        let main_frag = shaders.add(Shader::from_wgsl("", "main_frag.wgsl"));
        let prepass_frag = shaders.add(Shader::from_wgsl("", "prepass_frag.wgsl"));
        let prepass_vert = shaders.add(Shader::from_wgsl("", "prepass_vert.wgsl"));

        let prepared = |alpha_mode: AlphaMode, with_vert: bool| {
            let mut properties = MaterialProperties {
                alpha_mode,
                ..Default::default()
            };
            properties.add_shader(MaterialFragmentShader, main_frag.clone());
            properties.add_shader(PrepassFragmentShader, prepass_frag.clone());
            if with_vert {
                properties.add_shader(PrepassVertexShader, prepass_vert.clone());
            }
            PreparedMaterial {
                binding: Default::default(),
                properties: Arc::new(properties),
            }
        };

        let statics = Assets::<DaoStatic>::default();
        let characters = Assets::<DaoCharacter>::default();
        let trees = Assets::<DaoTree>::default();
        let static_opaque = statics.reserve_handle().id();
        let static_masked = statics.reserve_handle().id();
        let static_blend = statics.reserve_handle().id();
        let char_opaque = characters.reserve_handle().id();
        let char_masked = characters.reserve_handle().id();
        let tree_opaque = trees.reserve_handle().id();

        let mut app = App::new();
        app.init_resource::<ErasedRenderAssets<PreparedMaterial>>()
            .add_systems(Update, enable_depth_only_opaque_prepass);
        {
            let mut render_materials = app.world_mut().resource_mut::<ErasedRenderAssets<PreparedMaterial>>();
            render_materials.insert(static_opaque, prepared(AlphaMode::Opaque, false));
            render_materials.insert(static_masked, prepared(AlphaMode::Mask(0.3), false));
            render_materials.insert(static_blend, prepared(AlphaMode::Blend, false));
            render_materials.insert(char_opaque, prepared(AlphaMode::Opaque, false));
            render_materials.insert(char_masked, prepared(AlphaMode::Mask(0.5), false));
            render_materials.insert(tree_opaque, prepared(AlphaMode::Opaque, true));
        }

        app.update();

        let render_materials = app.world().resource::<ErasedRenderAssets<PreparedMaterial>>();
        for id in [static_opaque.untyped(), char_opaque.untyped()] {
            let props = &render_materials.get(id).unwrap().properties;
            assert!(
                !prepass_reads_material(props),
                "opaque DaoStatic/DaoCharacter must not read material in prepass/shadows"
            );
            assert_eq!(props.get_shader(MaterialFragmentShader), Some(main_frag.clone()));
            assert_eq!(props.get_shader(PrepassFragmentShader), None);
        }
        for id in [static_masked.untyped(), char_masked.untyped()] {
            let props = &render_materials.get(id).unwrap().properties;
            assert!(
                prepass_reads_material(props),
                "masked DaoStatic/DaoCharacter must keep its custom prepass discard shader"
            );
            assert_eq!(props.get_shader(PrepassFragmentShader), Some(prepass_frag.clone()));
        }
        // Blended materials skip depth prepass; leaving their shaders untouched is safe.
        assert_eq!(
            render_materials
                .get(static_blend)
                .unwrap()
                .properties
                .get_shader(PrepassFragmentShader),
            Some(prepass_frag.clone())
        );
        // DaoTree uses a custom prepass vertex shader for wind sway and must remain untouched.
        let tree_props = &render_materials.get(tree_opaque).unwrap().properties;
        assert!(prepass_reads_material(tree_props));
        assert_eq!(tree_props.get_shader(PrepassVertexShader), Some(prepass_vert.clone()));
        assert_eq!(tree_props.get_shader(PrepassFragmentShader), Some(prepass_frag.clone()));

        // Dynamic alpha mode transition: Mask -> re-prepared as Opaque strips PrepassFragmentShader again.
        app.world_mut()
            .resource_mut::<ErasedRenderAssets<PreparedMaterial>>()
            .insert(static_masked, prepared(AlphaMode::Opaque, false));
        app.update();
        let updated = &app
            .world()
            .resource::<ErasedRenderAssets<PreparedMaterial>>()
            .get(static_masked)
            .unwrap()
            .properties;
        assert!(!prepass_reads_material(updated));

        // Verify DaoStatic::effective_alpha_mode routes opaque vs punch/alpha-test vs blend.
        let base_static = || DaoStatic {
            origin: None,
            params: super::static_mesh::DaoStaticParams::default(),
            instances: Handle::default(),
            decal: Handle::default(),
            lightmap: Handle::default(),
            normal_map: Handle::default(),
            specular_mask: Handle::default(),
            emissive_mask: Handle::default(),
            reflection: Handle::default(),
            relief_map: Handle::default(),
            state: crate::render::state::Draw::opaque(),
            order: 0.0,
            orders: Default::default(),
        };
        assert_eq!(base_static().effective_alpha_mode(), AlphaMode::Opaque);
        let mut punch = base_static();
        punch.params.variant.x = 2.0;
        assert_eq!(punch.effective_alpha_mode(), AlphaMode::Mask(0.3));
        let mut alpha_tested = base_static();
        alpha_tested.state.alpha_test = Some(crate::render::state::AlphaTest {
            function: 30,
            reference: 128,
        });
        assert_eq!(alpha_tested.effective_alpha_mode(), AlphaMode::Mask(0.3));
        let mut blended = base_static();
        blended.state.blend = Some(bevy::render::render_resource::BlendState::ALPHA_BLENDING);
        assert_eq!(blended.effective_alpha_mode(), AlphaMode::Blend);
    }

    #[test]
    fn apply_opaque_no_discard_only_sets_def_on_opaque_main_pass_pipelines() {
        use super::apply_opaque_no_discard;
        use bevy::pbr::MeshPipelineKey;
        use bevy::prelude::*;
        use bevy::render::render_resource::{
            FragmentState, MultisampleState, PrimitiveState, RenderPipelineDescriptor, VertexState,
        };
        use bevy::shader::{Shader, ShaderDefVal};

        let make_desc = |prepass: bool| {
            let mut vertex_defs = Vec::new();
            if prepass {
                vertex_defs.push(ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true));
            }
            RenderPipelineDescriptor {
                label: None,
                layout: Vec::new(),
                immediate_size: 0,
                vertex: VertexState {
                    shader: Handle::<Shader>::default(),
                    shader_defs: vertex_defs,
                    entry_point: None,
                    buffers: Vec::new(),
                    constants: default(),
                },
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState::default(),
                fragment: Some(FragmentState {
                    shader: Handle::<Shader>::default(),
                    shader_defs: Vec::new(),
                    entry_point: None,
                    targets: Vec::new(),
                    constants: default(),
                }),
                zero_initialize_workgroup_memory: false,
            }
        };
        let has_no_discard = |d: &RenderPipelineDescriptor| {
            d.fragment
                .as_ref()
                .unwrap()
                .shader_defs
                .iter()
                .any(|def| matches!(def, ShaderDefVal::Bool(name, true) if name == "NO_DISCARD"))
        };

        let mut opaque = make_desc(false);
        apply_opaque_no_discard(&mut opaque, MeshPipelineKey::BLEND_OPAQUE);
        assert!(has_no_discard(&opaque));

        let mut masked = make_desc(false);
        apply_opaque_no_discard(&mut masked, MeshPipelineKey::MAY_DISCARD);
        assert!(!has_no_discard(&masked));

        let mut blended = make_desc(false);
        apply_opaque_no_discard(&mut blended, MeshPipelineKey::BLEND_ALPHA);
        assert!(!has_no_discard(&blended));

        let mut prepass = make_desc(true);
        apply_opaque_no_discard(&mut prepass, MeshPipelineKey::BLEND_OPAQUE);
        assert!(!has_no_discard(&prepass));
    }

    #[test]
    fn apply_alpha_to_coverage_guards_msaa_cutouts_and_excludes_prepass_shadow_and_blends() {
        use super::apply_alpha_to_coverage;
        use crate::render::state::Draw;
        use bevy::pbr::MeshPipelineKey;
        use bevy::prelude::*;
        use bevy::render::render_resource::{
            BlendState, ColorTargetState, ColorWrites, FragmentState, MultisampleState, PrimitiveState,
            RenderPipelineDescriptor, TextureFormat, VertexState,
        };
        use bevy::shader::{Shader, ShaderDefVal};

        let make_desc = |prepass: bool, samples: u32, with_target: bool| {
            let mut vertex_defs = Vec::new();
            if prepass {
                vertex_defs.push(ShaderDefVal::Bool("PREPASS_PIPELINE".into(), true));
            }
            let targets = if with_target {
                vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })]
            } else {
                Vec::new()
            };
            RenderPipelineDescriptor {
                label: None,
                layout: Vec::new(),
                immediate_size: 0,
                vertex: VertexState {
                    shader: Handle::<Shader>::default(),
                    shader_defs: vertex_defs,
                    entry_point: None,
                    buffers: Vec::new(),
                    constants: default(),
                },
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState {
                    count: samples,
                    ..default()
                },
                fragment: Some(FragmentState {
                    shader: Handle::<Shader>::default(),
                    shader_defs: Vec::new(),
                    entry_point: None,
                    targets,
                    constants: default(),
                }),
                zero_initialize_workgroup_memory: false,
            }
        };
        let has_def = |d: &RenderPipelineDescriptor, key: &str| {
            d.fragment
                .as_ref()
                .unwrap()
                .shader_defs
                .iter()
                .any(|def| matches!(def, ShaderDefVal::Bool(name, true) if name == key))
        };

        // MSAA cutout main pass enables A2C + ALPHA_TO_COVERAGE.
        let mut msaa_cutout = make_desc(false, 4, true);
        apply_alpha_to_coverage(&mut msaa_cutout, MeshPipelineKey::MAY_DISCARD, &Draw::opaque());
        assert!(msaa_cutout.multisample.alpha_to_coverage_enabled);
        assert!(has_def(&msaa_cutout, "ALPHA_TO_COVERAGE"));

        // Single-sampled cutout (MSAA off or shadow map) never enables A2C.
        let mut single = make_desc(false, 1, true);
        apply_alpha_to_coverage(&mut single, MeshPipelineKey::MAY_DISCARD, &Draw::opaque());
        assert!(!single.multisample.alpha_to_coverage_enabled);
        assert!(!has_def(&single, "ALPHA_TO_COVERAGE"));

        // MSAA depth prepass sets A2C_PREPASS_CORE but never enables hardware A2C without colour target.
        let mut msaa_prepass = make_desc(true, 4, false);
        apply_alpha_to_coverage(&mut msaa_prepass, MeshPipelineKey::MAY_DISCARD, &Draw::opaque());
        assert!(!msaa_prepass.multisample.alpha_to_coverage_enabled);
        assert!(has_def(&msaa_prepass, "A2C_PREPASS_CORE"));

        // HairAlpha pass 1 (color_write_mask == 0) and blended passes never enable A2C.
        let mut depth_only = Draw::opaque();
        depth_only.color_write_mask = 0;
        let mut hair_pass1 = make_desc(false, 4, true);
        apply_alpha_to_coverage(&mut hair_pass1, MeshPipelineKey::MAY_DISCARD, &depth_only);
        assert!(!hair_pass1.multisample.alpha_to_coverage_enabled);

        let mut blended_draw = Draw::opaque();
        blended_draw.blend = Some(BlendState::ALPHA_BLENDING);
        let mut blended = make_desc(false, 4, true);
        apply_alpha_to_coverage(&mut blended, MeshPipelineKey::MAY_DISCARD, &blended_draw);
        assert!(!blended.multisample.alpha_to_coverage_enabled);
    }
}
