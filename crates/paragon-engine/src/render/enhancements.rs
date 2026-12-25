//! Modern Bevy post-processing, lighting, filtering, LOD, and shadow enhancements over the vanilla HDR render path.
//!
//! Provides toggleable upgrades exposed natively on the Paragon tab of Dragon Age's Options menu
//! (`ModOptionsTab::Paragon`, `Graphics` section) and via environment variables (`PARAGON_LOD`, `PARAGON_AO`,
//! `PARAGON_AF`, `PARAGON_RELIEF`, `PARAGON_BLOOM`, `PARAGON_SMAA`, `PARAGON_SHARPENING`,
//! `PARAGON_SUN_SHAFTS`, `PARAGON_HDR_OUTPUT`) for live A/B comparison against the vanilla 2009 passes:
//! - **LOD Distance**: Unified distance multiplier (`1x`, `2x`, `4x`, `8x`, `Max`) scaling SpeedTree foliage,
//!   creatures, and exterior chunk-tile static models uniformly.
//! - **Ambient Occlusion (XeGTAO)**: Multi-pass cosine-weighted horizon-based ambient occlusion running
//!   on the main 3D view's depth buffer (MSAA-compatible) prior to bloom, with emissive protection.
//! - **Sun Shafts**: Half-resolution radial volumetric sunlight shafts with bilateral depth-aware
//!   upsampling and Mie forward scattering in linear HDR prior to bloom (MSAA-compatible).
//! - **Anisotropic Filtering**: Up to 16× anisotropic texture filtering across 2D mipmapped linear
//!   world/character/terrain textures, applied live on sampler updates.
//! - **Normal-Map Relief & Specular AA**: Shapes baked lightmaps and per-vertex ambient probes by
//!   tangent-space normal-map tilt and widens grazing specular lobes (Tokuyoshi–Kaplanyan 2019).
//! - **HDR Bloom**: Bevy's energy-conserving mipchain bloom (`Bloom`) running on linear HDR prior
//!   to DAO's color grading, replacing DAO's 7-tap `DABloom`.
//! - **SMAA**: Bevy's post-process Subpixel Morphological Anti-Aliasing (`SmaaPreset::High`) smoothing
//!   alpha-tested foliage, hair cards, and specular edges after tonemapping.
//! - **Sharpening (CAS)**: AMD FidelityFX Contrast-Adaptive Sharpening (`ContrastAdaptiveSharpening`)
//!   bringing out crisp texture detail after anti-aliasing and before Flash UI.

use crate::render::hdr_output::HdrOutputPreference;
use crate::render::material::character::DaoCharacter;
use crate::render::material::static_mesh::DaoStatic;
use crate::render::material::terrain::{DaoTerrain, DaoVista};
use crate::render::material::tree::DaoTree;
use crate::render::material::water::{DaoFlowingWater, DaoLava, DaoWater};
use crate::render::render_path::PathCamera;
use crate::render::super_resolution::{
    SuperResolutionBackend, SuperResolutionMode, SuperResolutionSupport, SuperResolutionUpscaler,
};
use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::asset::AssetEventSystems;
use bevy::ecs::system::SystemParam;
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::{ExtractedAssets, RenderAssets, prepare_assets};
use bevy::render::render_resource::TextureDimension;
use bevy::render::renderer::RenderDevice;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsColumn, ModOptionsRegistry, ModOptionsTab};
use std::collections::HashMap;

/// Mod ID used to register and persist graphics enhancements (`[Graphics]` in `paragon.ini`).
pub const GRAPHICS_MOD_ID: &str = "paragon_graphics";
/// Option key for post-process SMAA anti-aliasing.
pub const KEY_SMAA: &str = "EnhancedSmaa";
/// Option key for the unified distance-based LOD multiplier across trees, creatures, and terrain props.
pub const KEY_LOD_DISTANCE: &str = "LodDistance";
/// Option key for screen-space ambient occlusion (XeGTAO).
pub(crate) const KEY_RAY_AO: &str = "RayTracedAo";
pub(crate) const KEY_RAY_QUALITY: &str = "RayTracedAoQuality";
const KEY_NRD: &str = "RayDenoiser";
pub(crate) const KEY_GI: &str = "RayTracedGi";
const KEY_DISABLE_BAKED: &str = "DisableBakedLighting";
pub(crate) const KEY_PATH_TRACING: &str = "PathTracedIndirect";
pub const KEY_AO: &str = "EnhancedAo";
/// Option key for HDR bloom mode.
pub const KEY_BLOOM: &str = "EnhancedBloom";
/// Option key for post-process AMD FidelityFX Contrast-Adaptive Sharpening (CAS).
pub const KEY_SHARPENING: &str = "EnhancedSharpening";

/// Display output independent of the in-engine bloom and grading path.
pub const KEY_HDR_OUTPUT: &str = "HdrOutput";
/// Option key for Paragon's real-time dynamic directional and practical point-light shadows.
pub const KEY_REALTIME_SHADOWS: &str = "RealtimeShadows";
/// Option key for upscaling (Apple MetalFX on macOS, AMD FSR 3.1 on Vulkan).
pub const KEY_UPSCALING: &str = "Upscaling";

const LOD_DISTANCE_LABELS: &[&str] = &["1x", "2x", "4x", "8x", "Max"];
const AO_LABELS: &[&str] = &["Off", "Low", "Medium", "High"];
const BLOOM_LABELS: &[&str] = &["Vanilla", "Natural", "Highlights"];
const SHARPENING_LABELS: &[&str] = &["Off", "Subtle", "Crisp"];
const SUPER_RESOLUTION_LABELS: &[&str] = &["Off", "1x", "1.5x", "2x"];

/// Unified distance-based level-of-detail multiplier for SpeedTree foliage, creatures, and exterior
/// chunk-tile static models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum LodDistanceMode {
    /// Vanilla 1× LOD transition distances.
    X1,
    /// 2× vanilla LOD transition distances (default).
    #[default]
    X2,
    /// 4× vanilla LOD transition distances.
    X4,
    /// 8× vanilla LOD transition distances.
    X8,
    /// Infinite LOD distance (always keep maximum detail everywhere).
    Max,
}

impl LodDistanceMode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::X1,
            2 => Self::X4,
            3 => Self::X8,
            4 => Self::Max,
            _ => Self::X2,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::X1 => 0,
            Self::X2 => 1,
            Self::X4 => 2,
            Self::X8 => 3,
            Self::Max => 4,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "1" | "1x" => Some(Self::X1),
            "2" | "2x" => Some(Self::X2),
            "4" | "4x" => Some(Self::X4),
            "8" | "8x" => Some(Self::X8),
            "0" | "max" | "off" | "unlimited" => Some(Self::Max),
            _ => None,
        }
    }

    /// Distance multiplier applied to vanilla LOD transition distances, or `None` for [`Self::Max`]
    /// (infinite distance / always max LOD).
    pub fn multiplier(self) -> Option<f32> {
        match self {
            Self::X1 => Some(1.0),
            Self::X2 => Some(2.0),
            Self::X4 => Some(4.0),
            Self::X8 => Some(8.0),
            Self::Max => None,
        }
    }

    /// 3-cascade directional sun shadow far bounds (metres) paired with this draw-distance tier.
    /// Keeps Cascade 0 tight for sharp near-character shadows while pushing Cascades 1 & 2 out so
    /// hillside foliage and architecture shadows fade smoothly in the distance instead of popping.
    pub fn shadow_cascade_bounds(self) -> [f32; 3] {
        match self {
            Self::X1 => [14.0, 42.0, 105.0],
            Self::X2 => [16.0, 52.0, 140.0],
            Self::X4 => [18.0, 65.0, 185.0],
            Self::X8 => [20.0, 78.0, 230.0],
            Self::Max => [22.0, 90.0, 270.0],
        }
    }
}

