//! Modern Bevy post-processing, lighting, filtering, LOD, and shadow enhancements over the vanilla HDR render path.
//!
//! Provides toggleable upgrades exposed natively on the Paragon tab of Dragon Age's Options menu
//! (`ModOptionsTab::Paragon`, `Graphics` section) and via environment variables (`PARAGON_LOD`, `PARAGON_AO`,
//! `PARAGON_AF`, `PARAGON_RELIEF`, `PARAGON_BLOOM`, `PARAGON_DOF`, `PARAGON_SMAA`, `PARAGON_SHARPENING`,
//! `PARAGON_SUN_SHAFTS`) for live A/B comparison against the vanilla 2009 passes:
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
//! - **Depth of Field**: Bevy's physical hexagonal `Bokeh` or separable `Gaussian` depth of field
//!   driven by DAO's live conversation/cutscene `da_dof` focus parameters, replacing DAO's
//!   half-resolution 7-tap `da_dof`.
//! - **SMAA**: Bevy's post-process Subpixel Morphological Anti-Aliasing (`SmaaPreset::High`) smoothing
//!   alpha-tested foliage, hair cards, and specular edges after tonemapping.
//! - **Sharpening (CAS)**: AMD FidelityFX Contrast-Adaptive Sharpening (`ContrastAdaptiveSharpening`)
//!   bringing out crisp texture detail after anti-aliasing and before Flash UI.

use crate::render::frame_draw::SEMANTICS;
use crate::render::material::character::DaoCharacter;
use crate::render::material::static_mesh::DaoStatic;
use crate::render::material::terrain::{DaoTerrain, DaoVista};
use crate::render::material::tree::DaoTree;
use crate::render::material::water::{DaoFlowingWater, DaoLava, DaoWater};
use crate::render::render_path::PathCamera;
use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::smaa::{Smaa, SmaaPreset};
use bevy::asset::AssetEventSystems;
use bevy::ecs::system::SystemParam;
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::post_process::dof::{DepthOfField, DepthOfFieldMode};
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::{ExtractedAssets, RenderAssets, prepare_assets};
use bevy::render::render_resource::TextureDimension;
use bevy::render::renderer::RenderDevice;
use bevy::render::texture::GpuImage;
use bevy::render::{Render, RenderApp, RenderSystems};
use paragon_core::rendering::frame_effects::FrameEffects;
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsColumn, ModOptionsRegistry, ModOptionsTab};
use std::collections::HashMap;

/// Mod ID used to register and persist graphics enhancements (`[Graphics]` in `paragon.ini`).
pub const GRAPHICS_MOD_ID: &str = "paragon_graphics";
/// Option key for post-process SMAA anti-aliasing.
pub const KEY_SMAA: &str = "EnhancedSmaa";
/// Option key for the unified distance-based LOD multiplier across trees, creatures, and terrain props.
pub const KEY_LOD_DISTANCE: &str = "LodDistance";
/// Option key for screen-space ambient occlusion (XeGTAO).
pub const KEY_AO: &str = "EnhancedAo";
/// Option key for HDR bloom mode.
pub const KEY_BLOOM: &str = "EnhancedBloom";
/// Option key for depth of field mode.
pub const KEY_DOF: &str = "EnhancedDof";

const LOD_DISTANCE_LABELS: &[&str] = &["1x", "2x", "4x", "8x", "Max"];
const AO_LABELS: &[&str] = &["Off", "Low", "Medium", "High"];
const BLOOM_LABELS: &[&str] = &["Vanilla", "Natural", "Highlights"];
const DOF_LABELS: &[&str] = &["Vanilla", "Bokeh", "Gaussian"];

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

/// Depth of field implementation active when dialogue, cutscenes, or mods request DoF.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum DofMode {
    /// DAO's original half-resolution 7-tap `da_dof`.
    Vanilla,
    /// Bevy's 2-pass physical hexagonal bokeh depth of field.
    #[default]
    Bokeh,
    /// Bevy's separable Gaussian physical depth of field.
    Gaussian,
}

