//! The game's frame effects for the vanilla path (#358, #32), from its own `.ffx.xml` files (DAOLib #292, core's
//! `ffx::Read`; dev/FRAME_EFFECTS.md): which effects run, in what order, with what resources and parameters.
//! frame_draw.rs draws what this plans each frame, its shaders the ported semantics.
//!
//! - **A program** (`Program`) is an effect's file made ready: its float and vector resources, its targets, and its
//!   `EndFrame` stage as steps: a copy, or a draw of a material's semantic into a surface.
//! - **The three lists**, what runs of them and their values are core's (`paragon_core::rendering::frame_effects`), in
//!   the script world.
//!
//! Only the `EndFrame` stages are driven. The other events fall inside Bevy's main pass: da_copybackbuffer's
//! StaticGeomEnd copy, da_distortion and da_depth belong to the draw-order program (#293) and Paragon's distortion
//! family keeps its own way (#395, #369). What the files say they do, for the port of each:
//!
//! - **StaticGeomEnd** is the program's `StaticEnd` group (`trigger staticgeomend`), after the opaque groups, the water
//!   and the fading trees, before `Distortion` and `TransparentGeometry`: in Bevy's schedule between
//!   `main_opaque_pass_3d` and `main_transparent_pass_3d`. Its stages: da_copybackbuffer copies the back buffer to
//!   BackBufferCopy (`copy BACKBUFFER to BackBufferCopy filter NONE`, a StretchRect, which resolves multisampling), and
//!   da_distortion binds null at 1 and DistortionMask at 0 (cleared to 0.5, 0.5, 0.5, 0.705, with the back buffer's
//!   depth).
//! - **da_distortion** then has the `Distortion` and `Distortion_Diffuse` groups draw their meshes into DistortionMask,
//!   and at DistortionMaskEnd draws DADistortion.mat's ApplyDistortion over the back buffer from BackBufferCopy and the
//!   mask, copies the back buffer to BackBufferCopy and rebinds the back buffer. distortion_mask.rs has the mask, its
//!   draws and the composite, in the render graph between the opaque and the transparent pass (#377); the two copies
//!   after the composite are not driven.
//! - **da_depth** (enabled when antialiasing is off, 0x00459230) binds the second target "Depth" (backbuffer index 1,
//!   autoclear 0.34464, 0.99609, 0.996084, 0.705) at BeginFrame, rebinds it after DistortionMaskEnd and unbinds it at
//!   EndFrame: the scene shaders' oC1 is the distance over the focal plane. Paragon's depth of field reads Bevy's depth
//!   texture and works the distance out from it (frame_draw.rs, dao_dof.wesl), so nothing of da_depth is driven; the
//!   clear colour matters only to a pixel no shader wrote.
//!
//! The file's reading is core's `ffx::Read` (DAOLib FrameEffect.cpp, through paragon-assets), which holds the engine's
//! parsers: ParseFBEffectEvent 0x00455980, FBParseCopy 0x00460A40 (its filter word is read and no shipped file copies
//! across sizes, so a copy here is a same-size texture copy), FBParseBind 0x00460CE0, FBParseDump 0x00461190,
//! FBParseFilterLine 0x00461570, and the XML builder's StartResourceElement 0x00469980, OnCharacterData 0x00469BA0,
//! OnEndElement 0x00469CC0, ReadElementAttributes 0x00469E60 and OnStartElement 0x0046A1C0. A target's attributes are
//! core's `RenderTarget` (FBRenderTargetResource::ParseAttribute 0x00461640): its width and height are `parse_size`'s,
//! and of its flags only the sharing and whether it has a format or depth of its own are acted on, by name, below:
//! Create 0x00461C00 and AdoptShared 0x00461B30 reuse a registered shared target, and give an unshared one each load's
//! own texture (`paragon_core::rendering::frame_target`, through `file_read` and `loaded`). Every shipped target is
//! shared and A8R8G8B8 (the depth one, R32F, is not driven), so a target's format is the frame's.
//!
//! INFERRED (#169): a target's size follows the window where the game bakes `.width` at parse (whether a resize parses
//! again is unread; frame_draw.rs).