/// Screen-space ambient occlusion (XeGTAO) strength and radius preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum AoMode {
    /// Disabled (vanilla lighting without screen-space ambient occlusion).
    Off,
    /// Subtle grounding in tight corners and beneath characters.
    Low,
    /// Balanced natural contact shadows and architectural depth.
    #[default]
    Medium,
    /// Pronounced crevice occlusion with wider reach.
    High,
}

impl AoMode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Off,
            1 => Self::Low,
            3 => Self::High,
            _ => Self::Medium,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::Off => 0,
            Self::Low => 1,
            Self::Medium => 2,
            Self::High => 3,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "vanilla" => Some(Self::Off),
            "1" | "low" => Some(Self::Low),
            "2" | "on" | "true" | "medium" | "med" => Some(Self::Medium),
            "3" | "high" => Some(Self::High),
            _ => None,
        }
    }

    /// `(strength_exponent, world_radius_meters)` for the XeGTAO trace pass, or `None` when disabled.
    pub fn params(self) -> Option<(f32, f32)> {
        match self {
            Self::Off => None,
            Self::Low => Some((0.45, 0.65)),
            Self::Medium => Some((0.75, 0.85)),
            Self::High => Some((1.05, 1.10)),
        }
    }
}

/// Anisotropic filtering level applied to 2D mipmapped linear textures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum AnisotropyMode {
    /// Vanilla trilinear filtering (`anisotropy_clamp = 1`).
    Off,
    X2,
    X4,
    X8,
    #[default]
    X16,
}

impl AnisotropyMode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Off,
            1 => Self::X2,
            2 => Self::X4,
            3 => Self::X8,
            _ => Self::X16,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::Off => 0,
            Self::X2 => 1,
            Self::X4 => 2,
            Self::X8 => 3,
            Self::X16 => 4,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "1" | "off" | "false" | "vanilla" => Some(Self::Off),
            "2" | "2x" => Some(Self::X2),
            "4" | "4x" => Some(Self::X4),
            "8" | "8x" => Some(Self::X8),
            "16" | "16x" | "on" | "true" | "max" => Some(Self::X16),
            _ => None,
        }
    }

    pub fn clamp_value(self) -> u16 {
        match self {
            Self::Off => 1,
            Self::X2 => 2,
            Self::X4 => 4,
            Self::X8 => 8,
            Self::X16 => 16,
        }
    }
}

/// AMD FidelityFX Contrast-Adaptive Sharpening (CAS) preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum SharpeningMode {
    /// Disabled.
    Off,
    /// Gentle texture crispness (`0.35`, denoised) without ringing.
    #[default]
    Subtle,
    /// Stronger edge and texture crispness (`0.65`, denoised).
    Crisp,
}

impl SharpeningMode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Off,
            2 => Self::Crisp,
            _ => Self::Subtle,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::Off => 0,
            Self::Subtle => 1,
            Self::Crisp => 2,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "vanilla" => Some(Self::Off),
            "1" | "on" | "true" | "subtle" | "low" => Some(Self::Subtle),
            "2" | "crisp" | "high" => Some(Self::Crisp),
            _ => None,
        }
    }

    pub fn bevy_cas(self) -> Option<ContrastAdaptiveSharpening> {
        match self {
            Self::Off => None,
            Self::Subtle => Some(ContrastAdaptiveSharpening {
                enabled: true,
                sharpening_strength: 0.35,
                denoise: true,
            }),
            Self::Crisp => Some(ContrastAdaptiveSharpening {
                enabled: true,
                sharpening_strength: 0.65,
                denoise: true,
            }),
        }
    }

    /// Matching sharpness for FSR 3.1's built-in RCAS pass (`0.0..=1.0`), or `None` when disabled.
    pub fn fsr3_sharpness(self) -> Option<f32> {
        match self {
            Self::Off => None,
            Self::Subtle => Some(0.35),
            Self::Crisp => Some(0.75),
        }
    }
}

/// Volumetric sunlight shafts (screen-space crepuscular rays) intensity preset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum SunShaftsMode {
    /// Disabled (vanilla lighting without volumetric sunlight shafts).
    Off,
    /// Gentle atmospheric sunbeams streaming past towers, arches, and foliage.
    #[default]
    Subtle,
    /// Stronger, more cinematic crepuscular rays with wider reach.
    Dramatic,
}

impl SunShaftsMode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Off,
            2 => Self::Dramatic,
            _ => Self::Subtle,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::Off => 0,
            Self::Subtle => 1,
            Self::Dramatic => 2,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "vanilla" => Some(Self::Off),
            "1" | "on" | "true" | "subtle" | "low" => Some(Self::Subtle),
            "2" | "dramatic" | "high" => Some(Self::Dramatic),
            _ => None,
        }
    }

    /// `(intensity, decay, max_march_uv, steps)` for the sun shafts pass, or `None` when disabled.
    pub fn params(self) -> Option<(f32, f32, f32, u32)> {
        match self {
            Self::Off => None,
            Self::Subtle => Some((0.32, 0.955, 0.52, 32)),
            Self::Dramatic => Some((0.62, 0.970, 0.65, 48)),
        }
    }
}

/// Bloom implementation active on the main 3D camera.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum BloomMode {
    /// DAO's original 7-tap `DABloom` pass.
    Vanilla,
    /// Bevy's physically energy-conserving mipchain HDR bloom.
    #[default]
    Natural,
    /// Bevy's thresholded additive HDR bloom affecting only bright emissives and highlights.
    Highlights,
}

impl BloomMode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Vanilla,
            2 => Self::Highlights,
            _ => Self::Natural,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::Vanilla => 0,
            Self::Natural => 1,
            Self::Highlights => 2,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "vanilla" => Some(Self::Vanilla),
            "1" | "on" | "true" | "natural" => Some(Self::Natural),
            "2" | "highlights" | "hdr" | "additive" => Some(Self::Highlights),
            _ => None,
        }
    }

    /// Returns the Bevy [`Bloom`] configuration for this mode, or `None` for vanilla `DABloom`.
    pub fn bevy_bloom(self) -> Option<Bloom> {
        match self {
            Self::Vanilla => None,
            Self::Natural => Some(Bloom {
                intensity: 0.05,
                low_frequency_boost: 0.28,
                low_frequency_boost_curvature: 0.85,
                high_pass_frequency: 1.0,
                prefilter: BloomPrefilter {
                    threshold: 0.0,
                    threshold_softness: 0.0,
                },
                composite_mode: BloomCompositeMode::EnergyConserving,
                ..Bloom::NATURAL
            }),
            Self::Highlights => Some(Bloom {
                intensity: 0.045,
                low_frequency_boost: 0.35,
                low_frequency_boost_curvature: 0.88,
                high_pass_frequency: 1.0,
                prefilter: BloomPrefilter {
                    threshold: 1.0,
                    threshold_softness: 0.35,
                },
                composite_mode: BloomCompositeMode::Additive,
                ..Bloom::OLD_SCHOOL
            }),
        }
    }
}

