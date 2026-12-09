//! Modern Bevy post-processing and shadow enhancements over the vanilla HDR render path.
//!
//! Provides toggleable upgrades exposed natively on the Video tab of Dragon Age's Options menu
//! (`ModOptionsTab::Video`) and via environment variables (`PARAGON_BLOOM`, `PARAGON_SHADOWS`,
//! `PARAGON_DOF`) for live A/B comparison against the vanilla 2009 passes:
//! - **HDR Bloom**: Bevy's energy-conserving mipchain bloom (`Bloom`) running on linear HDR prior
//!   to DAO's color grading, replacing DAO's 7-tap `DABloom`.
//! - **Sun Shadows**: Higher-resolution 2K/4K shadow maps with extended cascade reaches, 16-tap
//!   Vogel-disk bilinear PCF, and smooth cascade cross-fade in `dao_shadow.wesl`.
//! - **Depth of Field**: Bevy's physical hexagonal `Bokeh` or separable `Gaussian` depth of field
//!   driven by DAO's live conversation/cutscene `da_dof` focus parameters, replacing DAO's
//!   half-resolution 7-tap `da_dof`.

use crate::render::frame_draw::SEMANTICS;
use crate::render::render_path::PathCamera;
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::post_process::dof::{DepthOfField, DepthOfFieldMode};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use paragon_core::rendering::frame_effects::{FrameEffects, PlannedStep, PlannedValue};
use paragon_plugin::options::{ModOptionEntry, ModOptionSection, ModOptionsRegistry, ModOptionsTab};

/// Mod ID used to register and persist graphics enhancements on the Video options tab.
pub const GRAPHICS_MOD_ID: &str = "paragon_graphics";
/// Option key for HDR bloom mode.
pub const KEY_BLOOM: &str = "EnhancedBloom";
/// Option key for sun shadow quality mode.
pub const KEY_SHADOWS: &str = "EnhancedShadows";
/// Option key for depth of field mode.
pub const KEY_DOF: &str = "EnhancedDof";

const BLOOM_LABELS: &[&str] = &["Vanilla", "Natural", "Highlights"];
const SHADOW_LABELS: &[&str] = &["Vanilla", "Enhanced (2K)", "Ultra (4K)"];
const DOF_LABELS: &[&str] = &["Vanilla", "Bokeh", "Gaussian"];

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
                intensity: 0.12,
                low_frequency_boost: 0.60,
                low_frequency_boost_curvature: 0.92,
                high_pass_frequency: 1.0,
                prefilter: BloomPrefilter {
                    threshold: 0.0,
                    threshold_softness: 0.0,
                },
                composite_mode: BloomCompositeMode::EnergyConserving,
                ..Bloom::NATURAL
            }),
            Self::Highlights => Some(Bloom {
                intensity: 0.08,
                low_frequency_boost: 0.70,
                low_frequency_boost_curvature: 0.95,
                high_pass_frequency: 1.0,
                prefilter: BloomPrefilter {
                    threshold: 0.85,
                    threshold_softness: 0.35,
                },
                composite_mode: BloomCompositeMode::Additive,
                ..Bloom::OLD_SCHOOL
            }),
        }
    }
}

/// Sun shadow map resolution, reach, and PCF filtering mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum ShadowMode {
    /// DAO's original 512/1024 shadow maps, fixed taps, and near-cover blur.
    Vanilla,
    /// 2048x2048 shadow maps, 18m/60m base reaches, and 16-tap Vogel-disk bilinear PCF.
    #[default]
    Enhanced2048,
    /// 4096x4096 shadow maps, 20m/75m base reaches, and 16-tap Vogel-disk bilinear PCF.
    Ultra4096,
}

impl ShadowMode {
    pub fn from_choice(index: usize) -> Self {
        match index {
            0 => Self::Vanilla,
            2 => Self::Ultra4096,
            _ => Self::Enhanced2048,
        }
    }

    pub fn to_choice(self) -> usize {
        match self {
            Self::Vanilla => 0,
            Self::Enhanced2048 => 1,
            Self::Ultra4096 => 2,
        }
    }