use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use paragon_assets::{FrameEffect, FrameEffectFile, FrameEffectResourceKind, Index};
use paragon_core::rendering::frame_effects::areas::{AreaRow, Grade};
use paragon_core::rendering::frame_effects::effect::Effect;
use paragon_core::rendering::frame_effects::effect_file::{
    EffectFiles, Program, RenderTarget, Runtime, Source, Step, TARGET_DEPTH, TARGET_FORMAT, TARGET_SHARED, TargetSize,
};
use paragon_core::rendering::frame_effects::{FrameEffects, PlannedStep};
use paragon_core::rendering::frame_target::{self, SharedTargets};
use paragon_core::rendering::shadow_maps::{ShadowMaps, graphics_detail_of, shadows_option_of};
use paragon_core::rendering::texture_manager::texture_manager_load_file;
use paragon_data::tables::AreaGrade;
use std::sync::Arc;

/// The camera the frame effects draw over: the vanilla path's (render_path.rs).
#[derive(Component, ExtractComponent, Clone, Copy, Debug, Default)]
#[extract_app(RenderApp)]
pub struct GameFrameEffects;

/// The `.arl`'s frame effects of the level shown, in the file's order (level.rs).
#[derive(Resource, Clone, Default)]
pub struct AreaFrameEffects(pub Vec<FrameEffect>);

pub(crate) fn register(app: &mut App) {
    crate::render::frame_draw::register(app);
    app.add_plugins(ExtractComponentPlugin::<GameFrameEffects>::default())
        .init_resource::<AreaFrameEffects>()
        .init_resource::<ColourCurves>()
        .add_systems(Startup, frame_buffer_effects_startup)
        .add_systems(
            Update,
            show_level_alone
                .after(crate::frame::WorldPassSet)
                .before(crate::frame::ModeUpdateSet),
        )
        .add_systems(
            PostUpdate,
            (cache_frame_parameters, tick, follow_curve)
                .chain()
                .after(crate::camera::CameraSystems::Apply)
                .before(bevy::asset::AssetEventSystems),
        );
}

/// A target resource as FBRenderTargetResource::Create 0x00461C00 reads it: its name and the flags its attributes set
/// (ParseAttribute 0x00461640).
fn render_target<'a>(name: &'a str, target: &RenderTarget) -> frame_target::RenderTarget<'a> {
    frame_target::RenderTarget {
        name,
        shared: target.flags & TARGET_SHARED != 0,
        own_texture: target.flags & (TARGET_FORMAT | TARGET_DEPTH) != 0,
    }
}

/// A file's effects as its builder leaves them, and of them the one a load by `name` takes. Each target is put through
/// FBRenderTargetResource::Create 0x00461C00 as it is read, effect by effect in the file's order, which registers the
/// shared ones made; a target Create refuses ends the file there (`SharedTargets::effects_created`, OnEndElement
/// 0x00469CC0), its effect and those after it not there.
fn file_read(
    name: &str,
    mut effects: Vec<FrameEffectFile>,
    shared_targets: &mut SharedTargets,
) -> Option<Arc<Program>> {
    let created = shared_targets.effects_created(effects.iter().map(|e| {
        e.resources
            .iter()
            .filter(|r| r.kind == FrameEffectResourceKind::RenderTarget)
            .map(|r| render_target(&r.id, &RenderTarget::from_attributes(&r.attributes)))
    }));
    if let Some(refused) = effects.get(created) {
        warn!(
            "{name}.ffx.xml: a target of {} has no format or depth and no shared target to adopt: read to there",
            refused.id
        );
    }
    effects.truncate(created);
    effects
        .iter()
        .find(|e| e.id.eq_ignore_ascii_case(name))
        .or_else(|| effects.first())
        .map(|e| Arc::new(compile(e)))
}

/// What reads an effect's file for the lists: the install's `<name>.ffx.xml` through DAOLib's reader and [`compile`].
pub struct InstallFiles<'a>(pub &'a Index);

impl EffectFiles for InstallFiles<'_> {
    fn load_effect_file(&mut self, name: &str, shared_targets: &mut SharedTargets) -> Option<Arc<Program>> {
        let read = self
            .0
            .read_shipped(&format!("{name}.ffx.xml"))
            .and_then(|bytes| paragon_assets::read_frame_effects(&bytes));
        match read {
            Ok(effects) => file_read(name, effects, shared_targets),
            Err(e) => {
                warn!("{name}.ffx.xml: {e}");
                None
            }
        }
    }
}