impl DofMode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Vanilla,
            2 => Self::Gaussian,
            _ => Self::Bokeh,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::Vanilla => 0,
            Self::Bokeh => 1,
            Self::Gaussian => 2,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "vanilla" => Some(Self::Vanilla),
            "1" | "on" | "true" | "bokeh" => Some(Self::Bokeh),
            "2" | "gaussian" => Some(Self::Gaussian),
            _ => None,
        }
    }

    pub fn bevy_mode(self) -> Option<DepthOfFieldMode> {
        match self {
            Self::Vanilla => None,
            Self::Bokeh => Some(DepthOfFieldMode::Bokeh),
            Self::Gaussian => Some(DepthOfFieldMode::Gaussian),
        }
    }
}

/// Optional manual depth of field override for mods (e.g. Photo Cam) or inspection.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct DofOverride {
    pub focal_distance: f32,
    pub aperture_f_stops: f32,
    pub max_circle_of_confusion_diameter: f32,
    pub max_depth: f32,
}

/// Active graphics enhancement configuration shared between main world and render world.
#[derive(Resource, ExtractResource, Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(Resource)]
#[extract_app(RenderApp)]
pub struct GraphicsEnhancements {
    pub lod_distance: LodDistanceMode,
    pub ao: AoMode,
    pub anisotropy: AnisotropyMode,
    pub relief: bool,
    pub bloom: BloomMode,
    pub dof: DofMode,
    pub smaa: bool,
    pub sharpening: SharpeningMode,
    pub sun_shafts: SunShaftsMode,
    /// Optional manual DoF override that takes precedence over `da_dof` when [`Self::dof`] is not [`DofMode::Vanilla`].
    pub dof_override: Option<DofOverride>,
}

