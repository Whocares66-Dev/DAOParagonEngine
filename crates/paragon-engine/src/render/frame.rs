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
use paragon_core::rendering::frame_effects::effect_file::{
    EffectFiles, Program, RenderTarget, TARGET_DEPTH, TARGET_FORMAT, TARGET_SHARED, TargetSize,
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

/// A colour curve out of the install (`cc_<area>.dds`, `da_defaultcc.dds`; 256 by 1 in the game's files), as stored and
/// whatever its size, from the file core's `texture_manager_load_file` gives: TextureManager::Load 0x00845D80 takes the
/// texture as it is, and loads `default_missing` (the global 0x00C39DA0, at 0x008461CA) for a name the install lacks.
/// So an area naming a curve the game lacks draws through default_missing, not the default curve
/// (GetColorCurveTextureRef 0x004560D0 takes the default only for no area curve), and so does the start-up's default
/// curve where da_defaultcc is missing.
fn curve_in_frame_space(picture: &paragon_assets::Picture) -> (Vec3, Image) {
    (
        crate::render::frame_space::srgb_to_linear_rgb(curve_white(picture)),
        crate::convert::with_mips(
            picture,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            true,
            |_| {},
        ),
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

/// The frame effects' clocks moved on by the frame's real seconds (`FrameEffects::begin_frame`). They are
/// presentation's, read each frame by the frame's plan (frame_draw.rs `extract_plan`).
pub(crate) fn tick(
    real: Res<Time<Real>>,
    clock: Res<paragon_core::world::state::timer::WorldClock>,
    mut effects: ResMut<FrameEffects>,
) {
    // `CClientExoApp::SetWorldClocksStopped` (0x005D5540) pauses application time, while
    // `GameModeCutscene::Enter` (0x00692980) clears `applicationTimePaused` so shaders and frame effects run in
    // cutscenes even if entered while paused.
    let paused = clock.world_clocks_stopped() && !clock.world_held();
    effects.begin_frame(real.delta_secs(), paused);
}

#[cfg(test)]
mod tests;