    pub fn parse_env(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "vanilla" => Some(Self::Vanilla),
            "1" | "on" | "true" | "enhanced" | "2048" | "2k" => Some(Self::Enhanced2048),
            "2" | "ultra" | "4096" | "4k" => Some(Self::Ultra4096),
            _ => None,
        }
    }

    /// Shadow map side length in texels when enhanced shadows are active.
    pub fn map_size(self) -> Option<usize> {
        match self {
            Self::Vanilla => None,
            Self::Enhanced2048 => Some(2048),
            Self::Ultra4096 => Some(4096),
        }
    }

    /// Near and far cascade base reaches in meters when enhanced shadows are active.
    pub fn base_reaches(self) -> Option<(f32, f32)> {
        match self {
            Self::Vanilla => None,
            Self::Enhanced2048 => Some((18.0, 60.0)),
            Self::Ultra4096 => Some((20.0, 75.0)),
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
#[derive(Resource, ExtractResource, Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(Resource)]
#[extract_app(RenderApp)]
pub struct GraphicsEnhancements {
    pub bloom: BloomMode,
    pub shadows: ShadowMode,
    pub dof: DofMode,
    /// Optional manual DoF override that takes precedence over `da_dof` when [`Self::dof`] is not [`DofMode::Vanilla`].
    pub dof_override: Option<DofOverride>,
}

/// Explicit environment variable overrides captured at startup.
#[derive(Resource, Clone, Copy, Debug, Default)]
struct EnvOverrides {
    bloom: Option<BloomMode>,
    shadows: Option<ShadowMode>,
    dof: Option<DofMode>,
}

impl EnvOverrides {
    fn from_env() -> Self {
        Self {
            bloom: std::env::var("PARAGON_BLOOM")
                .ok()
                .as_deref()
                .and_then(BloomMode::parse_env),
            shadows: std::env::var("PARAGON_SHADOWS")
                .ok()
                .as_deref()
                .and_then(ShadowMode::parse_env),
            dof: std::env::var("PARAGON_DOF")
                .ok()
                .as_deref()
                .and_then(DofMode::parse_env),
        }
    }

    fn apply(self, target: &mut GraphicsEnhancements) {
        if let Some(bloom) = self.bloom {
            target.bloom = bloom;
        }
        if let Some(shadows) = self.shadows {
            target.shadows = shadows;
        }
        if let Some(dof) = self.dof {
            target.dof = dof;
        }
    }
}

/// Registers graphics enhancement options on the Video tab and synchronizes Bevy post-processing
/// components on the main 3D camera.
pub struct GraphicsEnhancementsPlugin;

impl Plugin for GraphicsEnhancementsPlugin {
    fn build(&self, app: &mut App) {
        let env_overrides = EnvOverrides::from_env();
        let mut initial = GraphicsEnhancements::default();
        env_overrides.apply(&mut initial);
        info!(
            "graphics enhancements: bloom={:?}, shadows={:?}, dof={:?}",
            initial.bloom, initial.shadows, initial.dof
        );
        app.register_type::<BloomMode>()
            .register_type::<ShadowMode>()
            .register_type::<DofMode>()
            .register_type::<DofOverride>()
            .register_type::<GraphicsEnhancements>()
            .insert_resource(env_overrides)
            .insert_resource(initial)
            .add_plugins(ExtractResourcePlugin::<GraphicsEnhancements>::default())
            .add_systems(Startup, register_video_options)
            .add_systems(Update, (sync_video_options, sync_bevy_bloom).chain())
            .add_systems(PostUpdate, sync_bevy_dof);
    }
}

fn register_video_options(registry: Option<ResMut<ModOptionsRegistry>>, enhancements: Res<GraphicsEnhancements>) {
    let Some(mut registry) = registry else {
        return;
    };
    registry.register_section(ModOptionSection {
        mod_id: GRAPHICS_MOD_ID.to_owned(),
        title: "Graphics Enhancements".to_owned(),
        tab: ModOptionsTab::Video,
        column: None,
        entries: vec![
            ModOptionEntry::choice(
                KEY_BLOOM,
                "HDR bloom",
                "Uses Bevy's linear HDR mipchain bloom instead of the original 7-tap glow.",
                BLOOM_LABELS.iter().map(|s| (*s).to_owned()).collect(),
                enhancements.bloom.to_choice(),
            ),
            ModOptionEntry::choice(
                KEY_SHADOWS,
                "Sun shadows",
                "Higher-resolution sun shadow maps with 16-tap Vogel-disk PCF filtering.",
                SHADOW_LABELS.iter().map(|s| (*s).to_owned()).collect(),
                enhancements.shadows.to_choice(),
            ),
            ModOptionEntry::choice(
                KEY_DOF,
                "Depth of field",
                "Uses Bevy's physical bokeh or Gaussian depth of field in conversations and cutscenes.",
                DOF_LABELS.iter().map(|s| (*s).to_owned()).collect(),
                enhancements.dof.to_choice(),
            ),
        ],
    });
}

fn sync_video_options(
    registry: Option<Res<ModOptionsRegistry>>,
    env_overrides: Res<EnvOverrides>,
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
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_BLOOM) {
        next.bloom = BloomMode::from_choice(choice);
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_SHADOWS) {
        next.shadows = ShadowMode::from_choice(choice);
    }
    if let Some(choice) = registry.get_choice(GRAPHICS_MOD_ID, KEY_DOF) {
        next.dof = DofMode::from_choice(choice);
    }
    env_overrides.apply(&mut next);
    if next != *enhancements {
        *enhancements = next;
    }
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

/// Parameters extracted from an active DAO `da_dof` `ComposeOnScreenDoF` step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DaoDofParams {
    pub far_fade: f32,
    pub focus_distance: f32,
    pub focal_radius: f32,
    pub focal_plane: f32,
    pub max_blur: f32,
}

fn active_dao_dof_in_steps(steps: &[PlannedStep]) -> Option<DaoDofParams> {
    let literal = |values: &[PlannedValue], index: usize| match values.get(index) {
        Some(PlannedValue::Literal(v)) => Some(*v),
        _ => None,
    };
    steps.iter().rev().find_map(|step| {
        let PlannedStep::Draw(draw) = step else {
            return None;
        };
        if SEMANTICS.get(draw.semantic)?.entry != "dof_compose" {
            return None;
        }
        Some(DaoDofParams {
            far_fade: literal(&draw.values, 0)?,
            focus_distance: literal(&draw.values, 1)?,
            focal_radius: literal(&draw.values, 2)?,
            focal_plane: literal(&draw.values, 3)?,
            max_blur: literal(&draw.values, 4)?,
        })
    })
}

/// Converts DAO's authored `da_dof` focus parameters into Bevy's physical [`DepthOfField`] lens model,
/// using the active camera's vertical `fov_radians` so telephoto cutscene lenses match DAO's sharp zone.
pub fn dof_from_dao_params(params: DaoDofParams, mode: DepthOfFieldMode, fov_radians: f32) -> Option<DepthOfField> {
    // Super 35 cinema sensor (18.66mm), matching Bevy's `DepthOfField` default.
    const SENSOR_HEIGHT: f32 = 0.01866;
    const REF_VIEWPORT_HEIGHT: f32 = 1080.0;
    // Maximum CoC (in 1080p pixels) allowed at the boundary of DAO's `fFocalRadius` sharp zone.
    const SHARP_ZONE_EDGE_COC_PX: f32 = 1.25;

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

    // Center focus inside DAO's sharp interval `[max(0.5, focus - radius), focus + radius]`
    // so cutscenes with `focus < radius` keep foreground subjects sharp.
    let near_sharp = (raw_focus - radius).max(0.5);
    let far_sharp = (raw_focus + radius).max(near_sharp + 0.1);
    let focus = 0.5 * (near_sharp + far_sharp);
    let half_sharp = 0.5 * (far_sharp - near_sharp);
    let far_distance = (far_sharp + params.far_fade.max(0.5)).max(focus + 0.5);

    let lens_factor = (focal_length * focal_length / SENSOR_HEIGHT) * REF_VIEWPORT_HEIGHT;
    let denom_focus = (focus - focal_length).max(0.1);

    // Target gentle cinematic blur (~9px at 1080p) at `far_distance`, while stopping down enough
    // to keep DAO's entire `fFocalRadius` sharp zone crisp even on narrow telephoto cutscene lenses.
    let far_coc_fraction = (far_distance - focus) / (far_distance * denom_focus);
    let target_far_coc_px = 9.0 * max_blur;
    let aperture_for_far = lens_factor * far_coc_fraction / target_far_coc_px;

    let edge_coc_fraction = half_sharp / (far_sharp * denom_focus);
    let aperture_for_sharp_zone = lens_factor * edge_coc_fraction / SHARP_ZONE_EDGE_COC_PX;

    let aperture_f_stops = aperture_for_far.max(aperture_for_sharp_zone).clamp(2.0, 64.0);
    let max_coc_diameter = (16.0 * max_blur).clamp(4.0, 18.0);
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
    cameras: Query<(Entity, Has<DepthOfField>, Option<&Projection>), With<PathCamera>>,
    added: Query<Entity, Added<PathCamera>>,
    mut last_applied: Local<Option<AppliedDofKey>>,
) {
    let fov_radians = cameras
        .iter()
        .find_map(|(_, _, projection)| match projection {
            Some(Projection::Perspective(p)) => Some(p.fov),
            _ => None,
        })
        .unwrap_or(std::f32::consts::FRAC_PI_4);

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
            let plan = effects.as_ref()?.plan();
            let params = active_dao_dof_in_steps(&plan.steps)?;
            dof_from_dao_params(params, mode, fov_radians)
        }
    });

    let key = desired.map(AppliedDofKey::of);
    if *last_applied == key && added.is_empty() {
        return;
    }
    *last_applied = key;

    for (entity, has_dof, _) in &cameras {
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

    #[test]
    fn env_parsers_accept_all_modes() {
        assert_eq!(BloomMode::parse_env("vanilla"), Some(BloomMode::Vanilla));
        assert_eq!(BloomMode::parse_env("0"), Some(BloomMode::Vanilla));
        assert_eq!(BloomMode::parse_env("natural"), Some(BloomMode::Natural));
        assert_eq!(BloomMode::parse_env("highlights"), Some(BloomMode::Highlights));
        assert_eq!(BloomMode::parse_env("unknown"), None);

        assert_eq!(ShadowMode::parse_env("vanilla"), Some(ShadowMode::Vanilla));
        assert_eq!(ShadowMode::parse_env("2048"), Some(ShadowMode::Enhanced2048));
        assert_eq!(ShadowMode::parse_env("ultra"), Some(ShadowMode::Ultra4096));
        assert_eq!(ShadowMode::parse_env("4k"), Some(ShadowMode::Ultra4096));
        assert_eq!(ShadowMode::parse_env("nope"), None);

        assert_eq!(DofMode::parse_env("off"), Some(DofMode::Vanilla));
        assert_eq!(DofMode::parse_env("bokeh"), Some(DofMode::Bokeh));
        assert_eq!(DofMode::parse_env("gaussian"), Some(DofMode::Gaussian));
        assert_eq!(DofMode::parse_env("nope"), None);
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
        assert!((2.0..=64.0).contains(&dof.aperture_f_stops));
        assert!((4.0..=18.0).contains(&dof.max_circle_of_confusion_diameter));
        assert_eq!(dof.max_depth, 100.0);

        // Telephoto cutscene lens stops down proportionally so the sharp zone does not collapse.
        let tele = dof_from_dao_params(dialogue, DepthOfFieldMode::Bokeh, 0.35).expect("telephoto dof");
        assert!(tele.aperture_f_stops > dof.aperture_f_stops * 2.0);

        // Wide sharp-zone cutscene (`focus < radius`) centers focus inside `[0.5, focus + radius]`.
        let wide_zone = DaoDofParams {
            far_fade: 8.0,
            focus_distance: 1.0,
            focal_radius: 4.0,
            focal_plane: 100.0,
            max_blur: 0.8,
        };
        let wide_dof =
            dof_from_dao_params(wide_zone, DepthOfFieldMode::Gaussian, std::f32::consts::FRAC_PI_4).expect("wide dof");
        assert!((wide_dof.focal_distance - 2.75).abs() < 1e-4);
        assert!(wide_dof.aperture_f_stops > 2.0);
    }

    #[test]
    fn video_options_sync_updates_enhancements_and_bloom_component() {
        let mut app = App::new();
        app.init_resource::<ModOptionsRegistry>()
            .insert_resource(EnvOverrides::default())
            .insert_resource(GraphicsEnhancements::default())
            .add_systems(Startup, register_video_options)
            .add_systems(Update, (sync_video_options, sync_bevy_bloom).chain());

        let cam = app.world_mut().spawn((Camera3d::default(), PathCamera)).id();
        app.update();
        assert!(app.world().entity(cam).contains::<Bloom>());

        app.world_mut().resource_mut::<ModOptionsRegistry>().set_choice(
            GRAPHICS_MOD_ID,
            KEY_BLOOM,
            BloomMode::Vanilla.to_choice(),
        );
        app.update();
        assert_eq!(app.world().resource::<GraphicsEnhancements>().bloom, BloomMode::Vanilla);
        assert!(!app.world().entity(cam).contains::<Bloom>());

        app.world_mut().resource_mut::<ModOptionsRegistry>().set_choice(
            GRAPHICS_MOD_ID,
            KEY_BLOOM,
            BloomMode::Highlights.to_choice(),
        );
        app.update();
        let bloom = app.world().entity(cam).get::<Bloom>().expect("highlights bloom");
        assert_eq!(bloom.composite_mode, BloomCompositeMode::Additive);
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
}