impl Default for GraphicsEnhancements {
    fn default() -> Self {
        Self {
            lod_distance: LodDistanceMode::default(),
            ao: AoMode::default(),
            anisotropy: AnisotropyMode::default(),
            relief: true,
            bloom: BloomMode::default(),
            dof: DofMode::default(),
            smaa: true,
            sharpening: SharpeningMode::default(),
            sun_shafts: SunShaftsMode::default(),
            dof_override: None,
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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct EnvOverrides {
    lod_distance: Option<LodDistanceMode>,
    ao: Option<AoMode>,
    anisotropy: Option<AnisotropyMode>,
    relief: Option<bool>,
    bloom: Option<BloomMode>,
    dof: Option<DofMode>,
    smaa: Option<bool>,
    sharpening: Option<SharpeningMode>,
    sun_shafts: Option<SunShaftsMode>,
}

impl EnvOverrides {
    pub(crate) fn from_lookup(text: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            lod_distance: text("PARAGON_LOD").as_deref().and_then(LodDistanceMode::parse_env),
            ao: text("PARAGON_AO").as_deref().and_then(AoMode::parse_env),
            anisotropy: text("PARAGON_AF").as_deref().and_then(AnisotropyMode::parse_env),
            relief: text("PARAGON_RELIEF").as_deref().and_then(parse_bool_env),
            bloom: text("PARAGON_BLOOM").as_deref().and_then(BloomMode::parse_env),
            dof: text("PARAGON_DOF").as_deref().and_then(DofMode::parse_env),
            smaa: text("PARAGON_SMAA").as_deref().and_then(parse_bool_env),
            sharpening: text("PARAGON_SHARPENING")
                .as_deref()
                .and_then(SharpeningMode::parse_env),
            sun_shafts: text("PARAGON_SUN_SHAFTS").as_deref().and_then(SunShaftsMode::parse_env),
        }
    }

    fn apply(self, target: &mut GraphicsEnhancements) {
        if let Some(lod_distance) = self.lod_distance {
            target.lod_distance = lod_distance;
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
        if let Some(bloom) = self.bloom {
            target.bloom = bloom;
        }
        if let Some(dof) = self.dof {
            target.dof = dof;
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
            "graphics enhancements: lod={:?}, ao={:?}, af={:?}, relief={}, bloom={:?}, dof={:?}, smaa={}, cas={:?}, sun_shafts={:?}",
            initial.lod_distance,
            initial.ao,
            initial.anisotropy,
            initial.relief,
            initial.bloom,
            initial.dof,
            initial.smaa,
            initial.sharpening,
            initial.sun_shafts,
        );
        app.register_type::<LodDistanceMode>()
            .register_type::<AoMode>()
            .register_type::<AnisotropyMode>()
            .register_type::<SharpeningMode>()
            .register_type::<SunShaftsMode>()
            .register_type::<BloomMode>()
            .register_type::<DofMode>()
            .register_type::<DofOverride>()
            .register_type::<GraphicsEnhancements>()
            .insert_resource(initial)
            .add_plugins(ExtractResourcePlugin::<GraphicsEnhancements>::default())
            .add_systems(Startup, register_graphics_options)
            .add_systems(
                Update,
                (sync_graphics_options, sync_bevy_bloom, sync_bevy_smaa, sync_bevy_cas).chain(),
            )
            .add_systems(
                PostUpdate,
                (
                    sync_bevy_dof.after(crate::render::frame::tick),
                    sync_anisotropy_materials
                        .after(crate::render::render_path::apply_materials)
                        .before(AssetEventSystems),
                ),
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
    registry: Option<ResMut<ModOptionsRegistry>>,
    enhancements: Res<GraphicsEnhancements>,
) {
    let Some(mut registry) = registry else {
        return;
    };
    registry.register_section(ModOptionSection {
        mod_id: GRAPHICS_MOD_ID.to_owned(),
        title: "Graphics".to_owned(),
        tab: ModOptionsTab::Paragon,
        column: Some(ModOptionsColumn::Right),
        entries: vec![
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
                KEY_DOF,
                "Depth of field",
                "Background blur in conversations and cutscenes.",
                DOF_LABELS.iter().map(|s| (*s).to_owned()).collect(),
                enhancements.dof.to_choice(),
            ),
        ],
    });
}

fn sync_graphics_options(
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
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_AO) {
        next.ao = AoMode::from_choice(choice);
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_BLOOM) {
        next.bloom = BloomMode::from_choice(choice);
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_DOF) {
        next.dof = DofMode::from_choice(choice);
    }
    if let Some(settings) = settings {
        settings.graphics.enhancements.apply(&mut next);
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

fn sync_bevy_smaa(
    mut commands: Commands,
    enhancements: Res<GraphicsEnhancements>,
    cameras: Query<(Entity, Has<Smaa>), With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
    mut last_enabled: Local<Option<bool>>,
) {
    let enabled = enhancements.smaa;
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
    cameras: Query<(Entity, Has<ContrastAdaptiveSharpening>), With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
    mut last_mode: Local<Option<SharpeningMode>>,
) {
    let mode = enhancements.sharpening;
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

/// Parameters extracted from an active DAO `da_dof` `ComposeOnScreenDoF` step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DaoDofParams {
    pub far_fade: f32,
    pub focus_distance: f32,
    pub focal_radius: f32,
    pub focal_plane: f32,
    pub max_blur: f32,
}

/// Converts DAO's authored `da_dof` focus parameters into Bevy's physical [`DepthOfField`] lens model
/// at a 1080p reference viewport height.
pub fn dof_from_dao_params(params: DaoDofParams, mode: DepthOfFieldMode, fov_radians: f32) -> Option<DepthOfField> {
    dof_from_dao_params_for_height(params, mode, fov_radians, 1080.0)
}

/// Converts DAO's authored `da_dof` focus parameters into Bevy's physical [`DepthOfField`] lens model,
/// using the active camera's vertical `fov_radians` and physical `viewport_height` (pixels) so
/// telephoto lenses, wide-zone cutscenes, and HiDPI/Retina displays all get consistent bokeh.
pub fn dof_from_dao_params_for_height(
    params: DaoDofParams,
    mode: DepthOfFieldMode,
    fov_radians: f32,
    viewport_height: f32,
) -> Option<DepthOfField> {
    // Super 35 cinema sensor (18.66mm), matching Bevy's `DepthOfField` default.
    const SENSOR_HEIGHT: f32 = 0.01866;
    const REF_VIEWPORT_HEIGHT: f32 = 1080.0;
    // Maximum CoC diameter (in 1080p pixels) allowed across the focused subject's head/shoulders.
    const SUBJECT_EDGE_COC_PX: f32 = 1.5;

    if !params.max_blur.is_finite()
        || params.max_blur <= 0.001
        || !params.focus_distance.is_finite()
        || params.focus_distance <= 0.01
    {
        return None;
    }

    let fov = fov_radians.clamp(0.1, 2.5);
    let focal_length = 0.5 * SENSOR_HEIGHT / (0.5 * fov).tan();

    let raw_focus = params.focus_distance.max(0.25);
    let radius = params.focal_radius.max(0.0);
    let max_blur = params.max_blur.clamp(0.05, 1.0);
    // Nonlinear ramp so DAO's common dialogue `MaxBlur = 0.5` still yields clear cinematic bokeh.
    let blur_strength = max_blur.powf(0.75);

    // Anchor focus directly on DAO's authored `fFocusDistance` (the speaker's face in close-ups).
    let focus = raw_focus;
    let far_sharp = (raw_focus + radius).max(focus + 0.1);
    let far_distance = (far_sharp + params.far_fade.max(0.5)).max(focus + 0.5);

    let lens_factor = (focal_length * focal_length / SENSOR_HEIGHT) * REF_VIEWPORT_HEIGHT;
    let denom_focus = (focus - focal_length).max(0.1);

    // Target visible cinematic bokeh (~11px at MaxBlur=0.5, ~18px at MaxBlur=1.0, at 1080p) at
    // `far_distance` (`focus + radius + far_fade`). Because `lens_factor` scales as `focal_length²`,
    // narrow telephoto lenses stop down automatically to maintain the same physical blur envelope.
    let far_coc_fraction = (far_distance - focus) / (far_distance * denom_focus);
    let target_far_coc_px = 18.0 * blur_strength;
    let aperture_for_far = lens_factor * far_coc_fraction / target_far_coc_px;

    // Guard subject sharpness without killing background bokeh: in thin-lens optics, forcing sub-pixel
    // CoC at `focus - radius` mathematically caps infinity CoC to `(focus - radius) / radius * edge`
    // (~1.2px on typical DAO conversations where `radius ≈ 0.35 * focus`). For normal focus shots
    // (`radius <= focus`) we guard the subject's head/shoulders (`±min(0.25 * radius, 0.25 m)`), and
    // only widen the foreground guard when `radius > focus` (deep-focus / wide-zone shots where the
    // artist wanted the entire foreground from camera to subject crisp).
    let base_subject_half = (radius * 0.25).min(0.25);
    let wide_t = ((radius / focus) - 1.0).clamp(0.0, 1.0);
    let subject_half = base_subject_half + (focus * 0.45 - base_subject_half).max(0.0) * wide_t;
    let near_subject = (focus - subject_half).max(focus * 0.55).max(0.35);
    let near_coc_fraction = (focus - near_subject).max(0.0) / (near_subject * denom_focus);
    let aperture_for_subject = lens_factor * near_coc_fraction / SUBJECT_EDGE_COC_PX;

    let aperture_f_stops = aperture_for_far.max(aperture_for_subject).clamp(1.4, 128.0);
    // Bevy's `max_circle_of_confusion_diameter` is in physical framebuffer pixels, so scale with
    // actual viewport height so HiDPI/Retina displays don't prematurely clip bokeh radius.
    let height_scale = (viewport_height / REF_VIEWPORT_HEIGHT).max(1.0);
    let max_coc_diameter = ((24.0 * blur_strength).clamp(8.0, 26.0) * height_scale).min(48.0);
    let max_depth = if params.focal_plane.is_finite() && params.focal_plane > focus + 1.0 {
        params.focal_plane.min(200.0)
    } else {
        (focus + 60.0).min(200.0)
    };

    Some(DepthOfField {
        mode,
        focal_distance: focus,
        sensor_height: SENSOR_HEIGHT,
        aperture_f_stops,
        max_circle_of_confusion_diameter: max_coc_diameter,
        max_depth,
    })
}

#[derive(Clone, Copy, PartialEq)]
struct AppliedDofKey {
    mode: DepthOfFieldMode,
    focal_distance: u32,
    sensor_height: u32,
    aperture_f_stops: u32,
    max_coc: u32,
    max_depth: u32,
}

impl AppliedDofKey {
    fn of(dof: DepthOfField) -> Self {
        Self {
            mode: dof.mode,
            focal_distance: dof.focal_distance.to_bits(),
            sensor_height: dof.sensor_height.to_bits(),
            aperture_f_stops: dof.aperture_f_stops.to_bits(),
            max_coc: dof.max_circle_of_confusion_diameter.to_bits(),
            max_depth: dof.max_depth.to_bits(),
        }
    }
}

fn sync_bevy_dof(
    mut commands: Commands,
    enhancements: Res<GraphicsEnhancements>,
    effects: Option<Res<FrameEffects>>,
    cameras: Query<(Entity, Has<DepthOfField>, Option<&Projection>, Option<&Camera>), With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
    mut last_applied: Local<Option<AppliedDofKey>>,
) {
    let fov_radians = cameras
        .iter()
        .find_map(|(_, _, projection, _)| match projection {
            Some(Projection::Perspective(p)) => Some(p.fov),
            _ => None,
        })
        .unwrap_or(std::f32::consts::FRAC_PI_4);
    let viewport_height = cameras
        .iter()
        .find_map(|(_, _, _, cam)| cam?.physical_viewport_size().map(|s| s.y as f32))
        .unwrap_or(1080.0);

    let desired = enhancements.dof.bevy_mode().and_then(|mode| {
        if let Some(ov) = enhancements.dof_override {
            Some(DepthOfField {
                mode,
                focal_distance: ov.focal_distance.max(0.1),
                sensor_height: 0.01866,
                aperture_f_stops: ov.aperture_f_stops.clamp(0.5, 64.0),
                max_circle_of_confusion_diameter: ov.max_circle_of_confusion_diameter.clamp(4.0, 64.0),
                max_depth: ov.max_depth.max(1.0),
            })
        } else {
            let [far_fade, focus_distance, focal_radius, focal_plane, max_blur] =
                effects.as_ref()?.active_semantic_literals::<5>(|semantic| {
                    SEMANTICS.get(semantic).is_some_and(|s| s.entry == "dof_compose")
                })?;
            let params = DaoDofParams {
                far_fade,
                focus_distance,
                focal_radius,
                focal_plane,
                max_blur,
            };
            dof_from_dao_params_for_height(params, mode, fov_radians, viewport_height)
        }
    });

    let key = desired.map(AppliedDofKey::of);
    if *last_applied == key && added.is_empty() {
        return;
    }
    *last_applied = key;

    for (entity, has_dof, _, _) in &cameras {
        match desired {
            Some(dof) => {
                commands.entity(entity).insert(dof);
            }
            None if has_dof => {
                commands.entity(entity).remove::<DepthOfField>();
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

        assert_eq!(DofMode::parse_env("off"), Some(DofMode::Vanilla));
        assert_eq!(DofMode::parse_env("bokeh"), Some(DofMode::Bokeh));
        assert_eq!(DofMode::parse_env("gaussian"), Some(DofMode::Gaussian));
        assert_eq!(DofMode::parse_env("nope"), None);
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
    fn dao_dof_conversion_maps_dialogue_focus_and_ignores_zero_blur() {
        let inactive = DaoDofParams {
            far_fade: 4.0,
            focus_distance: 2.0,
            focal_radius: 0.5,
            focal_plane: 100.0,
            max_blur: 0.0,
        };
        assert!(dof_from_dao_params(inactive, DepthOfFieldMode::Bokeh, std::f32::consts::FRAC_PI_4).is_none());

        let dialogue = DaoDofParams {
            far_fade: 4.0,
            focus_distance: 2.0,
            focal_radius: 0.5,
            focal_plane: 100.0,
            max_blur: 0.8,
        };
        let dof = dof_from_dao_params(dialogue, DepthOfFieldMode::Bokeh, std::f32::consts::FRAC_PI_4)
            .expect("active dialogue dof");
        assert_eq!(dof.mode, DepthOfFieldMode::Bokeh);
        assert_eq!(dof.focal_distance, 2.0);
        assert!((1.4..=64.0).contains(&dof.aperture_f_stops));
        assert!((8.0..=26.0).contains(&dof.max_circle_of_confusion_diameter));
        assert_eq!(dof.max_depth, 100.0);

        // Telephoto cutscene lens stops down proportionally so the sharp zone does not collapse.
        let tele = dof_from_dao_params(dialogue, DepthOfFieldMode::Bokeh, 0.35).expect("telephoto dof");
        assert!(tele.aperture_f_stops > dof.aperture_f_stops * 2.0);

        // Real DAO dialogue shot (`morrigan_main.dlg` line 589: 45° horiz / 28.1° vert FOV,
        // focus=1.93m, radius=0.70m, far_fade=4.73m, max_blur=0.50) must produce genuine visible
        // background bokeh (~10+ px at 1080p) while keeping Morrigan's face/shoulders crisp, and
        // scale `max_circle_of_confusion_diameter` on HiDPI/Retina viewports.
        let morrigan = DaoDofParams {
            far_fade: 4.727_044,
            focus_distance: 1.931_761,
            focal_radius: 0.7,
            focal_plane: 100.0,
            max_blur: 0.5,
        };
        let morrigan_fov = 28.1_f32.to_radians();
        let m1080 = dof_from_dao_params_for_height(morrigan, DepthOfFieldMode::Bokeh, morrigan_fov, 1080.0)
            .expect("morrigan dof");
        let f_len = 0.5 * m1080.sensor_height / (0.5 * morrigan_fov).tan();
        let coc_at = |depth: f32| {
            let scale = f_len * f_len / (m1080.sensor_height * m1080.aperture_f_stops);
            (scale * (depth - m1080.focal_distance).abs() / (depth * (m1080.focal_distance - f_len))) * 1080.0
        };
        assert!(
            coc_at(20.0) >= 10.0,
            "background houses at 20m must have clearly visible bokeh (>=10px), got {:.2}px (f/{:.1})",
            coc_at(20.0),
            m1080.aperture_f_stops
        );
        assert!(
            coc_at(1.80) <= 2.0 && coc_at(2.08) <= 2.0,
            "speaker face/shoulders (±15cm) must stay crisp, got {:.2}px / {:.2}px",
            coc_at(1.80),
            coc_at(2.08)
        );
        let m_retina = dof_from_dao_params_for_height(morrigan, DepthOfFieldMode::Bokeh, morrigan_fov, 1890.0)
            .expect("morrigan retina dof");
        assert!(
            m_retina.max_circle_of_confusion_diameter > m1080.max_circle_of_confusion_diameter * 1.5,
            "Retina viewport must scale max_coc proportionally ({} vs {})",
            m_retina.max_circle_of_confusion_diameter,
            m1080.max_circle_of_confusion_diameter
        );

        // Wide sharp-zone cutscene (`focus < radius`) stays anchored on the authored focus distance
        // so close-up foreground NPCs are not shifted behind the focal plane.
        let wide_zone = DaoDofParams {
            far_fade: 8.0,
            focus_distance: 1.0,
            focal_radius: 4.0,
            focal_plane: 100.0,
            max_blur: 0.8,
        };
        let wide_dof =
            dof_from_dao_params(wide_zone, DepthOfFieldMode::Gaussian, std::f32::consts::FRAC_PI_4).expect("wide dof");
        assert!((wide_dof.focal_distance - 1.0).abs() < 1e-4);
        assert!(wide_dof.aperture_f_stops > 2.0);
    }

    #[test]
    fn graphics_options_register_on_paragon_right_sync_live_and_restore_defaults() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .insert_resource(GraphicsEnhancements::default())
            .add_systems(Startup, register_graphics_options)
            .add_systems(
                Update,
                (sync_graphics_options, sync_bevy_bloom, sync_bevy_smaa, sync_bevy_cas).chain(),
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
        assert_eq!(section.entries.len(), 5);
        assert_eq!(
            app.world().resource::<GraphicsEnhancements>().lod_distance,
            LodDistanceMode::X2
        );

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
            reg.set_choice(GRAPHICS_MOD_ID, KEY_DOF, DofMode::Gaussian.to_choice());
            reg.set_bool(GRAPHICS_MOD_ID, KEY_SMAA, false);
        }
        app.update();
        let enh = *app.world().resource::<GraphicsEnhancements>();
        assert_eq!(enh.lod_distance, LodDistanceMode::Max);
        assert_eq!(enh.bloom, BloomMode::Vanilla);
        assert_eq!(enh.ao, AoMode::High);
        assert_eq!(enh.dof, DofMode::Gaussian);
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
        assert_eq!(
            enh.sharpening,
            SharpeningMode::Subtle,
            "Sharpening stays at Subtle default"
        );
        assert!(!enh.smaa);
        assert!(!app.world().entity(cam).contains::<Bloom>());
        assert!(!app.world().entity(cam).contains::<Smaa>());
        assert!(app.world().entity(cam).contains::<ContrastAdaptiveSharpening>());

        {
            let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
            reg.set_choice(GRAPHICS_MOD_ID, KEY_LOD_DISTANCE, LodDistanceMode::X8.to_choice());
            reg.set_choice(GRAPHICS_MOD_ID, KEY_BLOOM, BloomMode::Highlights.to_choice());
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
    fn dof_override_attaches_and_removes_depth_of_field_on_camera() {
        let mut app = App::new();
        app.insert_resource(GraphicsEnhancements {
            dof: DofMode::Bokeh,
            dof_override: Some(DofOverride {
                focal_distance: 3.5,
                aperture_f_stops: 2.0,
                max_circle_of_confusion_diameter: 24.0,
                max_depth: 80.0,
            }),
            ..default()
        })
        .add_systems(Update, sync_bevy_dof);

        let cam = app.world_mut().spawn((Camera3d::default(), PathCamera)).id();
        app.update();
        let dof = app.world().entity(cam).get::<DepthOfField>().expect("bokeh dof");
        assert_eq!(dof.mode, DepthOfFieldMode::Bokeh);
        assert_eq!(dof.focal_distance, 3.5);

        app.world_mut().resource_mut::<GraphicsEnhancements>().dof = DofMode::Vanilla;
        app.update();
        assert!(!app.world().entity(cam).contains::<DepthOfField>());
    }

    #[test]
    fn dof_from_dao_params_keeps_closeup_telephoto_subject_in_focus() {
        let params = DaoDofParams {
            far_fade: 5.0,
            focus_distance: 1.2,
            focal_radius: 3.0,
            focal_plane: 100.0,
            max_blur: 0.85,
        };
        let fov = 13.0_f32.to_radians();
        let dof = dof_from_dao_params(params, DepthOfFieldMode::Bokeh, fov).expect("active dof");
        assert!(
            (dof.focal_distance - 1.2).abs() < 1e-4,
            "focus should stay anchored on close-up subject, got {}",
            dof.focal_distance
        );
        assert!(
            dof.aperture_f_stops > 64.0,
            "telephoto close-up needs high f-stop (> 64) to keep foreground crisp, got {}",
            dof.aperture_f_stops
        );
    }
}