/// Active graphics enhancement configuration shared between main world and render world.
#[derive(Resource, ExtractResource, Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(Resource)]
#[extract_app(RenderApp)]
pub struct GraphicsEnhancements {
    pub lod_distance: LodDistanceMode,
    pub ao: AoMode,
    pub ray_ao: bool,
    pub ray_quality: AoMode,
    pub gi_quality: AoMode,
    pub ray_denoiser: u32,
    pub path_tracing: bool,
    pub disable_baked_lighting: bool,
    pub anisotropy: AnisotropyMode,
    pub relief: bool,
    pub bloom: BloomMode,
    pub hdr_output: HdrOutputPreference,
    pub realtime_shadows: bool,
    pub smaa: bool,
    pub sharpening: SharpeningMode,
    pub sun_shafts: SunShaftsMode,
    pub super_resolution: SuperResolutionMode,
}

impl GraphicsEnhancements {
    pub(super) fn gi_samples(&self) -> u32 {
        if !self.ray_ao {
            return 0;
        }
        match self.gi_quality {
            AoMode::Off => u32::from(self.path_tracing),
            AoMode::Low => 1,
            AoMode::Medium => 2,
            AoMode::High => 4,
        }
    }

    pub(super) fn effective_ao(&self) -> AoMode {
        if self.ray_ao { self.ray_quality } else { self.ao }
    }
}

impl Default for GraphicsEnhancements {
    fn default() -> Self {
        Self {
            lod_distance: LodDistanceMode::default(),
            ao: AoMode::default(),
            ray_ao: false,
            ray_quality: AoMode::Medium,
            gi_quality: AoMode::Off,
            ray_denoiser: 0,
            path_tracing: false,
            disable_baked_lighting: false,
            anisotropy: AnisotropyMode::default(),
            relief: true,
            bloom: BloomMode::default(),
            hdr_output: HdrOutputPreference::default(),
            realtime_shadows: true,
            smaa: true,
            sharpening: SharpeningMode::default(),
            sun_shafts: SunShaftsMode::default(),
            super_resolution: SuperResolutionMode::default(),
        }
    }
}

fn parse_bool_env(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "vanilla" => Some(false),
        "1" | "on" | "true" => Some(true),
        _ => None,
    }
}

/// Explicit environment variable overrides captured at startup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct EnvOverrides {
    lod_distance: Option<LodDistanceMode>,
    ao: Option<AoMode>,
    path_tracing: Option<bool>,
    anisotropy: Option<AnisotropyMode>,
    relief: Option<bool>,
    bloom: Option<BloomMode>,
    pub(crate) hdr_output: Option<HdrOutputPreference>,
    realtime_shadows: Option<bool>,
    smaa: Option<bool>,
    sharpening: Option<SharpeningMode>,
    sun_shafts: Option<SunShaftsMode>,
    super_resolution: Option<SuperResolutionMode>,
}

impl EnvOverrides {
    pub(crate) fn from_lookup(text: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            lod_distance: text("PARAGON_LOD").as_deref().and_then(LodDistanceMode::parse_env),
            path_tracing: text("PARAGON_PATH_TRACING").as_deref().and_then(parse_bool_env),
            ao: text("PARAGON_AO").as_deref().and_then(AoMode::parse_env),
            anisotropy: text("PARAGON_AF").as_deref().and_then(AnisotropyMode::parse_env),
            relief: text("PARAGON_RELIEF").as_deref().and_then(parse_bool_env),
            hdr_output: text("PARAGON_HDR_OUTPUT")
                .or_else(|| text("PARAGON_MACOS_EDR"))
                .as_deref()
                .and_then(HdrOutputPreference::parse_env),
            realtime_shadows: text("PARAGON_SHADOWS").as_deref().and_then(parse_bool_env),
            bloom: text("PARAGON_BLOOM").as_deref().and_then(BloomMode::parse_env),
            smaa: text("PARAGON_SMAA").as_deref().and_then(parse_bool_env),
            sharpening: text("PARAGON_SHARPENING")
                .as_deref()
                .and_then(SharpeningMode::parse_env),
            sun_shafts: text("PARAGON_SUN_SHAFTS").as_deref().and_then(SunShaftsMode::parse_env),
            super_resolution: text("PARAGON_UPSCALING")
                .as_deref()
                .and_then(SuperResolutionMode::parse_env),
        }
    }

    fn apply(self, target: &mut GraphicsEnhancements) {
        if let Some(lod_distance) = self.lod_distance {
            target.lod_distance = lod_distance;
        }
        if let Some(enabled) = self.path_tracing {
            target.path_tracing = enabled;
        }
        if let Some(ao) = self.ao {
            target.ao = ao;
        }
        if let Some(anisotropy) = self.anisotropy {
            target.anisotropy = anisotropy;
        }
        if let Some(relief) = self.relief {
            target.relief = relief;
        }
        if let Some(preference) = self.hdr_output {
            target.hdr_output = preference;
        }
        if let Some(realtime_shadows) = self.realtime_shadows {
            target.realtime_shadows = realtime_shadows;
        }
        if let Some(bloom) = self.bloom {
            target.bloom = bloom;
        }
        if let Some(smaa) = self.smaa {
            target.smaa = smaa;
        }
        if let Some(sharpening) = self.sharpening {
            target.sharpening = sharpening;
        }
        if let Some(sun_shafts) = self.sun_shafts {
            target.sun_shafts = sun_shafts;
        }
        if let Some(super_resolution) = self.super_resolution {
            target.super_resolution = super_resolution;
        }
    }
}

/// Render-world registry of 2D mipmapped linear image samplers eligible for live anisotropic filtering.
#[derive(Resource, Default)]
struct TrackedAnisotropySamplers(HashMap<AssetId<Image>, ImageSamplerDescriptor>);

/// Registers Paragon's Graphics options section on the Paragon tab and synchronizes Bevy post-processing
/// components and texture samplers.
pub struct GraphicsEnhancementsPlugin;

impl Plugin for GraphicsEnhancementsPlugin {
    fn build(&self, app: &mut App) {
        let env_overrides = crate::settings::Settings::in_world(app.world()).graphics.enhancements;
        let mut initial = GraphicsEnhancements::default();
        env_overrides.apply(&mut initial);
        info!(
            "graphics enhancements: lod={:?}, ao={:?}, af={:?}, relief={}, bloom={:?}, shadows={}, smaa={}, cas={:?}, sun_shafts={:?}, super_resolution={:?}",
            initial.lod_distance,
            initial.ao,
            initial.anisotropy,
            initial.relief,
            initial.bloom,
            initial.realtime_shadows,
            initial.smaa,
            initial.sharpening,
            initial.sun_shafts,
            initial.super_resolution,
        );
        app.register_type::<LodDistanceMode>()
            .register_type::<AoMode>()
            .register_type::<AnisotropyMode>()
            .register_type::<SharpeningMode>()
            .register_type::<SunShaftsMode>()
            .register_type::<BloomMode>()
            .register_type::<HdrOutputPreference>()
            .register_type::<GraphicsEnhancements>()
            .insert_resource(initial)
            .add_plugins(ExtractResourcePlugin::<GraphicsEnhancements>::default())
            .add_systems(Startup, register_graphics_options)
            .add_systems(
                Update,
                (
                    sync_graphics_options.after(crate::mods::native_options::load_and_persist_mod_options),
                    sync_bevy_super_resolution,
                    sync_bevy_bloom,
                    sync_bevy_smaa,
                    sync_bevy_cas,
                )
                    .chain(),
            )
            .add_systems(
                PostUpdate,
                sync_anisotropy_materials
                    .after(crate::render::render_path::apply_materials)
                    .before(AssetEventSystems),
            );
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.init_resource::<TrackedAnisotropySamplers>().add_systems(
                Render,
                sync_anisotropy_samplers
                    .in_set(RenderSystems::PrepareAssets)
                    .before(prepare_assets::<GpuImage>),
            );
        }
    }
}