/// An area's row of the area table as core's area list takes it.
pub(crate) fn area_row(grade: &AreaGrade) -> AreaRow {
    AreaRow {
        curve: grade.curve.clone(),
        grade: Grade {
            brightness: grade.brightness,
            contrast: grade.contrast,
            hue: grade.hue,
            saturation: grade.saturation,
        },
    }
}

/// An area's list made, once, from its layout's effects and its row (core's `load_area`), under the area's name.
pub(crate) fn load_area(
    effects: &mut FrameEffects,
    area: &str,
    layout: &[FrameEffect],
    grade: Option<&AreaGrade>,
    install: &Index,
) {
    let row = grade.map(area_row);
    effects.load_area(
        area,
        layout.iter().map(|e| (e.name.as_str(), e.parameters.as_slice())),
        row.as_ref(),
        &mut InstallFiles(install),
    );
}

mod compile;
pub(crate) use compile::compile;

/// This frame's effects, for the render world: core's plan with the curve drawn through.
#[derive(Resource, Clone, Debug, Default)]
pub(crate) struct FramePlan {
    pub targets: Vec<TargetSize>,
    pub steps: Vec<PlannedStep>,
    pub curve: ColourCurve,
}

impl FramePlan {
    /// The frame's steps (core's plan) and the curve in force.
    pub(crate) fn of(effects: &FrameEffects, curves: &ColourCurves) -> Self {
        let plan = effects.plan();
        Self {
            targets: plan.targets,
            steps: plan.steps,
            curve: curves.in_force(),
        }
    }

    /// True when the active frame plan draws DAO's own depth of field (`da_dof`, e.g. during
    /// conversations or cutscenes).
    pub(crate) fn has_dof(&self) -> bool {
        self.steps.iter().any(|step| {
            matches!(
                step,
                PlannedStep::Draw(draw)
                    if crate::render::frame_draw::SEMANTICS[draw.semantic].family
                        == crate::render::frame_draw::Family::Dof
            )
        })
    }
}

/// `CClientOptions::ApplyChangedOptions` (0x005E1370) applies the saved rendering switches and
/// detail level together. Shadow maps keep independent change latches (the level can override
/// the switch). At startup they are initialized separately by `ShadowMaps::at_start`.
/// Returns whether the frame plan needs rebuilding. The menu applies display and texture changes.
pub fn apply_changed_options(
    effects: &mut FrameEffects,
    shadows: Option<&mut ShadowMaps>,
    options: &paragon_core::gui::panels::options::Options,
) -> bool {
    let detail = graphics_detail_of(options);
    if let Some(maps) = shadows {
        maps.sync_settings(shadows_option_of(options), detail);
    }
    effects.store_settings(options.number("VideoOptions.EnableFrameBufferEffects") != 0.0, detail)
}

/// The colour curves the frame is drawn through: the default, and the one core's current area names, loaded when it
/// changes.
#[derive(Resource, Default)]
pub struct ColourCurves {
    default: ColourCurve,
    /// The curve core names now and its loaded texture (`None` if loading failed so missing curves are not retried
    /// every frame); `None` when using the default curve.
    area: Option<(String, Option<ColourCurve>)>,
}