pub(crate) fn register_graphics_options(
    rays: Option<Res<super::ray_scene::RayTracingSupported>>,
    path: Option<Res<super::ray_scene::PathTracingSupported>>,
    registry: Option<ResMut<ModOptionsRegistry>>,
    enhancements: Res<GraphicsEnhancements>,
) {
    let Some(mut registry) = registry else {
        return;
    };
    let mut entries = vec![
        ModOptionEntry::toggle(
            KEY_HDR_OUTPUT,
            "HDR",
            "Use HDR when the current display supports it.",
            // Environment overrides affect rendering only, never the saved preference.
            HdrOutputPreference::default().is_enabled(),
        ),
        ModOptionEntry::toggle(
            KEY_REALTIME_SHADOWS,
            "Real-time shadows",
            "Dynamic sun and point-light shadows across terrain, foliage, and buildings.",
            enhancements.realtime_shadows,
        ),
        ModOptionEntry::toggle(
            KEY_SMAA,
            "SMAA anti-aliasing",
            "Smooths jagged edges on foliage and geometry.",
            enhancements.smaa,
        ),
        ModOptionEntry::choice(
            KEY_LOD_DISTANCE,
            "LOD distance",
            "Draw distance for full-detail models and trees.",
            LOD_DISTANCE_LABELS.iter().map(|s| (*s).to_owned()).collect(),
            enhancements.lod_distance.to_choice(),
        ),
        ModOptionEntry::choice(
            KEY_AO,
            "Ambient occlusion",
            "Contact shadows in corners and crevices.",
            AO_LABELS.iter().map(|s| (*s).to_owned()).collect(),
            enhancements.ao.to_choice(),
        ),
        ModOptionEntry::choice(
            KEY_BLOOM,
            "Bloom",
            "Glow around bright lights and effects.",
            BLOOM_LABELS.iter().map(|s| (*s).to_owned()).collect(),
            enhancements.bloom.to_choice(),
        ),
        ModOptionEntry::choice(
            KEY_SHARPENING,
            "Sharpening",
            "Contrast-adaptive sharpening (CAS) for crisper texture detail.",
            SHARPENING_LABELS.iter().map(|s| (*s).to_owned()).collect(),
            enhancements.sharpening.to_choice(),
        ),
    ];
    let sr_backend = SuperResolutionBackend::detect_available();
    if sr_backend.is_supported() {
        entries.push(ModOptionEntry::choice(
            KEY_UPSCALING,
            "Upscaling",
            sr_backend.option_description(),
            SUPER_RESOLUTION_LABELS.iter().map(|s| (*s).to_owned()).collect(),
            enhancements
                .super_resolution
                .to_choice()
                .min(SUPER_RESOLUTION_LABELS.len() - 1),
        ));
    }
    if path.is_some() {
        entries.push(ModOptionEntry::toggle(
            KEY_PATH_TRACING,
            "Path-traced indirect lighting",
            "Add a second diffuse bounce. Enables ray traced AO and at least Low global illumination.",
            false,
        ));
    }
    if rays.is_some() {
        entries.push(ModOptionEntry::toggle(
            KEY_RAY_AO,
            "Ray traced ambient occlusion",
            "Replace screen-space AO with ray traced shadows. Switching off also disables path tracing.",
            true,
        ));
        let after_ao = entries.iter().position(|e| e.key == KEY_AO).unwrap() + 1;
        entries.insert(
            after_ao,
            ModOptionEntry::choice(
                KEY_RAY_QUALITY,
                "Ray traced ambient occlusion",
                "Trace 2, 4 or 8 ambient rays per pixel. Higher settings cost more GPU time.",
                AO_LABELS[1..].iter().map(|s| (*s).to_owned()).collect(),
                enhancements.ray_quality.to_choice() - 1,
            ),
        );
        #[cfg(windows)]
        entries.insert(after_ao + 1, ModOptionEntry::choice(
            KEY_NRD, "Ray tracing denoiser",
            "NVIDIA NRD for lighting and water. Higher quality keeps more history. Off uses the engine filter.",
            ["Off", "REBLUR Low", "REBLUR Medium", "REBLUR High", "RELAX Low", "RELAX Medium", "RELAX High"]
                .iter().map(|s| (*s).to_owned()).collect(), 0,
        ));
        if path.is_some() {
            entries.push(ModOptionEntry::toggle(
                KEY_DISABLE_BAKED,
                "Disable baked lighting",
                "Only active with path-traced indirect lighting. Replace level lightmaps with traced lighting and keep character fill. Rooms without lights may go dark.",
                false,
            ));
            entries.insert(after_ao + 1, ModOptionEntry::choice(
                KEY_GI, "Ray traced global illumination",
                "Bounce light from nearby surfaces. Low, Medium and High trace 1, 2 and 4 paths per pixel. Off also disables path tracing.",
                AO_LABELS.iter().map(|s| (*s).to_owned()).collect(), 0,
            ));
        }
    }
    registry.register_section(ModOptionSection {
        mod_id: GRAPHICS_MOD_ID.to_owned(),
        title: "Graphics".to_owned(),
        tab: ModOptionsTab::Paragon,
        column: Some(ModOptionsColumn::Right),
        entries,
    });
}

pub(super) fn sync_graphics_options(
    registry: Option<Res<ModOptionsRegistry>>,
    settings: Option<Res<crate::settings::Settings>>,
    mut enhancements: ResMut<GraphicsEnhancements>,
    mut last_version: Local<u64>,
) {
    let Some(registry) = registry else {
        return;
    };
    let version = registry.version();
    if *last_version == version {
        return;
    }
    *last_version = version;

    let mut next = *enhancements;
    if let Some(enabled) = registry.get_bool(GRAPHICS_MOD_ID, KEY_SMAA) {
        next.smaa = enabled;
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_LOD_DISTANCE) {
        next.lod_distance = LodDistanceMode::from_choice(choice);
    }
    if let Some(enabled) = registry.get_bool(GRAPHICS_MOD_ID, KEY_PATH_TRACING) {
        next.path_tracing = enabled;
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_GI) {
        next.gi_quality = AoMode::from_choice(choice);
    }
    next.ray_denoiser = registry.get_choice(GRAPHICS_MOD_ID, KEY_NRD).unwrap_or(0).min(6) as u32;
    next.disable_baked_lighting = registry.get_bool(GRAPHICS_MOD_ID, KEY_DISABLE_BAKED).unwrap_or(false);
    next.ray_ao = registry.get_bool(GRAPHICS_MOD_ID, KEY_RAY_AO).unwrap_or(false);
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_RAY_QUALITY) {
        next.ray_quality = AoMode::from_choice(choice + 1);
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_AO) {
        next.ao = AoMode::from_choice(choice);
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_BLOOM) {
        next.bloom = BloomMode::from_choice(choice);
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_SHARPENING) {
        next.sharpening = SharpeningMode::from_choice(choice);
    }
    if let Some(enabled) = registry.get_bool(GRAPHICS_MOD_ID, KEY_HDR_OUTPUT) {
        next.hdr_output = HdrOutputPreference::from_bool(enabled);
    }
    if let Some(enabled) = registry.get_bool(GRAPHICS_MOD_ID, KEY_REALTIME_SHADOWS) {
        next.realtime_shadows = enabled;
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_UPSCALING) {
        next.super_resolution = SuperResolutionMode::from_choice(choice);
    }
    if let Some(settings) = settings {
        settings.graphics.enhancements.apply(&mut next);
    }
    if next.path_tracing && registry.get_bool(GRAPHICS_MOD_ID, KEY_PATH_TRACING).is_some() {
        next.ray_ao = true;
    }
    if next != *enhancements {
        *enhancements = next;
    }
}

/// Returns the linear base sampler descriptor (with `anisotropy_clamp = 1`) if `image` is a 2D
/// mipmapped, single-sample, non-depth, non-comparison linear texture eligible for anisotropic filtering.
pub fn anisotropy_base_descriptor(image: &Image) -> Option<ImageSamplerDescriptor> {
    let desc = &image.texture_descriptor;
    if desc.dimension != TextureDimension::D2
        || desc.size.depth_or_array_layers != 1
        || desc.mip_level_count <= 1
        || desc.sample_count != 1
        || desc.format.is_depth_stencil_format()
    {
        return None;
    }
    let mut base = match &image.sampler {
        ImageSampler::Default => ImageSamplerDescriptor::linear(),
        ImageSampler::Descriptor(descriptor) => descriptor.clone(),
    };
    if base.compare.is_some()
        || base.mag_filter != ImageFilterMode::Linear
        || base.min_filter != ImageFilterMode::Linear
        || base.mipmap_filter != ImageFilterMode::Linear
    {
        return None;
    }
    base.anisotropy_clamp = 1;
    Some(base)
}

fn sync_anisotropy_samplers(
    enhancements: Res<GraphicsEnhancements>,
    mut extracted: ResMut<ExtractedAssets<GpuImage>>,
    mut render_images: ResMut<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    mut tracked: ResMut<TrackedAnisotropySamplers>,
    mut applied: Local<Option<AnisotropyMode>>,
) {
    let clamp = enhancements.anisotropy.clamp_value();

    for removed in &extracted.removed {
        tracked.0.remove(removed);
    }

    for (id, image) in &mut extracted.extracted {
        if let Some(base) = anisotropy_base_descriptor(image) {
            let mut active = base.clone();
            active.anisotropy_clamp = clamp;
            image.sampler = ImageSampler::Descriptor(active);
            tracked.0.insert(*id, base);
        } else {
            tracked.0.remove(id);
        }
    }

    if *applied != Some(enhancements.anisotropy) {
        *applied = Some(enhancements.anisotropy);
        for (&id, base) in &tracked.0 {
            if let Some(gpu_image) = render_images.get_mut(id) {
                let mut active = base.clone();
                active.anisotropy_clamp = clamp;
                gpu_image.sampler = device.create_sampler(&active.as_wgpu());
            }
        }
    }
}

fn touch_assets<M: Asset>(assets: Option<ResMut<Assets<M>>>) {
    if let Some(mut assets) = assets {
        for _ in assets.iter_mut() {}
    }
}

#[derive(SystemParam)]
struct AnisotropyMaterials<'w> {
    statics: Option<ResMut<'w, Assets<DaoStatic>>>,
    characters: Option<ResMut<'w, Assets<DaoCharacter>>>,
    terrains: Option<ResMut<'w, Assets<DaoTerrain>>>,
    vistas: Option<ResMut<'w, Assets<DaoVista>>>,
    trees: Option<ResMut<'w, Assets<DaoTree>>>,
    waters: Option<ResMut<'w, Assets<DaoWater>>>,
    flowing_waters: Option<ResMut<'w, Assets<DaoFlowingWater>>>,
    lavas: Option<ResMut<'w, Assets<DaoLava>>>,
}

fn sync_anisotropy_materials(
    enhancements: Res<GraphicsEnhancements>,
    mut last_anisotropy: Local<Option<AnisotropyMode>>,
    materials: AnisotropyMaterials<'_>,
) {
    let mode = enhancements.anisotropy;
    if last_anisotropy.is_none() {
        *last_anisotropy = Some(mode);
        return;
    }
    if *last_anisotropy == Some(mode) {
        return;
    }
    *last_anisotropy = Some(mode);
    touch_assets(materials.statics);
    touch_assets(materials.characters);
    touch_assets(materials.terrains);
    touch_assets(materials.vistas);
    touch_assets(materials.trees);
    touch_assets(materials.waters);
    touch_assets(materials.flowing_waters);
    touch_assets(materials.lavas);
}

fn sync_bevy_bloom(
    mut commands: Commands,
    enhancements: Res<GraphicsEnhancements>,
    cameras: Query<(Entity, Has<Bloom>), With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
    mut last_mode: Local<Option<BloomMode>>,
) {
    let mode = enhancements.bloom;
    if *last_mode == Some(mode) && added.is_empty() {
        return;
    }
    *last_mode = Some(mode);
    for (entity, has_bloom) in &cameras {
        match mode.bevy_bloom() {
            Some(bloom) => {
                commands.entity(entity).insert(bloom);
            }
            None if has_bloom => {
                commands.entity(entity).remove::<Bloom>();
            }
            None => {}
        }
    }
}

fn super_resolution_active_for(
    enhancements: &GraphicsEnhancements,
    supported: Option<&SuperResolutionSupport>,
) -> bool {
    enhancements.super_resolution.is_active() && supported.is_some_and(|s| s.is_supported())
}