impl ColourCurves {
    fn in_force(&self) -> ColourCurve {
        self.area
            .as_ref()
            .and_then(|(_, curve)| curve.as_ref())
            .unwrap_or(&self.default)
            .clone()
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ColourCurve {
    pub image: Handle<Image>,
    pub white: Vec3,
}

impl Default for ColourCurve {
    fn default() -> Self {
        Self {
            image: Handle::default(),
            white: Vec3::ONE,
        }
    }
}

/// Find the first input each channel maps to white, using the same texel centres and linear
/// filtering as the shader at v = 0.5. A channel with no white keeps the full input range.
fn curve_white(picture: &paragon_assets::Picture) -> Vec3 {
    let width = picture.width as usize;
    let row = picture.height as usize / 2;
    let other_row = (picture.height as usize - 1) / 2;
    let sample = |x, channel| {
        let offset = x * 4 + channel;
        let a = picture.rgba[row * width * 4 + offset];
        let b = picture.rgba[other_row * width * 4 + offset];
        (f32::from(a) + f32::from(b)) * 0.5
    };
    Vec3::from_array(std::array::from_fn(|channel| {
        const WHITE: f32 = 254.5;
        let mut previous = sample(0, channel);
        if previous >= WHITE {
            return 0.5 / width as f32;
        }
        for x in 1..width {
            let next = sample(x, channel);
            if next >= WHITE {
                let fraction = (WHITE - previous) / (next - previous);
                return (x as f32 - 0.5 + fraction) / width as f32;
            }
            previous = next;
        }
        1.0
    }))
}

/// Recovers a smooth floating-point 1D grading curve from an 8-bit authored `.dds` LUT.
///
/// BioWare's 256×1 `cc_*.dds` curves were exported in 8-bit integer precision (often after
/// multiple 8-bit Photoshop curve/levels passes), leaving `+1/+3/+1/+3` sawtooth derivatives that
/// create concentric RGB Mach rings across smooth skies and moon/sun halos even in 16-bit HDR.
/// Box-constrained binomial smoothing keeps every interior entry within `±1.5/255` of the authored
/// byte (mean deviation `< 0.4/255`) while pinning exact black (`0`), exact white (`255`), and
/// endpoints so black crush, white point, and overall look are preserved.
fn dequantize_curve_channel(raw: &[f32]) -> Vec<f32> {
    const TOL: f32 = 1.5;
    const ITERS: usize = 64;
    let n = raw.len();
    if n < 16 {
        return raw.to_vec();
    }
    let mut cur = raw.to_vec();
    let mut next = vec![0.0; n];
    for _ in 0..ITERS {
        next[0] = raw[0];
        next[n - 1] = raw[n - 1];
        for i in 1..n - 1 {
            let r = raw[i];
            if r <= 0.0 || r >= 255.0 {
                next[i] = r;
            } else {
                let avg = 0.25 * cur[i - 1] + 0.5 * cur[i] + 0.25 * cur[i + 1];
                next[i] = avg.clamp((r - TOL).max(0.0), (r + TOL).min(255.0));
            }
        }
        std::mem::swap(&mut cur, &mut next);
    }
    cur
}

/// A colour curve out of the install (`cc_<area>.dds`, `da_defaultcc.dds`; 256 by 1 in the game's files), as stored and
/// whatever its size, from the file core's `texture_manager_load_file` gives: TextureManager::Load 0x00845D80 takes the
/// texture as it is, and loads `default_missing` (the global 0x00C39DA0, at 0x008461CA) for a name the install lacks.
/// So an area naming a curve the game lacks draws through default_missing, not the default curve
/// (GetColorCurveTextureRef 0x004560D0 takes the default only for no area curve), and so does the start-up's default
/// curve where da_defaultcc is missing.
fn curve_in_frame_space(picture: &paragon_assets::Picture) -> (Vec3, Image) {
    use bevy::asset::RenderAssetUsages;
    use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    let width = picture.width.max(1) as usize;
    let height = picture.height.max(1) as usize;
    let mut bytes = Vec::with_capacity(width * height * 8);
    let mut chan_in = vec![0.0_f32; width];
    let mut smoothed = [Vec::new(), Vec::new(), Vec::new()];
    for y in 0..height {
        let row = y * width * 4;
        for c in 0..3 {
            for x in 0..width {
                chan_in[x] = f32::from(picture.rgba[row + x * 4 + c]);
            }
            smoothed[c] = dequantize_curve_channel(&chan_in);
        }
        for x in 0..width {
            let a = f32::from(picture.rgba[row + x * 4 + 3]) / 255.0;
            for val in [
                smoothed[0][x] / 255.0,
                smoothed[1][x] / 255.0,
                smoothed[2][x] / 255.0,
                a,
            ] {
                bytes.extend_from_slice(&half::f16::from_f32(val).to_le_bytes());
            }
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: picture.width.max(1),
            height: picture.height.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Nearest,
        ..default()
    });
    (
        crate::render::frame_space::srgb_to_linear_rgb(curve_white(picture)),
        image,
    )
}

fn load_curve(install: &Index, images: &mut Assets<Image>, name: &str) -> Option<ColourCurve> {
    let file = texture_manager_load_file(name, |f| install.has(f))?;
    match install
        .read_shipped(&file)
        .and_then(|bytes| paragon_assets::Picture::decode(&bytes, false))
    {
        Ok(picture) => {
            let (white, image) = curve_in_frame_space(&picture);
            Some(ColourCurve {
                white,
                image: images.add(image),
            })
        }
        Err(e) => {
            warn!("{file}: {e}");
            None
        }
    }
}

/// The default colour curve's texture, the string 0x00AE74EC Startup 0x00458B10 loads at 0x00458CDA.
const DEFAULT_COLOR_CURVE: &str = "da_defaultcc";

/// The frame effects' start: `FrameBufferEffects::Startup` 0x00458B10 (the default curve da_defaultcc, 0x00458CDA, by
/// Load 0x00458D04 into the default slot 0x00C1EB20, so default_missing where the install lacks it, and the options'
/// detail level and switch, 0x00458EB0 and 0x00459128), the renderer's standard materials (`LoadStandardMaterials`
/// 0x004F8500 from `StartRenderer` at 0x00529DDD: DistortionMaskDiffuse.mat's da_distortion),
/// `ScreenFade::CreateEffects` 0x0064C630 and the dialogue mode's depth of field (`GameModeDialog::InitDepthOfField`
/// 0x0068FA70, the mode made with the game's modes). da_init, the initial effects the start-up would load, is no
/// resource of the game.
fn frame_buffer_effects_startup(
    install: Res<crate::world::level::Install>,
    mut images: ResMut<Assets<Image>>,
    mut curves: ResMut<ColourCurves>,
    mut effects: ResMut<FrameEffects>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    let options = crate::ui::options::load_from(settings.as_ref().and_then(|s| s.options_file.as_deref()));
    apply_changed_options(&mut effects, None, &options);
    if let Some(curve) = load_curve(&install.0, &mut images, DEFAULT_COLOR_CURVE) {
        curves.default = curve;
    }
    let mut files = InstallFiles(&install.0);
    effects.load_named_by_material("da_distortion", &mut files);
    effects.create_screen_fade(&mut files);
    effects.make_dialogue_dof(&paragon_data::dialogue_dof::values(&install.0), &mut files);
}

/// A level shown with no area of the game (the level viewer): its list made under the level's name and made current, as
/// an area's scene made active would, with the row `PARAGON_AREA_ID` gives.
fn show_level_alone(
    layout: Res<AreaFrameEffects>,
    level: Res<crate::world::level::LevelName>,
    shown: Res<crate::world::level::AreaToShow>,
    grade: Res<crate::render::grade::AreaGradeSetting>,
    install: Res<crate::world::level::Install>,
    mut effects: ResMut<FrameEffects>,
) {
    if !layout.is_changed() || shown.0.is_some() {
        return;
    }
    load_area(&mut effects, &level.0, &layout.0, grade.0.as_ref(), &install.0);
    effects.select_for_focus(&level.0);
    effects.set_scene_active(&level.0);
}

/// The curve core puts in force, loaded once it changes (`SetAreaColorCurve` 0x00458990: the area's curve loaded at
/// once, Load's flags 1, 0x004589B7, from the file core's `texture_manager_load_file` gives); the default where it
/// names none.
fn follow_curve(
    effects: Res<FrameEffects>,
    install: Option<Res<crate::world::level::Install>>,
    mut curves: ResMut<ColourCurves>,
    mut images: ResMut<Assets<Image>>,
    mut last_install: Local<Option<(usize, u64)>>,
) {
    let current_install = install
        .as_ref()
        .map(|i| (std::sync::Arc::as_ptr(&i.0) as usize, i.0.overlay_generation()));
    if let Some(current) = current_install {
        let switched = last_install.replace(current).is_some_and(|prev| prev != current);
        if switched {
            if let Some(install) = install.as_ref()
                && let Some(default_curve) = load_curve(&install.0, &mut images, DEFAULT_COLOR_CURVE)
            {
                curves.default = default_curve;
            }
            if curves.area.is_some() {
                curves.area = None;
            }
        }
    }
    let named = effects.curve();
    if named == curves.area.as_ref().map(|(n, _)| n.as_str()) {
        return;
    }
    let Some(name) = named else {
        curves.area = None;
        return;
    };
    let Some(install) = install.as_ref() else {
        if curves.area.is_some() {
            curves.area = None;
        }
        return;
    };
    curves.area = Some((name.to_owned(), load_curve(&install.0, &mut images, name)));
}

/// Forward the scene camera's planes to `FrameEffects::cache_camera`. Tick supplies the frame's real time.
pub(crate) fn cache_frame_parameters(
    cameras: Query<&Projection, With<GameFrameEffects>>,
    mut effects: ResMut<FrameEffects>,
) {
    for projection in &cameras {
        if let Projection::Perspective(p) = projection
            && effects.bypass_change_detection().cache_camera(p.near, p.far)
        {
            effects.set_changed();
        }
    }
}

#[derive(Default)]
pub(crate) struct TickState {
    initialized: bool,
    last_changed: Option<bevy::ecs::change_detection::Tick>,
    has_ramps: bool,
    uses_effect_time: bool,
    uses_application_time: bool,
    uses_frame_time: bool,
    last_frame_time_bits: Option<u32>,
}

fn for_each_running_drawn_effect(effects: &FrameEffects, mut f: impl FnMut(&Effect)) {
    let on = effects.frame_effects_enabled();
    let detail = effects.detail();
    let area = effects.current_area();
    let mut visit = |effect: &Effect| {
        if effect.runs(on, detail) && !effect.program().steps.is_empty() {
            f(effect);
        }
    };
    for name in effects.running_names() {
        if let Some(effect) = effects.loaded_effect(name) {
            visit(effect);
        }
        if let Some(effect) = area.and_then(|a| effects.area_effect(a, name)) {
            visit(effect);
        }
        if let Some(effect) = effects.screen_effect(name) {
            visit(effect);
        }
    }
}

fn effect_has_active_ramp(effect: &Effect) -> bool {
    effect
        .program()
        .floats
        .iter()
        .any(|float| effect.ramp(&float.name).is_some())
}

fn running_time_dependencies(effects: &FrameEffects) -> (bool, bool, bool, bool) {
    let mut has_ramps = false;
    let mut uses_effect_time = false;
    let mut uses_application_time = false;
    let mut uses_frame_time = false;
    for_each_running_drawn_effect(effects, |effect| {
        let program = effect.program();
        if !has_ramps && effect_has_active_ramp(effect) {
            has_ramps = true;
        }
        for step in &program.steps {
            let Step::Draw(draw) = step else {
                continue;
            };
            for source in &draw.values {
                let Source::Runtime(runtime) = source else {
                    continue;
                };
                match runtime {
                    Runtime::EffectTime if !effect.is_time_held() => uses_effect_time = true,
                    Runtime::ApplicationTime => uses_application_time = true,
                    Runtime::FrameTime => uses_frame_time = true,
                    _ => {}
                }
            }
        }
    });
    (has_ramps, uses_effect_time, uses_application_time, uses_frame_time)
}

/// The frame effects' clocks moved on by the frame's real seconds (`FrameEffects::begin_frame`). They are
/// presentation's, read each frame by the frame's plan (frame_draw.rs `extract_plan`). Change detection is
/// triggered only when `begin_frame` actually alters a planned draw value (an active float blend ramp or a
/// running draw referencing `EffectTime`, `ApplicationTime`, or `FrameTime`), allowing `extract_plan` to
/// skip rebuilding on steady frames.
pub(crate) fn tick(
    real: Res<Time<Real>>,
    clock: Res<paragon_core::world::state::timer::WorldClock>,
    mut effects: ResMut<FrameEffects>,
    mut state: Local<TickState>,
) {
    if !state.initialized || effects.is_changed() || state.last_changed != Some(effects.last_changed()) {
        let (has_ramps, uses_effect_time, uses_application_time, uses_frame_time) = running_time_dependencies(&effects);
        state.initialized = true;
        state.has_ramps = has_ramps;
        state.uses_effect_time = uses_effect_time;
        state.uses_application_time = uses_application_time;
        state.uses_frame_time = uses_frame_time;
    }
    // `CClientExoApp::SetWorldClocksStopped` (0x005D5540) pauses application time, while
    // `GameModeCutscene::Enter` (0x00692980) clears `applicationTimePaused` so shaders and frame effects run in
    // cutscenes even if entered while paused.
    let dt = real.delta_secs();
    let paused = clock.world_clocks_stopped() && !clock.world_held();
    effects.bypass_change_detection().begin_frame(dt, paused);

    let ramp_moved = state.has_ramps && dt != 0.0;
    let effect_time_moved = state.uses_effect_time && dt != 0.0;
    let app_time_moved = state.uses_application_time && !paused && dt != 0.0;
    let frame_time_moved = state.uses_frame_time && state.last_frame_time_bits != Some(dt.to_bits());
    if ramp_moved || effect_time_moved || app_time_moved || frame_time_moved {
        effects.set_changed();
    }
    if ramp_moved {
        let mut still_ramping = false;
        for_each_running_drawn_effect(&effects, |effect| {
            if !still_ramping && effect_has_active_ramp(effect) {
                still_ramping = true;
            }
        });
        state.has_ramps = still_ramping;
    }
    state.last_frame_time_bits = Some(dt.to_bits());
    state.last_changed = Some(effects.last_changed());
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tick_tests {
    use super::*;
    use paragon_core::rendering::frame_effects::effect_file::{Draw, FloatResource, Surface, Texture};

    struct StaticFiles(Vec<Arc<Program>>);

    impl EffectFiles for StaticFiles {
        fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
            self.0.iter().find(|p| p.id.eq_ignore_ascii_case(name)).cloned()
        }
    }

    fn make_program(id: &str, values: Vec<Source>) -> Arc<Program> {
        Arc::new(Program {
            id: id.to_owned(),
            layer: 0,
            min_lod: 0,
            available: true,
            floats: vec![FloatResource {
                name: "Strength".to_owned(),
                value: 1.0,
            }],
            vectors: Vec::new(),
            runtimes: Vec::new(),
            requires: Vec::new(),
            targets: Vec::new(),
            steps: vec![Step::Draw(Draw {
                semantic: 0,
                into: Surface::BackBuffer,
                inputs: [Texture::None, Texture::None],
                values,
            })],
        })
    }

    fn tick_app(effects: FrameEffects, dt: f32) -> App {
        let mut app = App::new();
        let mut real = Time::<Real>::default();
        real.update_with_duration(std::time::Duration::ZERO);
        real.update_with_duration(std::time::Duration::from_secs_f32(dt));
        app.insert_resource(effects)
            .insert_resource(real)
            .init_resource::<paragon_core::world::state::timer::WorldClock>()
            .add_systems(Update, tick);
        app
    }

    #[test]
    fn steady_static_effects_do_not_dirty_frame_effects_while_clocks_advance() {
        let mut effects = FrameEffects::default();
        let mut files = StaticFiles(vec![make_program("steady", vec![Source::Float(0)])]);
        effects.load_named_by_material("steady", &mut files);
        let mut app = tick_app(effects, 0.25);

        app.update();
        let after_first = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        assert_eq!(app.world().resource::<FrameEffects>().application_time(), 0.25);

        app.update();
        assert_eq!(
            app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed(),
            after_first,
            "steady frame with no ramps or clock-reading draws must not dirty FrameEffects"
        );
        assert_eq!(app.world().resource::<FrameEffects>().application_time(), 0.5);
    }

    #[test]
    fn area_blend_ramps_dirty_frame_effects_only_until_they_settle() {
        let mut effects = FrameEffects::default();
        let mut files = StaticFiles(vec![make_program("grade", vec![Source::Float(0)])]);
        let a_params = [("Strength".to_owned(), 0.0)];
        let b_params = [("Strength".to_owned(), 2.0)];
        effects.load_area("a", [("grade", a_params.as_slice())], None, &mut files);
        effects.load_area("b", [("grade", b_params.as_slice())], None, &mut files);
        effects.set_scene_active("a");
        effects.select_for_focus("b");

        let mut app = tick_app(effects, 1.0);
        app.update();
        let tick_1 = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();

        // Second 1.0 s step finishes the 2.0 s area blend ramp and dirties FrameEffects one last time.
        app.update();
        let tick_2 = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        assert_ne!(tick_2, tick_1);

        // Once the ramp has settled, subsequent steady frames do not dirty FrameEffects.
        app.update();
        assert_eq!(
            app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed(),
            tick_2
        );
    }

    #[test]
    fn clock_reading_draws_dirty_frame_effects_only_when_their_clock_moves() {
        let mut effects = FrameEffects::default();
        let mut files = StaticFiles(vec![make_program(
            "clocked",
            vec![Source::Runtime(Runtime::ApplicationTime)],
        )]);
        effects.load_named_by_material("clocked", &mut files);

        let mut app = tick_app(effects, 0.25);
        app.update();
        let tick_1 = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();

        app.update();
        let tick_2 = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        assert_ne!(tick_2, tick_1, "unpaused ApplicationTime draw must dirty FrameEffects");

        // Pausing freezes ApplicationTime, so no plan value changes.
        app.world_mut()
            .resource_mut::<paragon_core::world::state::timer::WorldClock>()
            .set_world_clocks_stopped(true);
        app.update();
        assert_eq!(
            app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed(),
            tick_2,
            "paused ApplicationTime draw must not dirty FrameEffects"
        );
    }

    #[test]
    fn unheld_effect_time_draws_dirty_frame_effects_while_held_ones_do_not() {
        use paragon_core::rendering::frame_effects::screen_fade::{BLUR_EFFECT, BlurState, COLOUR_FADE_EFFECT};

        let make_timed = |id: &str, floats: &[(&str, f32)]| {
            let mut program = Program::clone(&make_program(id, vec![Source::Runtime(Runtime::EffectTime)]));
            program.floats = floats
                .iter()
                .map(|(name, value)| FloatResource {
                    name: (*name).to_owned(),
                    value: *value,
                })
                .collect();
            program.runtimes = vec![("Time".to_owned(), Runtime::EffectTime)];
            Arc::new(program)
        };
        let mut files = StaticFiles(vec![
            make_timed(COLOUR_FADE_EFFECT, &[("TimeToFade", 1.0)]),
            make_timed(BLUR_EFFECT, &[("FadeDirection", 0.0), ("FadeOutStart", 0.0)]),
        ]);
        let mut effects = FrameEffects::default();
        effects.create_screen_fade(&mut files);
        effects.set_blur_state(BlurState::In);

        let blur = effects.blur().expect("da_blurdesaturate loaded");
        assert!(blur.program().holds_time(), "program declares Time = effect_time");
        assert!(!blur.is_time_held(), "da_blurdesaturate does not hold Time");

        let mut app = tick_app(effects, 0.25);
        app.update();
        let tick_1 = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        assert_eq!(app.world().resource::<FrameEffects>().blur().unwrap().time(), 0.25);

        app.update();
        let tick_2 = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        assert_ne!(
            tick_2, tick_1,
            "unheld EffectTime draw (da_blurdesaturate) must dirty FrameEffects each frame"
        );
        assert_eq!(app.world().resource::<FrameEffects>().blur().unwrap().time(), 0.5);

        // Switching to a held EffectTime effect (da_colorfade) stops FrameEffects from dirtying on steady frames.
        {
            let mut effects = app.world_mut().resource_mut::<FrameEffects>();
            effects.set_blur_state(BlurState::Off);
            effects.set_colour_fade(0.5);
            let fade = effects.screen_effect(COLOUR_FADE_EFFECT).expect("da_colorfade listed");
            assert!(fade.program().holds_time());
            assert!(fade.is_time_held());
        }
        app.update();
        let tick_3 = app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed();
        app.update();
        assert_eq!(
            app.world().get_resource_ref::<FrameEffects>().unwrap().last_changed(),
            tick_3,
            "held EffectTime draw must not dirty FrameEffects when its owner does not write Time"
        );
        assert_eq!(
            app.world()
                .resource::<FrameEffects>()
                .screen_effect(COLOUR_FADE_EFFECT)
                .unwrap()
                .time(),
            0.5
        );
    }
}