#[allow(clippy::too_many_arguments)]
fn sync_bevy_super_resolution(
    mut commands: Commands,
    enhancements: Res<GraphicsEnhancements>,
    supported: Option<Res<SuperResolutionSupport>>,
    settings: Option<Res<crate::settings::Settings>>,
    msaa: crate::render::render_path::GameMsaa,
    cameras: Query<(Entity, Has<SuperResolutionUpscaler>), With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
    mut last_state: Local<Option<(SuperResolutionMode, SharpeningMode, SuperResolutionBackend)>>,
) {
    let backend = supported
        .as_deref()
        .map_or(SuperResolutionBackend::None, |s| s.backend());
    let state = (enhancements.super_resolution, enhancements.sharpening, backend);
    if *last_state == Some(state) && added.is_empty() {
        return;
    }
    let was_active = last_state.is_some_and(|(m, _, b)| m.is_active() && b.is_supported());
    *last_state = Some(state);

    let desired_quality = backend
        .is_supported()
        .then(|| enhancements.super_resolution.native_quality())
        .flatten();
    let sharpness = backend
        .has_built_in_sharpening()
        .then(|| enhancements.sharpening.fsr3_sharpness())
        .flatten();
    let allow_occlusion = settings.as_ref().is_none_or(|s| !s.graphics.no_occlusion_culling);

    for (entity, has_sr) in &cameras {
        if let Some(mode) = desired_quality {
            commands.entity(entity).insert((
                SuperResolutionUpscaler {
                    mode,
                    sharpness,
                    reset: !has_sr,
                },
                bevy::render::view::Msaa::Off,
            ));
            // Bevy 0.20's experimental Hi-Z occlusion culling sizes its depth pyramid to
            // `view.viewport` rather than `MainPassResolutionOverride`, which can falsely cull
            // meshes whenever super resolution renders below 1.0x native resolution. Keep DepthPrepass
            // active and suspend OcclusionCulling only while sub-native scaling is enabled.
            if mode == paragon_native::Fsr3QualityMode::NativeAa {
                if allow_occlusion {
                    commands
                        .entity(entity)
                        .insert(bevy::render::occlusion_culling::OcclusionCulling);
                }
            } else {
                commands
                    .entity(entity)
                    .remove::<bevy::render::occlusion_culling::OcclusionCulling>();
            }
        } else if has_sr || was_active {
            commands.entity(entity).remove::<(
                SuperResolutionUpscaler,
                bevy::core_pipeline::prepass::MotionVectorPrepass,
                bevy::render::camera::TemporalJitter,
                bevy::render::camera::MipBias,
            )>();
            let restored_msaa = msaa.select(&crate::ui::options::load_from(
                settings.as_ref().and_then(|s| s.options_file.as_deref()),
            ));
            commands.entity(entity).insert(restored_msaa);
            if allow_occlusion {
                commands
                    .entity(entity)
                    .insert(bevy::render::occlusion_culling::OcclusionCulling);
            }
        }
    }
}

fn sync_bevy_smaa(
    mut commands: Commands,
    enhancements: Res<GraphicsEnhancements>,
    sr_support: Option<Res<SuperResolutionSupport>>,
    cameras: Query<(Entity, Has<Smaa>), With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
    mut last_enabled: Local<Option<bool>>,
) {
    // Super Resolution (MetalFX / FSR 3.1) replaces post-process SMAA with temporal anti-aliasing.
    let enabled = enhancements.smaa && !super_resolution_active_for(&enhancements, sr_support.as_deref());
    if *last_enabled == Some(enabled) && added.is_empty() {
        return;
    }
    *last_enabled = Some(enabled);
    for (entity, has_smaa) in &cameras {
        if enabled {
            commands.entity(entity).insert(Smaa {
                preset: SmaaPreset::High,
            });
        } else if has_smaa {
            commands.entity(entity).remove::<Smaa>();
        }
    }
}

fn sync_bevy_cas(
    mut commands: Commands,
    enhancements: Res<GraphicsEnhancements>,
    sr_support: Option<Res<SuperResolutionSupport>>,
    cameras: Query<(Entity, Has<ContrastAdaptiveSharpening>), With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
    mut last_mode: Local<Option<SharpeningMode>>,
) {
    // When FSR 3.1 is active, sharpening runs via FSR's built-in RCAS pass instead of Bevy CAS.
    // MetalFX does not bundle a sharpening pass, so Bevy CAS remains active alongside MetalFX.
    let replaced_by_backend = super_resolution_active_for(&enhancements, sr_support.as_deref())
        && sr_support.as_deref().is_some_and(|s| s.has_built_in_sharpening());
    let mode = if replaced_by_backend {
        SharpeningMode::Off
    } else {
        enhancements.sharpening
    };
    if *last_mode == Some(mode) && added.is_empty() {
        return;
    }
    *last_mode = Some(mode);
    for (entity, has_cas) in &cameras {
        match mode.bevy_cas() {
            Some(cas) => {
                commands.entity(entity).insert(cas);
            }
            None if has_cas => {
                commands.entity(entity).remove::<ContrastAdaptiveSharpening>();
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureFormat};

    #[test]
    fn env_parsers_accept_all_modes() {
        assert_eq!(LodDistanceMode::parse_env("1"), Some(LodDistanceMode::X1));
        assert_eq!(LodDistanceMode::parse_env("1x"), Some(LodDistanceMode::X1));
        assert_eq!(LodDistanceMode::parse_env("2"), Some(LodDistanceMode::X2));
        assert_eq!(LodDistanceMode::parse_env("2x"), Some(LodDistanceMode::X2));
        assert_eq!(LodDistanceMode::parse_env("4"), Some(LodDistanceMode::X4));
        assert_eq!(LodDistanceMode::parse_env("4x"), Some(LodDistanceMode::X4));
        assert_eq!(LodDistanceMode::parse_env("8"), Some(LodDistanceMode::X8));
        assert_eq!(LodDistanceMode::parse_env("8x"), Some(LodDistanceMode::X8));
        assert_eq!(LodDistanceMode::parse_env("max"), Some(LodDistanceMode::Max));
        assert_eq!(LodDistanceMode::parse_env("0"), Some(LodDistanceMode::Max));
        assert_eq!(LodDistanceMode::parse_env("off"), Some(LodDistanceMode::Max));
        assert_eq!(LodDistanceMode::parse_env("unlimited"), Some(LodDistanceMode::Max));
        assert_eq!(LodDistanceMode::parse_env("nope"), None);

        for (idx, mode, expected_mult) in [
            (0, LodDistanceMode::X1, Some(1.0)),
            (1, LodDistanceMode::X2, Some(2.0)),
            (2, LodDistanceMode::X4, Some(4.0)),
            (3, LodDistanceMode::X8, Some(8.0)),
            (4, LodDistanceMode::Max, None),
        ] {
            assert_eq!(mode.to_choice(), idx);
            assert_eq!(LodDistanceMode::from_choice(idx), mode);
            assert_eq!(mode.multiplier(), expected_mult);
        }
        assert_eq!(LodDistanceMode::default(), LodDistanceMode::X2);
        assert_eq!(LodDistanceMode::from_choice(99), LodDistanceMode::X2);

        assert_eq!(AoMode::parse_env("off"), Some(AoMode::Off));
        assert_eq!(AoMode::parse_env("low"), Some(AoMode::Low));
        assert_eq!(AoMode::parse_env("medium"), Some(AoMode::Medium));
        assert_eq!(AoMode::parse_env("on"), Some(AoMode::Medium));
        assert_eq!(AoMode::parse_env("high"), Some(AoMode::High));
        assert_eq!(AoMode::parse_env("nope"), None);

        assert_eq!(AnisotropyMode::parse_env("off"), Some(AnisotropyMode::Off));
        assert_eq!(AnisotropyMode::parse_env("1"), Some(AnisotropyMode::Off));
        assert_eq!(AnisotropyMode::parse_env("2x"), Some(AnisotropyMode::X2));
        assert_eq!(AnisotropyMode::parse_env("4"), Some(AnisotropyMode::X4));
        assert_eq!(AnisotropyMode::parse_env("8x"), Some(AnisotropyMode::X8));
        assert_eq!(AnisotropyMode::parse_env("16x"), Some(AnisotropyMode::X16));
        assert_eq!(AnisotropyMode::parse_env("nope"), None);

        assert_eq!(SharpeningMode::parse_env("off"), Some(SharpeningMode::Off));
        assert_eq!(SharpeningMode::parse_env("subtle"), Some(SharpeningMode::Subtle));
        assert_eq!(SharpeningMode::parse_env("crisp"), Some(SharpeningMode::Crisp));
        assert_eq!(SharpeningMode::parse_env("nope"), None);

        assert_eq!(SunShaftsMode::parse_env("off"), Some(SunShaftsMode::Off));
        assert_eq!(SunShaftsMode::parse_env("0"), Some(SunShaftsMode::Off));
        assert_eq!(SunShaftsMode::parse_env("subtle"), Some(SunShaftsMode::Subtle));
        assert_eq!(SunShaftsMode::parse_env("1"), Some(SunShaftsMode::Subtle));
        assert_eq!(SunShaftsMode::parse_env("low"), Some(SunShaftsMode::Subtle));
        assert_eq!(SunShaftsMode::parse_env("dramatic"), Some(SunShaftsMode::Dramatic));
        assert_eq!(SunShaftsMode::parse_env("2"), Some(SunShaftsMode::Dramatic));
        assert_eq!(SunShaftsMode::parse_env("high"), Some(SunShaftsMode::Dramatic));
        assert_eq!(SunShaftsMode::parse_env("nope"), None);

        assert_eq!(parse_bool_env("0"), Some(false));
        assert_eq!(parse_bool_env("vanilla"), Some(false));
        assert_eq!(parse_bool_env("1"), Some(true));
        assert_eq!(parse_bool_env("true"), Some(true));
        assert_eq!(parse_bool_env("nope"), None);

        assert_eq!(BloomMode::parse_env("vanilla"), Some(BloomMode::Vanilla));
        assert_eq!(BloomMode::parse_env("0"), Some(BloomMode::Vanilla));
        assert_eq!(BloomMode::parse_env("natural"), Some(BloomMode::Natural));
        assert_eq!(BloomMode::parse_env("highlights"), Some(BloomMode::Highlights));
        assert_eq!(BloomMode::parse_env("unknown"), None);
    }

    #[test]
    fn anisotropy_eligibility_filters_non_mipmapped_and_nearest_textures() {
        let mut image = Image::new_fill(
            Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[0, 0, 0, 255],
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        // Single-mip image is excluded.
        assert!(anisotropy_base_descriptor(&image).is_none());

        // Mipmapped 2D linear image is eligible.
        image.texture_descriptor.mip_level_count = 3;
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            anisotropy_clamp: 8,
            ..ImageSamplerDescriptor::linear()
        });
        let base = anisotropy_base_descriptor(&image).expect("mipmapped linear 2D image");
        assert_eq!(base.anisotropy_clamp, 1);

        // Nearest filter image is excluded (wgpu forbids anisotropy > 1 with nearest).
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::nearest());
        assert!(anisotropy_base_descriptor(&image).is_none());

        // Cubemap (6 layers) is excluded.
        image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
        image.texture_descriptor.size.depth_or_array_layers = 6;
        assert!(anisotropy_base_descriptor(&image).is_none());
    }

    #[test]
    fn bloom_presets_match_expected_composite_modes() {
        assert!(BloomMode::Vanilla.bevy_bloom().is_none());
        let natural = BloomMode::Natural.bevy_bloom().expect("natural bloom");
        assert_eq!(natural.composite_mode, BloomCompositeMode::EnergyConserving);
        assert_eq!(natural.prefilter.threshold, 0.0);

        let highlights = BloomMode::Highlights.bevy_bloom().expect("highlights bloom");
        assert_eq!(highlights.composite_mode, BloomCompositeMode::Additive);
        assert!(highlights.prefilter.threshold > 0.5);
    }

    #[test]
    fn hdr_env_override_does_not_change_the_saved_selection() {
        for (value, saved, expected) in [
            ("auto", HdrOutputPreference::Off, HdrOutputPreference::Auto),
            ("off", HdrOutputPreference::Auto, HdrOutputPreference::Off),
        ] {
            let mut app = App::new();
            let mut settings = crate::settings::Settings::default();
            settings.graphics.enhancements =
                EnvOverrides::from_lookup(|key| (key == "PARAGON_HDR_OUTPUT").then(|| value.to_owned()));
            app.init_resource::<ModOptionsRegistry>()
                .init_resource::<GraphicsEnhancements>()
                .insert_resource(settings)
                .add_systems(Startup, register_graphics_options)
                .add_systems(Update, sync_graphics_options);
            app.update();
            app.world_mut().resource_mut::<ModOptionsRegistry>().set_bool(
                GRAPHICS_MOD_ID,
                KEY_HDR_OUTPUT,
                saved.is_enabled(),
            );
            app.update();
            assert_eq!(app.world().resource::<GraphicsEnhancements>().hdr_output, expected);
            assert_eq!(
                app.world()
                    .resource::<ModOptionsRegistry>()
                    .get_bool(GRAPHICS_MOD_ID, KEY_HDR_OUTPUT),
                Some(saved.is_enabled())
            );
        }
    }

    #[test]
    fn graphics_options_register_on_paragon_right_sync_live_and_restore_defaults() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .insert_resource(GraphicsEnhancements::default())
            .insert_resource(SuperResolutionSupport(SuperResolutionBackend::detect_available()))
            .add_systems(Startup, register_graphics_options)
            .add_systems(
                Update,
                (
                    sync_graphics_options,
                    sync_bevy_super_resolution,
                    sync_bevy_bloom,
                    sync_bevy_smaa,
                    sync_bevy_cas,
                )
                    .chain(),
            );

        let cam = app.world_mut().spawn((Camera3d::default(), PathCamera)).id();
        app.update();

        let section = app
            .world()
            .resource::<ModOptionsRegistry>()
            .sections()
            .iter()
            .find(|s| s.mod_id == GRAPHICS_MOD_ID)
            .expect("Graphics section registered");
        assert_eq!(section.title, "Graphics");
        assert_eq!(section.tab, ModOptionsTab::Paragon);
        assert_eq!(section.column, Some(ModOptionsColumn::Right));
        let sr_available = SuperResolutionBackend::detect_available().is_supported();
        let expected_entries = if sr_available { 8 } else { 7 };
        assert_eq!(section.entries.len(), expected_entries);
        assert_eq!(section.entries[0].key, KEY_HDR_OUTPUT);
        assert_eq!(section.entries[1].key, KEY_REALTIME_SHADOWS);
        assert_eq!(section.entries[2].key, KEY_SMAA);
        assert_eq!(section.entries[6].key, KEY_SHARPENING);
        if sr_available {
            assert_eq!(section.entries[7].key, KEY_UPSCALING);
        }
        assert_eq!(
            app.world().resource::<GraphicsEnhancements>().lod_distance,
            LodDistanceMode::X2
        );
        assert!(app.world().resource::<GraphicsEnhancements>().realtime_shadows);

        assert!(app.world().entity(cam).contains::<Bloom>());
        assert!(app.world().entity(cam).contains::<Smaa>());
        let cas = app
            .world()
            .entity(cam)
            .get::<ContrastAdaptiveSharpening>()
            .expect("default subtle cas");
        assert!(cas.enabled);
        assert!((cas.sharpening_strength - 0.35).abs() < 1e-5);

        {
            let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
            reg.set_choice(GRAPHICS_MOD_ID, KEY_LOD_DISTANCE, LodDistanceMode::Max.to_choice());
            reg.set_choice(GRAPHICS_MOD_ID, KEY_BLOOM, BloomMode::Vanilla.to_choice());
            reg.set_choice(GRAPHICS_MOD_ID, KEY_AO, AoMode::High.to_choice());
            reg.set_choice(GRAPHICS_MOD_ID, KEY_SHARPENING, SharpeningMode::Off.to_choice());
            reg.set_bool(GRAPHICS_MOD_ID, KEY_HDR_OUTPUT, HdrOutputPreference::Off.is_enabled());
            reg.set_bool(GRAPHICS_MOD_ID, KEY_REALTIME_SHADOWS, false);
            reg.set_bool(GRAPHICS_MOD_ID, KEY_SMAA, false);
        }
        app.update();
        let enh = *app.world().resource::<GraphicsEnhancements>();
        assert_eq!(enh.lod_distance, LodDistanceMode::Max);
        assert_eq!(enh.bloom, BloomMode::Vanilla);
        assert_eq!(enh.ao, AoMode::High);
        assert_eq!(enh.hdr_output, HdrOutputPreference::Off);
        assert!(!enh.realtime_shadows);
        assert_eq!(
            enh.anisotropy,
            AnisotropyMode::X16,
            "Anisotropic filtering stays at 16x default"
        );
        assert_eq!(
            enh.sun_shafts,
            SunShaftsMode::Subtle,
            "Sun shafts stay at Subtle default"
        );
        assert!(enh.relief, "Normal-map relief stays enabled at default");
        assert_eq!(enh.sharpening, SharpeningMode::Off);
        assert!(!enh.smaa);
        assert!(!app.world().entity(cam).contains::<Bloom>());
        assert!(!app.world().entity(cam).contains::<Smaa>());
        assert!(!app.world().entity(cam).contains::<ContrastAdaptiveSharpening>());

        {
            let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
            reg.set_choice(GRAPHICS_MOD_ID, KEY_LOD_DISTANCE, LodDistanceMode::X8.to_choice());
            reg.set_choice(GRAPHICS_MOD_ID, KEY_BLOOM, BloomMode::Highlights.to_choice());
            reg.set_choice(GRAPHICS_MOD_ID, KEY_SHARPENING, SharpeningMode::Crisp.to_choice());
            reg.set_bool(GRAPHICS_MOD_ID, KEY_SMAA, true);
        }
        app.update();
        assert_eq!(
            app.world().resource::<GraphicsEnhancements>().lod_distance,
            LodDistanceMode::X8
        );
        let bloom = app.world().entity(cam).get::<Bloom>().expect("highlights bloom");
        assert_eq!(bloom.composite_mode, BloomCompositeMode::Additive);
        assert!(app.world().entity(cam).contains::<Smaa>());
        let cas = app
            .world()
            .entity(cam)
            .get::<ContrastAdaptiveSharpening>()
            .expect("crisp cas");
        assert!((cas.sharpening_strength - 0.65).abs() < 1e-5);

        // Restore Defaults on Paragon tab resets Graphics back to defaults.
        let retained = app
            .world_mut()
            .resource_mut::<ModOptionsRegistry>()
            .restore_tab_defaults(ModOptionsTab::Paragon, true);
        assert!(retained.is_empty());
        app.update();
        assert_eq!(
            *app.world().resource::<GraphicsEnhancements>(),
            GraphicsEnhancements::default()
        );
    }

    #[test]
    fn super_resolution_replaces_msaa_smaa_and_respects_backend_sharpening() {
        for backend in [SuperResolutionBackend::Fsr3, SuperResolutionBackend::MetalFx] {
            let mut app = App::new();
            app.insert_resource(GraphicsEnhancements::default())
                .insert_resource(SuperResolutionSupport(backend))
                .add_systems(
                    Update,
                    (
                        sync_bevy_super_resolution,
                        sync_bevy_bloom,
                        sync_bevy_smaa,
                        sync_bevy_cas,
                    )
                        .chain(),
                );

            let cam = app
                .world_mut()
                .spawn((
                    Camera3d::default(),
                    PathCamera,
                    bevy::render::view::Msaa::Sample4,
                    bevy::render::occlusion_culling::OcclusionCulling,
                ))
                .id();
            app.update();

            assert!(!app.world().entity(cam).contains::<SuperResolutionUpscaler>());
            assert!(app.world().entity(cam).contains::<Smaa>());
            assert!(app.world().entity(cam).contains::<ContrastAdaptiveSharpening>());
            assert!(
                app.world()
                    .entity(cam)
                    .contains::<bevy::render::occlusion_culling::OcclusionCulling>()
            );
            assert_eq!(
                *app.world().entity(cam).get::<bevy::render::view::Msaa>().unwrap(),
                bevy::render::view::Msaa::Sample4
            );

            // Enable 1.5x with Crisp sharpening: disables MSAA, SMAA, and Hi-Z OcclusionCulling;
            // FSR 3.1 takes over sharpening via RCAS, whereas MetalFX keeps Bevy CAS active.
            {
                let mut enh = app.world_mut().resource_mut::<GraphicsEnhancements>();
                enh.super_resolution = SuperResolutionMode::X1_5;
                enh.sharpening = SharpeningMode::Crisp;
            }
            app.update();
            let sr = app
                .world()
                .entity(cam)
                .get::<SuperResolutionUpscaler>()
                .expect("SuperResolutionUpscaler attached");
            assert_eq!(sr.mode, paragon_native::Fsr3QualityMode::Quality);
            assert_eq!(sr.sharpness, backend.has_built_in_sharpening().then_some(0.75));
            assert!(sr.reset, "initial enable triggers temporal reset");
            assert_eq!(
                *app.world().entity(cam).get::<bevy::render::view::Msaa>().unwrap(),
                bevy::render::view::Msaa::Off
            );
            assert!(!app.world().entity(cam).contains::<Smaa>());
            assert_eq!(
                app.world().entity(cam).contains::<ContrastAdaptiveSharpening>(),
                !backend.has_built_in_sharpening()
            );
            assert!(
                !app.world()
                    .entity(cam)
                    .contains::<bevy::render::occlusion_culling::OcclusionCulling>()
            );

            // 1x runs at native resolution, so Hi-Z OcclusionCulling can re-enable.
            app.world_mut().resource_mut::<GraphicsEnhancements>().super_resolution = SuperResolutionMode::X1;
            app.update();
            assert!(
                app.world()
                    .entity(cam)
                    .contains::<bevy::render::occlusion_culling::OcclusionCulling>()
            );

            // Disable Super Resolution: removes temporal components and restores SMAA + Bevy CAS + OcclusionCulling.
            app.world_mut().resource_mut::<GraphicsEnhancements>().super_resolution = SuperResolutionMode::Off;
            app.update();
            assert!(!app.world().entity(cam).contains::<SuperResolutionUpscaler>());
            assert!(
                !app.world()
                    .entity(cam)
                    .contains::<bevy::render::camera::TemporalJitter>()
            );
            assert!(app.world().entity(cam).contains::<Smaa>());
            assert!(app.world().entity(cam).contains::<ContrastAdaptiveSharpening>());
            assert!(
                app.world()
                    .entity(cam)
                    .contains::<bevy::render::occlusion_culling::OcclusionCulling>()
            );
        }
    }
}
