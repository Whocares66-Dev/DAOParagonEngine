//! The game's frame effects for the vanilla path (#358, #32), from its own `.ffx.xml` files (DAOLib #292, core's
//! `ffx::Read`; dev/FRAME_EFFECTS.md): which effects run, in what order, with what resources and parameters. frame_draw.rs
//! draws what this plans each frame, its shaders the ported semantics.
//!
//! - **A program** (`Program`) is an effect's file made ready: its float and vector resources, its targets, and its
//!   `EndFrame` stage as steps: a copy, or a draw of a material's semantic into a surface.
//! - **The three lists**, what runs of them and their values are core's (`paragon_core::rendering::frame_effects`), in the script world.
//!
//! Only the `EndFrame` stages are driven. The other events fall inside Bevy's main pass: da_copybackbuffer's StaticGeomEnd
//! copy, da_distortion and da_depth belong to the draw-order program (#293) and Paragon's distortion family keeps its
//! own way (#395, #369). What the files say they do, for the port of each:
//!
//! - **StaticGeomEnd** is the program's `StaticEnd` group (`trigger staticgeomend`), after the opaque groups, the water and
//!   the fading trees, before `Distortion` and `TransparentGeometry`: in Bevy's schedule between `main_opaque_pass_3d` and
//!   `main_transparent_pass_3d`. Its stages: da_copybackbuffer copies the back buffer to BackBufferCopy (`copy BACKBUFFER
//!   to BackBufferCopy filter NONE`, a StretchRect, which resolves multisampling), and da_distortion binds null at 1 and
//!   DistortionMask at 0 (cleared to 0.5, 0.5, 0.5, 0.705, with the back buffer's depth).
//! - **da_distortion** then has the `Distortion` and `Distortion_Diffuse` groups draw their meshes into DistortionMask,
//!   and at DistortionMaskEnd draws DADistortion.mat's ApplyDistortion over the back buffer from BackBufferCopy and the mask,
//!   copies the back buffer to BackBufferCopy and rebinds the back buffer. distortion_mask.rs has the mask, its draws and
//!   the composite, in the render graph between the opaque and the transparent pass (#377); the two copies after the
//!   composite are not driven.
//! - **da_depth** (enabled when antialiasing is off, 0x00459230) binds the second target "Depth" (backbuffer index 1,
//!   autoclear 0.34464, 0.99609, 0.996084, 0.705) at BeginFrame, rebinds it after DistortionMaskEnd and unbinds it at EndFrame:
//!   the scene shaders' oC1 is the distance over the focal plane. Paragon's depth of field reads Bevy's depth texture and
//!   works the distance out from it (frame_draw.rs, dao_dof.wesl), so nothing of da_depth is driven; the clear colour matters only to a pixel no
//!   shader wrote.
//!
//! The file's reading is core's `ffx::Read` (DAOLib FrameEffect.cpp, through daolib-sys), which holds the engine's
//! parsers: ParseFBEffectEvent 0x00455980, FBParseCopy 0x00460A40 (its filter word is read and no shipped file copies
//! across sizes, so a copy here is a same-size texture copy), FBParseBind 0x00460CE0, FBParseDump 0x00461190,
//! FBParseFilterLine 0x00461570, and the XML builder's StartResourceElement 0x00469980, OnCharacterData 0x00469BA0,
//! OnEndElement 0x00469CC0, ReadElementAttributes 0x00469E60 and OnStartElement 0x0046A1C0. A target's attributes are
//! core's `RenderTarget` (FBRenderTargetResource::ParseAttribute 0x00461640): its width and height are `parse_size`'s,
//! and of its flags only the sharing and whether it has a format or depth of its own are acted on, by name, below:
//! Create 0x00461C00 and AdoptShared 0x00461B30 reuse a registered shared target, and give an unshared one each
//! load's own texture (`paragon_core::rendering::frame_target`, through `file_read` and `loaded`). Every shipped target is shared and A8R8G8B8 (the depth
//! one, R32F, is not driven), so a target's format is the frame's.
//!
//! INFERRED (#169): a target's size follows the window where the game bakes `.width` at parse (whether a resize parses
//! again is unread; frame_draw.rs).

use crate::render::frame_draw::{Input, SEMANTICS};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use daolib_sys::{
    BindSubject, FrameEffect, FrameEffectEvent, FrameEffectFile, FrameEffectInstruction, FrameEffectResourceKind, Index,
};
use paragon_core::rendering::frame_effects::areas::{AreaRow, Grade};
use paragon_core::rendering::frame_effects::effect_file::{
    Draw, EffectFiles, FloatResource, Program, RenderTarget, Source, Step, Surface, TargetSize, Texture, engine_value,
    fb_eclipse_resource_set_attribute, float_default,
};
use paragon_core::rendering::frame_effects::{FrameEffects, PlannedStep};
use paragon_core::rendering::frame_target::{self, SharedTargets};
use paragon_core::rendering::texture_manager::texture_manager_load_file;
use paragon_data::tables::AreaGrade;
use std::collections::HashMap;
use std::sync::Arc;

/// The camera the frame effects draw over: the vanilla path's (render_path.rs).
#[derive(Component, ExtractComponent, Clone, Copy, Debug, Default)]
#[extract_app(RenderApp)]
pub struct GameFrameEffects;

/// The `.arl`'s frame effects of the level shown, in the file's order (level.rs).
#[derive(Resource, Clone, Default)]
pub struct AreaFrameEffects(pub Vec<FrameEffect>);

pub struct FramePlugin;

impl Plugin for FramePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractComponentPlugin::<GameFrameEffects>::default(),
            crate::render::frame_draw::FrameDrawPlugin,
        ))
        .init_resource::<AreaFrameEffects>()
        .init_resource::<ColourCurves>()
        .add_systems(Startup, frame_buffer_effects_startup)
        .add_systems(
            Update,
            show_level_alone
                .after(crate::frame::WorldPassSet)
                .before(crate::frame::ModeUpdateSet),
        )
        .add_systems(PostUpdate, (cache_frame_parameters, tick, follow_curve));
    }
}

/// A target resource as FBRenderTargetResource::Create 0x00461C00 reads it: its name and the flags its attributes set
/// (ParseAttribute 0x00461640).
fn render_target<'a>(name: &'a str, target: &RenderTarget) -> frame_target::RenderTarget<'a> {
    frame_target::RenderTarget {
        name,
        shared: target.flags & paragon_core::rendering::frame_effects::effect_file::TARGET_SHARED != 0,
        own_texture: target.flags
            & (paragon_core::rendering::frame_effects::effect_file::TARGET_FORMAT
                | paragon_core::rendering::frame_effects::effect_file::TARGET_DEPTH)
            != 0,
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
            .and_then(|bytes| daolib_sys::read_frame_effects(&bytes));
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

/// An effect's file as a program: its resources, and its `EndFrame` stages' filters in order. A semantic with no ported
/// shader draws nothing, and is said once here.
pub(crate) fn compile(file: &FrameEffectFile) -> Program {
    let mut floats = Vec::new();
    let mut vectors = Vec::new();
    let mut runtimes = Vec::new();
    let mut targets = Vec::new();
    for resource in &file.resources {
        match resource.kind {
            FrameEffectResourceKind::Runtime => {
                if let Some(runtime) = fb_eclipse_resource_set_attribute(&resource.attributes) {
                    runtimes.push((resource.id.clone(), runtime));
                }
            }
            FrameEffectResourceKind::Float => floats.push(FloatResource {
                name: resource.id.clone(),
                value: float_default(&resource.attributes),
            }),
            FrameEffectResourceKind::Vector4f => {
                let mut parts = resource
                    .attribute("value")
                    .unwrap_or("")
                    .split_whitespace()
                    .map(|p| p.parse::<f32>().unwrap_or(0.0));
                let mut next = || parts.next().unwrap_or(0.0);
                vectors.push((resource.id.clone(), [next(), next(), next(), next()]));
            }
            // A target's attributes as ParseAttribute 0x00461640 reads them; one with no size is the back buffer's
            // (0x0045D9D0).
            FrameEffectResourceKind::RenderTarget => {
                let target = RenderTarget::from_attributes(&resource.attributes);
                let created = render_target(&resource.id, &target);
                targets.push(TargetSize {
                    name: resource.id.as_str().into(),
                    shared: created.shared,
                    own_texture: created.own_texture,
                    width: target.width,
                    height: target.height,
                });
            }
            _ => {}
        }
    }
    let target_named = |name: &str| targets.iter().find(|t| t.name.as_ref() == name).map(|t| t.name.clone());
    let surface_named = |name: &str| target_named(name).map(Surface::Target);
    let mut steps = Vec::new();
    let mut bound = Surface::BackBuffer;
    for filter in file
        .stages
        .iter()
        .filter(|s| s.event == FrameEffectEvent::EndFrame)
        .flat_map(|s| &s.filters)
    {
        let mut assigned: HashMap<&str, Source> = HashMap::new();
        // BindTargetToFilter 0x0045D2F0: a texture line binds as the file is read and is no instruction of the filter
        // (its caller 0x00460590 queues nothing for it), so every run of the filter reads the target wherever the
        // line stands; a texture parameter already bound keeps its first target. A back buffer resource is the
        // scene's depth (index 1), which the depth of field's shaders read from the depth buffer.
        let mut textures: HashMap<&str, Texture> = HashMap::new();
        for line in &filter.instructions {
            if let FrameEffectInstruction::TextureFromResource { parameter, resource } = line
                && let Some(name) = target_named(resource)
            {
                textures.entry(parameter.as_str()).or_insert(Texture::Target(name));
            }
        }
        for line in &filter.instructions {
            match line {
                FrameEffectInstruction::ParameterFromResource {
                    parameter, resource, ..
                } => {
                    let source = if let Some(at) = floats.iter().position(|f| f.name == *resource) {
                        Source::Float(at)
                    } else if let Some(at) = vectors.iter().position(|(n, _)| n == resource) {
                        Source::Vector(at)
                    } else if let Some(runtime) = file
                        .resource(resource)
                        .filter(|r| r.kind == FrameEffectResourceKind::Runtime)
                        .and_then(|r| fb_eclipse_resource_set_attribute(&r.attributes))
                    {
                        Source::Runtime(runtime)
                    } else {
                        continue;
                    };
                    assigned.insert(parameter, source);
                }
                FrameEffectInstruction::ParameterValue { parameter, value } => {
                    assigned.insert(parameter, Source::Literal(*value));
                }
                FrameEffectInstruction::ParameterSize {
                    parameter,
                    target,
                    height,
                } => {
                    if let Some(name) = target_named(target) {
                        assigned.insert(parameter, Source::TargetSize(name, *height));
                    }
                }
                // Bound above, as the file is read.
                FrameEffectInstruction::TextureFromResource { .. } => {}
                FrameEffectInstruction::Bind { subject, slot, .. } => match subject {
                    // FBParseBind 0x00460CE0: `bind backbuffer` makes FBIBindBackBuffer 0x0045E820, which is given no
                    // slot (0x0046101C) and binds the main target when run (0x0045E9D0), so an `at N` read with it
                    // changes nothing.
                    BindSubject::BackBuffer => bound = Surface::BackBuffer,
                    // Slot 1 is the second target (`bind null at 1`), which Paragon's depth buffer stands in for.
                    _ if *slot != 0 => {}
                    BindSubject::Resource(name) => {
                        if let Some(surface) = surface_named(name) {
                            bound = surface;
                        }
                    }
                    BindSubject::Unbind => {}
                },
                FrameEffectInstruction::Copy {
                    source,
                    destination,
                    from_back_buffer,
                    ..
                } => {
                    let from = if *from_back_buffer {
                        Some(Surface::BackBuffer)
                    } else {
                        surface_named(source)
                    };
                    if let (Some(source), Some(destination)) = (from, surface_named(destination)) {
                        steps.push(Step::Copy { source, destination });
                    }
                }
                FrameEffectInstruction::Run { semantic } => {
                    let Some(at) = SEMANTICS.iter().position(|s| {
                        s.material.eq_ignore_ascii_case(&filter.material) && s.name.eq_ignore_ascii_case(semantic)
                    }) else {
                        warn!(
                            "{}: {} {} has no ported shader: not drawn",
                            file.id, filter.material, semantic
                        );
                        continue;
                    };
                    let row = &SEMANTICS[at];
                    let input = |wanted: &Input| match wanted {
                        Input::None => Texture::None,
                        Input::Parameter(name) => textures.get(name).cloned().unwrap_or(Texture::None),
                        Input::SaturateMask => Texture::SaturateMask,
                        Input::EffectMask => Texture::EffectMask,
                        Input::Curve => Texture::Curve,
                    };
                    let values = row
                        .values
                        .iter()
                        .map(|p| {
                            let name = p.name();
                            assigned
                                .get(name)
                                .cloned()
                                .or_else(|| engine_value(name).map(Source::Runtime))
                                .unwrap_or(Source::Literal(0.0))
                        })
                        .collect();
                    steps.push(Step::Draw(Draw {
                        semantic: at,
                        into: bound.clone(),
                        inputs: [input(&row.inputs[0]), input(&row.inputs[1])],
                        values,
                    }));
                }
                // SetResource makes no shipped EndFrame line; dump is a debug aid.
                FrameEffectInstruction::SetResource { .. } | FrameEffectInstruction::Dump { .. } => {}
            }
        }
    }
    Program {
        id: file.id.clone(),
        // The word as the file gives it, held and compared unsigned (`FrameBufferEffect` +0x80, the sort 0x00456900).
        layer: file.layer as u32,
        min_lod: file.min_lod,
        available: file.available,
        floats,
        vectors,
        runtimes,
        requires: file.requires.clone(),
        targets,
        steps,
    }
}

/// This frame's effects, for the render world: core's plan with the curve drawn through.
#[derive(Resource, Clone, Debug, Default)]
pub(crate) struct FramePlan {
    pub targets: Vec<TargetSize>,
    pub steps: Vec<PlannedStep>,
    pub curve: Handle<Image>,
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

/// The frame effects' part of `CClientOptions::ApplyChangedOptions` (0x005E1370; core's rule), from the options as they
/// now stand.
#[cfg(any(feature = "gui", test))]
pub fn apply_changed_options(
    effects: &mut FrameEffects,
    options: &paragon_core::gui::panels::options::Options,
) -> bool {
    let on = options.number("VideoOptions.EnableFrameBufferEffects") != 0.0;
    let detail = crate::render::shadow::detail_of(options);
    effects.apply_changed_options(on, detail)
}

/// The colour curves the frame is drawn through: the default, and the one core's current area names, loaded when it
/// changes.
#[derive(Resource, Default)]
pub struct ColourCurves {
    default: Handle<Image>,
    /// The curve core names now and its texture; none for the default.
    area: Option<(String, Handle<Image>)>,
}

impl ColourCurves {
    fn in_force(&self) -> Handle<Image> {
        self.area
            .as_ref()
            .map_or_else(|| self.default.clone(), |(_, h)| h.clone())
    }
}

/// A colour curve out of the install (`cc_<area>.dds`, `da_defaultcc.dds`; 256 by 1 in the game's files), as stored and
/// whatever its size, from the file core's `texture_manager_load_file` gives: TextureManager::Load 0x00845D80 takes the
/// texture as it is, and loads `default_missing` (the global 0x00C39DA0, at 0x008461CA) for a name the install lacks. So
/// an area naming a curve the game lacks draws through default_missing, not the default curve (GetColorCurveTextureRef
/// 0x004560D0 takes the default only for no area curve), and so does the start-up's default curve where da_defaultcc is
/// missing.
fn load_curve(install: &Index, images: &mut Assets<Image>, name: &str) -> Option<Handle<Image>> {
    let file = texture_manager_load_file(name, |f| install.has(f))?;
    let read = install
        .read_shipped(&file)
        .and_then(|bytes| daolib_sys::Picture::decode(&bytes, false));
    match read {
        Ok(picture) => Some(images.add(curve_image(&picture))),
        Err(e) => {
            warn!("{file}: {e}");
            None
        }
    }
}

/// A curve's picture as the texture drawn, as stored and at its own size.
fn curve_image(picture: &daolib_sys::Picture) -> Image {
    crate::convert::with_mips(
        picture,
        bevy::render::render_resource::TextureFormat::Rgba8Unorm,
        |_| {},
    )
}

/// The default colour curve's texture, the string 0x00AE74EC Startup 0x00458B10 loads at 0x00458CDA.
const DEFAULT_COLOR_CURVE: &str = "da_defaultcc";

/// The frame effects' start: `FrameBufferEffects::Startup` 0x00458B10 (the default curve da_defaultcc, 0x00458CDA, by Load
/// 0x00458D04 into the default slot 0x00C1EB20, so default_missing where the install lacks it, and the options' detail
/// level and switch, 0x00458EB0 and 0x00459128), the renderer's standard materials (`LoadStandardMaterials` 0x004F8500 from
/// `StartRenderer` at 0x00529DDD: DistortionMaskDiffuse.mat's da_distortion), `ScreenFade::CreateEffects` 0x0064C630 and the
/// dialogue mode's depth of field (`GameModeDialog::InitDepthOfField` 0x0068FA70, the mode made with the game's modes).
/// da_init, the initial effects the start-up would load, is no resource of the game.
fn frame_buffer_effects_startup(
    install: Res<crate::world::level::Install>,
    mut images: ResMut<Assets<Image>>,
    mut curves: ResMut<ColourCurves>,
    mut world: ResMut<ScriptWorld>,
) {
    let options = crate::ui::options::load();
    let effects = &mut world.0.frame_effects;
    effects.apply_changed_options(
        options.number("VideoOptions.EnableFrameBufferEffects") != 0.0,
        (options.number("VideoOptions.GraphicsDetailLevel") as i32).clamp(0, 3),
    );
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
    mut world: ResMut<ScriptWorld>,
) {
    if !layout.is_changed() || shown.0.is_some() {
        return;
    }
    let effects = &mut world.0.frame_effects;
    load_area(effects, &level.0, &layout.0, grade.0.as_ref(), &install.0);
    effects.select_for_focus(&level.0);
    effects.set_scene_active(&level.0);
}

/// The curve core puts in force, loaded once it changes (`SetAreaColorCurve` 0x00458990: the area's curve loaded at once,
/// Load's flags 1, 0x004589B7, from the file core's `texture_manager_load_file` gives); the default where it names none.
fn follow_curve(
    world: Res<ScriptWorld>,
    install: Option<Res<crate::world::level::Install>>,
    mut curves: ResMut<ColourCurves>,
    mut images: ResMut<Assets<Image>>,
) {
    let named = world.0.frame_effects.curve();
    if named == curves.area.as_ref().map(|(n, _)| n.as_str()) {
        return;
    }
    curves.area = named.and_then(|name| {
        let install = install.as_ref()?;
        Some((name.to_owned(), load_curve(&install.0, &mut images, name)?))
    });
}

/// `Renderer::CacheFrameParameters` (0x00455D50), each frame: the scene camera's far plane (its slot +0x40, 0x00455D6F)
/// to `scene_focalplane` (0x00BF2200), left as it was with no camera (0x00455D66). Its effect delta time
/// (`g_graphics+0x3C` to 0x00C1E8B8) is the real frame time [`tick`] passes. Paragon also keeps the camera's near
/// plane, which turns the depth buffer's depth into a distance (dof.rs). Written without marking the script world changed,
/// as [`tick`] is.
fn cache_frame_parameters(cameras: Query<&Projection, With<GameFrameEffects>>, mut world: ResMut<ScriptWorld>) {
    let effects = &mut world.bypass_change_detection().0.frame_effects;
    for projection in &cameras {
        if let Projection::Perspective(p) = projection {
            effects.cache_camera(p.near, p.far);
        }
    }
}

/// The frame effects' clocks moved on by the frame's real seconds (`FrameEffects::begin_frame`). They are presentation's,
/// read each frame by the frame's plan (frame_draw.rs `extract_plan`) and by no system through change detection, so the
/// write leaves the script world unchanged: what waits on a change of the rules' state (world/level/redraw.rs) skips a
/// frame in which none was made.
fn tick(real: Res<Time<Real>>, mut world: ResMut<ScriptWorld>) {
    let world = &mut world.bypass_change_detection().0;
    let paused = world.paused();
    world.frame_effects.begin_frame(real.delta_secs(), paused);
}

#[cfg(test)]
mod tests {
    use super::*;
    use daolib_sys::read_frame_effects;
    use paragon_core::rendering::frame_effects::effect_file::{Runtime, parse_size};

    /// The frame effects' clocks step each frame without marking the script world changed: a frame in which the rules
    /// changed nothing leaves it unchanged, though the scene camera's planes and the effects' time were cached.
    #[test]
    fn stepping_the_frame_effects_clocks_leaves_the_script_world_unchanged() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .init_resource::<Time<Real>>()
            .add_systems(Update, (cache_frame_parameters, tick));
        let far = 750.0;
        app.world_mut().spawn((
            GameFrameEffects,
            Projection::Perspective(PerspectiveProjection { far, ..default() }),
        ));
        app.update();
        let before = app.world().resource_ref::<ScriptWorld>().last_changed();
        app.update();
        let world = app.world().resource_ref::<ScriptWorld>();
        assert_eq!(world.last_changed(), before, "the clocks' step marks nothing changed");
        assert_eq!(
            world.0.frame_effects.focal_plane(),
            far,
            "the camera's far plane was cached"
        );
    }

    /// Programs compiled from effect files' texts, given by name to core's lists.
    struct Compiled(Vec<Arc<Program>>);

    impl EffectFiles for Compiled {
        fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
            self.0.iter().find(|p| p.id.eq_ignore_ascii_case(name)).cloned()
        }
    }

    const BLOOM: &str = r#"<Effect id="da_bloom" layer="10" minlod="0">
        <resources>
            <target id="BackBufferCopy" width="BACKBUFFER_WIDTH" height="BACKBUFFER_HEIGHT" format="A8R8G8B8" shared="true"/>
            <target id="Downsampled16" width="BACKBUFFER_WIDTH/2" height="BACKBUFFER_HEIGHT/2" format="A8R8G8B8" shared="true"/>
            <target id="LightMask" width="BACKBUFFER_WIDTH/2" height="BACKBUFFER_HEIGHT/2" format="A8R8G8B8" shared="true"/>
            <float id="Brightness" value="0.5" range="-1.0 1.0"/>
            <float id="Contrast" value="0.5" range="0 20"/>
            <float id="GlowIntensity" value="0.25" range="0.0 5.0"/>
            <float id="HBlurWidth" value="2" range="0 50"/>
            <runtime id="WindowWidth" value="backbuffer_width"/>
        </resources>
        <implementation>
            <stage id="default" event="EndFrame">
                <filter id="CreateParams" material="DABloom">
                    fBrightness = Brightness
                    fContrast = Contrast
                    Decal0 = BackBufferCopy
                    bind LightMask at 0
                    run semantic GenerateAppliedLightMask
                </filter>
                <filter id="Blur" material="GaussianBlur">
                    bind Downsampled16 at 0
                    fBlurWidth = HBlurWidth
                    fWindowWidth = WindowWidth
                    Decal0 = LightMask
                    run semantic HBlurBloom
                </filter>
                <filter id="Final" material="DABloom">
                    bind BACKBUFFER at 0
                    fGlowIntensity = GlowIntensity
                    LightMaskDecal = LightMask
                    run semantic FinalComp
                </filter>
                <filter id="Finish">
                    copy BACKBUFFER to BackBufferCopy
                </filter>
            </stage>
        </implementation>
    </Effect>"#;

    fn program(text: &str) -> Arc<Program> {
        Arc::new(compile(&read_frame_effects(text.as_bytes()).expect("read")[0]))
    }

    fn named(id: &str, layer: u32, min_lod: i32, available: bool) -> Arc<Program> {
        Arc::new(Program {
            id: id.to_owned(),
            layer,
            min_lod,
            available,
            floats: vec![FloatResource {
                name: "Value".to_owned(),
                value: 1.0,
            }],
            vectors: Vec::new(),
            runtimes: Vec::new(),
            requires: Vec::new(),
            targets: Vec::new(),
            steps: Vec::new(),
        })
    }

    #[test]
    fn a_file_makes_steps_in_order() {
        let bloom = program(BLOOM);
        assert_eq!(bloom.targets.len(), 3);
        let target = |name: &str| Surface::Target(name.into());
        let names: Vec<&str> = bloom
            .steps
            .iter()
            .map(|s| match s {
                Step::Draw(d) => SEMANTICS[d.semantic].name,
                Step::Copy { .. } => "copy",
            })
            .collect();
        assert_eq!(names, ["GenerateAppliedLightMask", "HBlurBloom", "FinalComp", "copy"]);
        let Step::Draw(mask) = &bloom.steps[0] else { panic!() };
        assert_eq!(mask.into, target("LightMask"));
        assert_eq!(mask.inputs[0], Texture::Target("BackBufferCopy".into()));
        assert_eq!(mask.values, [Source::Float(0), Source::Float(1)]);
        let Step::Draw(blur) = &bloom.steps[1] else { panic!() };
        assert_eq!(blur.into, target("Downsampled16"));
        assert_eq!(blur.values[1], Source::Runtime(Runtime::BackBufferWidth));
        let Step::Draw(comp) = &bloom.steps[2] else { panic!() };
        assert_eq!(comp.into, Surface::BackBuffer);
        assert_eq!(
            bloom.steps[3],
            Step::Copy {
                source: Surface::BackBuffer,
                destination: target("BackBufferCopy"),
            }
        );
    }

    /// An effect whose one filter copies the back buffer to `into`, with `Copied` its one target.
    fn copying_to(into: &str) -> Arc<Program> {
        program(&copying_text(into))
    }

    /// The text of an effect that copies the back buffer into `into`.
    fn copying_text(into: &str) -> String {
        format!(
            r#"<Effect id="da_copy" layer="1" minlod="0">
                <resources>
                    <target id="Copied" width="BACKBUFFER_WIDTH" height="BACKBUFFER_HEIGHT" format="A8R8G8B8" shared="true"/>
                </resources>
                <implementation>
                    <stage id="default" event="EndFrame">
                        <filter id="Copy">
                            copy BACKBUFFER to {into}
                        </filter>
                    </stage>
                </implementation>
            </Effect>"#
        )
    }

    /// FBICopyBackbufferToTarget::Execute 0x0045D7B0 copies nothing without a target (its flag at +4 clear), but no
    /// copy is ever made without one: FBParseCopy (0x00460A40) builds it only for a target it found (0x0045D780 is
    /// called past the FindResource test), and refuses the line otherwise, so the effect is not read at all.
    #[test]
    fn fbi_copy_backbuffer_to_target_execute_0x0045d7b0_copies_nothing_without_a_target() {
        assert!(
            read_frame_effects(copying_text("Missing").as_bytes())
                .expect("read")
                .is_empty()
        );
        assert_eq!(
            read_frame_effects(copying_text("Copied").as_bytes())
                .expect("read")
                .len(),
            1
        );
    }

    /// FBICopyBackbufferToTarget::Execute 0x0045D7B0: a copy with its target copies the back buffer into that target's
    /// surface (driver slot 0xCC, the whole surface).
    #[test]
    fn fbi_copy_backbuffer_to_target_execute_0x0045d7b0_copies_the_back_buffer_into_its_target() {
        let mut effects = FrameEffects::default();
        effects.load_named_by_material("da_copy", &mut Compiled(vec![copying_to("Copied")]));
        let plan = effects.plan();
        assert_eq!(plan.steps.len(), 1);
        let PlannedStep::Copy { source, destination } = &plan.steps[0] else {
            panic!("a copy")
        };
        assert_eq!(*source, Surface::BackBuffer);
        assert_eq!(*destination, Surface::Target("Copied".into()));
        assert!(plan.targets.iter().any(|t| t.name.as_ref() == "Copied"));
    }

    fn frame_buffer_effects_option(value: &str) -> paragon_core::gui::panels::options::Options {
        paragon_core::gui::panels::options::Options::from_texts(
            Some(&format!("[VideoOptions]\nEnableFrameBufferEffects={value}\n")),
            None,
        )
    }

    /// CClientOptions::ApplyChangedOptions 0x005E1370: a changed EnableFrameBufferEffects stores the option's byte (+0x4C0,
    /// 0x005E1A1E) as the switch 0x00C1E8B5 (0x005E1A23): turned off clears it, turned on sets it.
    #[test]
    fn client_options_apply_changed_options_0x005e1370_stores_a_changed_frame_effects_option_as_the_switch() {
        let mut effects = FrameEffects::default();
        assert!(effects.frame_effects_enabled());
        assert!(apply_changed_options(&mut effects, &frame_buffer_effects_option("0")));
        assert!(!effects.frame_effects_enabled(), "turned off: the switch cleared");
        assert!(apply_changed_options(&mut effects, &frame_buffer_effects_option("1")));
        assert!(effects.frame_effects_enabled(), "turned on: the switch set");
    }

    /// ApplyChangedOptions 0x005E1A12: an unchanged EnableFrameBufferEffects jumps over the store, so the switch stays.
    #[test]
    fn client_options_apply_changed_options_0x005e1370_leaves_the_switch_for_an_unchanged_frame_effects_option() {
        let mut effects = FrameEffects::default();
        assert!(apply_changed_options(&mut effects, &frame_buffer_effects_option("0")));
        assert!(
            !apply_changed_options(&mut effects, &frame_buffer_effects_option("0")),
            "unchanged: no store"
        );
        assert!(!effects.frame_effects_enabled());
    }

    /// ApplyChangedOptions 0x005E1370: a changed GraphicsDetailLevel goes through SetGraphicsDetailLevel (0x005E1B77), which
    /// stores the level (0x00458ED3, 0x00BF22C8) an effect's `minlod` is held against; an unchanged one (0x005E1B65) and a
    /// changed switch leave the level.
    #[test]
    fn client_options_apply_changed_options_0x005e1370_gives_the_frame_effects_a_changed_level() {
        let options = |effects: &str, level: &str| {
            paragon_core::gui::panels::options::Options::from_texts(
                Some(&format!(
                    "[VideoOptions]\nEnableFrameBufferEffects={effects}\nGraphicsDetailLevel={level}\n"
                )),
                None,
            )
        };
        let mut effects = FrameEffects::default();
        apply_changed_options(&mut effects, &options("1", "2"));
        assert_eq!(effects.detail(), 2);
        assert!(apply_changed_options(&mut effects, &options("1", "3")));
        assert_eq!(effects.detail(), 3, "the level changed: stored");
        assert!(effects.frame_effects_enabled(), "the switch unchanged");
        assert!(
            !apply_changed_options(&mut effects, &options("1", "3")),
            "unchanged: no store"
        );
        assert!(apply_changed_options(&mut effects, &options("0", "3")));
        assert_eq!(effects.detail(), 3, "only the switch changed: the level stays");
        assert!(apply_changed_options(&mut effects, &options("0", "0")));
        assert_eq!(effects.detail(), 0);
        assert!(!effects.frame_effects_enabled());
    }

    /// The source the bloom's blur takes for fWindowWidth, its WindowWidth resource's attributes and kind as given.
    fn window_width_source(attributes: &str, kind: Option<FrameEffectResourceKind>) -> Source {
        let text = BLOOM.replace(r#"value="backbuffer_width""#, attributes);
        let mut file = read_frame_effects(text.as_bytes()).expect("read").remove(0);
        if let Some(kind) = kind {
            let resource = file.resources.iter_mut().find(|r| r.id == "WindowWidth");
            resource.expect("resource").kind = kind;
        }
        let program = compile(&file);
        let Step::Draw(blur) = &program.steps[1] else { panic!() };
        blur.values[1].clone()
    }

    /// A parameter bound to a runtime resource takes the value its last `value` names, and none where the word is
    /// unknown (kind 4, 0x0045DF94).
    #[test]
    fn a_parameter_takes_its_runtime_resources_last_value() {
        assert_eq!(
            window_width_source(r#"value="effect_time""#, None),
            Source::Runtime(Runtime::EffectTime)
        );
        assert_eq!(
            window_width_source(r#"value="backbuffer_width" expose="true" range="0 1""#, None),
            Source::Runtime(Runtime::BackBufferWidth)
        );
        assert_eq!(window_width_source(r#"value="frame_time""#, None), Source::Literal(0.0));
    }

    /// The kind is the runtime resource's own (+0x2C of the object the method is called on, 0x0045DF7C): a resource of
    /// another kind with the same word is no runtime source.
    #[test]
    fn only_a_runtime_resource_names_a_runtime_value() {
        let words = r#"value="backbuffer_width""#;
        assert_eq!(
            window_width_source(words, None),
            Source::Runtime(Runtime::BackBufferWidth)
        );
        assert_eq!(
            window_width_source(words, Some(FrameEffectResourceKind::BackBuffer)),
            Source::Literal(0.0)
        );
        assert_eq!(
            window_width_source(words, Some(FrameEffectResourceKind::RenderTarget)),
            Source::Literal(0.0)
        );
    }

    /// A file's float resource starts its instance at the value its attributes give, in the file's order (compile, then
    /// the instance made).
    #[test]
    fn a_files_float_starts_at_its_clamped_value() {
        let p = program(
            r#"<Effect id="x" layer="0" minlod="0">
                <resources>
                    <float id="Clamped" range="0 2" value="9"/>
                    <float id="Kept" value="9" range="0 2"/>
                </resources>
                <implementation></implementation>
            </Effect>"#,
        );
        let mut effects = FrameEffects::default();
        effects.load_named_by_material("x", &mut Compiled(vec![p]));
        let i = effects.loaded_effect("x").expect("made");
        assert_eq!(i.float("Clamped"), Some(2.0));
        assert_eq!(i.float("Kept"), Some(9.0));
    }

    /// SetAreaColorCurve 0x00458990: a curve the install has is loaded under the area's own name (0x004589BB).
    #[test]
    fn set_area_color_curve_0x00458990_loads_the_areas_own_curve_where_the_install_has_it() {
        let has = |f: &str| f == "cc_lothering.dds";
        assert_eq!(
            texture_manager_load_file("cc_lothering", has).as_deref(),
            Some("cc_lothering.dds")
        );
    }

    /// TextureManager::Load 0x00845D80 loads `default_missing` (0x00C39DA0, at 0x008461CA) for a name it does not find, and
    /// that, not the default curve, fills the area's slot (GetColorCurveTextureRef 0x004560D0 takes the default only empty).
    #[test]
    fn set_area_color_curve_0x00458990_takes_default_missing_for_a_curve_the_install_lacks() {
        let has = |f: &str| f == "default_missing.dds" || f == "da_defaultcc.dds";
        let file = texture_manager_load_file("cc_lothering", has);
        assert_eq!(file.as_deref(), Some("default_missing.dds"));
    }

    /// Nothing between Load (0x004589C1) and the store (0x004589DB) checks the texture's size: a curve not 256 wide is
    /// drawn at its own size.
    #[test]
    fn set_area_color_curve_0x00458990_takes_a_curve_whatever_its_size() {
        let picture = daolib_sys::Picture {
            width: 4,
            height: 1,
            rgba: vec![9; 16],
        };
        let image = curve_image(&picture);
        assert_eq!((image.width(), image.height()), (4, 1));
    }

    /// Startup 0x00458B10: the default curve is da_defaultcc (0x00AE74EC at 0x00458CDA), loaded under its own name by
    /// Load 0x00458D04 where the install has it.
    #[test]
    fn startup_0x00458b10_loads_da_defaultcc_as_the_default_curve() {
        let has = |f: &str| f == format!("{DEFAULT_COLOR_CURVE}.dds");
        assert_eq!(
            texture_manager_load_file(DEFAULT_COLOR_CURVE, has).as_deref(),
            Some("da_defaultcc.dds")
        );
    }

    /// Load 0x00845D80 answers a missing da_defaultcc with default_missing (0x00C39DA0, at 0x008461CA): the default slot
    /// 0x00C1EB20 is never left empty.
    #[test]
    fn startup_0x00458b10_takes_default_missing_for_a_missing_default_curve() {
        let has = |f: &str| f == "default_missing.dds";
        let file = texture_manager_load_file(DEFAULT_COLOR_CURVE, has);
        assert_eq!(file.as_deref(), Some("default_missing.dds"));
    }

    /// Nothing between Load 0x00458D04 and the store 0x00458D14 checks the default curve's size.
    #[test]
    fn startup_0x00458b10_takes_the_default_curve_whatever_its_size() {
        let picture = daolib_sys::Picture {
            width: 2,
            height: 2,
            rgba: vec![3; 16],
        };
        let image = curve_image(&picture);
        assert_eq!((image.width(), image.height()), (2, 2));
    }

    /// The renderer's start: da_distortion by its material, da_copybackbuffer by its `requires`, both on, the first list in
    /// layer order; da_distortion has no EndFrame step and adds no target to the plan.
    #[test]
    fn what_the_renderer_loads_at_its_start() {
        let mut effects = FrameEffects::default();
        let copy = Program {
            steps: vec![Step::Copy {
                source: Surface::BackBuffer,
                destination: Surface::Target("BackBufferCopy".into()),
            }],
            targets: vec![TargetSize {
                name: "BackBufferCopy".into(),
                width: "BACKBUFFER_WIDTH".to_owned(),
                height: "BACKBUFFER_HEIGHT".to_owned(),
                shared: true,
                own_texture: true,
            }],
            ..Arc::into_inner(named("da_copybackbuffer", 1, 0, false)).expect("one holder")
        };
        let distortion = Program {
            requires: vec!["da_copybackbuffer".to_owned()],
            targets: vec![TargetSize {
                name: "DistortionMask".into(),
                width: "BACKBUFFER_WIDTH".to_owned(),
                height: "BACKBUFFER_HEIGHT".to_owned(),
                shared: true,
                own_texture: true,
            }],
            ..Arc::into_inner(named("da_distortion", 3, 0, false)).expect("one holder")
        };
        let mut files = Compiled(vec![Arc::new(copy), Arc::new(distortion)]);
        effects.load_named_by_material("da_distortion", &mut files);
        effects.load_named_by_material("da_distortion", &mut files);
        assert_eq!(effects.running_names(), ["da_copybackbuffer", "da_distortion"]);
        let plan = effects.plan();
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.targets.len(), 1);
        assert_eq!(plan.targets[0].name.as_ref(), "BackBufferCopy");
    }

    /// An effect `id` of one render target T, sized 4 by 4 with the extra attributes `attributes`, that copies the back
    /// buffer into T at EndFrame.
    fn target_effect(id: &str, attributes: &str) -> Arc<Program> {
        Arc::new(compile(&target_effect_file(id, "T", attributes)))
    }

    /// The file of an effect `id` of one render target `target`, sized 4 by 4 with the extra attributes `attributes`,
    /// that copies the back buffer into it at EndFrame.
    fn target_effect_file(id: &str, target: &str, attributes: &str) -> FrameEffectFile {
        let text = format!(
            r#"<Effect id="{id}" layer="0" minlod="0">
                <resources>
                    <target id="{target}" width="4" height="4" {attributes}/>
                </resources>
                <implementation>
                    <stage id="s" event="EndFrame">
                        <filter id="f">
                            copy backbuffer to {target}
                        </filter>
                    </stage>
                </implementation>
            </Effect>"#
        );
        read_frame_effects(text.as_bytes()).expect("read").remove(0)
    }

    /// The attributes of a shared target with a format.
    const SHARED_MADE: &str = r#"format="A8R8G8B8" shared="true""#;

    /// Create 0x00461C00, as the file's builder calls it: a target not created (0x00461C64) leaves +0x28 clear, and
    /// OnEndElement 0x00469CC0 goes to error state 10 (0x00469E22, 0x00469E2C), which reads nothing more. The refused
    /// target's effect and those after it are not there, whichever is asked for, and the ones before it are.
    #[test]
    fn create_0x00461c00_a_target_refused_ends_its_file() {
        let file = || {
            vec![
                target_effect_file("a", "One", r#"format="A8R8G8B8""#),
                target_effect_file("b", "Two", ""),
                target_effect_file("c", "Three", SHARED_MADE),
            ]
        };
        for asked in ["a", "b", "c"] {
            let mut shared = SharedTargets::default();
            let read = file_read(asked, file(), &mut shared).expect("the first effect is there");
            assert_eq!(read.id, "a", "{asked}");
            assert!(!shared.is_registered("Three"));
        }
        // With the refused target first nothing of the file is there.
        let mut shared = SharedTargets::default();
        let refused_first = vec![
            target_effect_file("b", "Two", ""),
            target_effect_file("a", "One", SHARED_MADE),
        ];
        assert!(file_read("a", refused_first, &mut shared).is_none());
        assert!(!shared.is_registered("One"));
    }

    /// Create 0x00461C00: every shared target made while a file is read is registered at once (RegisterSharedTarget
    /// 0x00458E50 at 0x00461DCD), in every effect of the file and not only the one asked for, so a shared target with
    /// nothing to make, in a later effect or a later file, is created by adopting it (0x00461C54) and its effect is there.
    #[test]
    fn create_0x00461c00_a_file_registers_the_shared_targets_of_all_its_effects() {
        let mut shared = SharedTargets::default();
        let bare = r#"shared="true""#;
        // Alone, the bare shared target is refused.
        assert!(
            file_read(
                "b",
                vec![target_effect_file("b", "S", bare)],
                &mut SharedTargets::default()
            )
            .is_none()
        );
        let file = vec![
            target_effect_file("a", "S", SHARED_MADE),
            target_effect_file("b", "S", bare),
        ];
        let read = file_read("b", file, &mut shared).expect("adopted");
        assert_eq!(read.id, "b");
        assert!(shared.is_registered("S"));
        // A later file's.
        let later = file_read("c", vec![target_effect_file("c", "S", bare)], &mut shared).expect("adopted");
        assert_eq!(later.id, "c");
        assert!(later.targets[0].shared && !later.targets[0].own_texture);
        assert_eq!(later.targets[0].name.as_ref(), "S");
    }

    /// Three loads, of `a`, `a` and `b`: an area's list made of them, current.
    fn three_loads(effects: &mut FrameEffects, files: &mut Compiled) {
        let none: &[(String, f32)] = &[];
        effects.load_area("area", [("a", none), ("a", none), ("b", none)], None, files);
        effects.set_scene_active("area");
    }

    /// Create 0x00461C00: an unshared target makes a new texture at each load (CreateRenderTarget at 0x00461D03, named
    /// with "_FBE" 0x00AE7BC4 and the count 0x00C1EDAC) and is never registered (0x00461DC6), so two loads of one effect
    /// and a load of another effect naming the same target draw into three textures, each load's own steps naming its
    /// own. `shared` other than "true" leaves a target unshared.
    #[test]
    fn create_0x00461c00_gives_each_load_its_own_unshared_target() {
        let mut effects = FrameEffects::default();
        let mut files = Compiled(vec![
            target_effect("a", r#"format="A8R8G8B8""#),
            target_effect("b", r#"format="A8R8G8B8" shared="yes""#),
        ]);
        three_loads(&mut effects, &mut files);
        let plan = effects.plan();
        let names: Vec<Arc<str>> = plan.targets.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names.len(), 3);
        for name in &names {
            assert!(
                name.starts_with(&format!("T{}", paragon_core::rendering::frame_target::ANONYMOUS_SUFFIX)),
                "{name}"
            );
        }
        assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
        let into: Vec<Surface> = names.iter().map(|n| Surface::Target(n.clone())).collect();
        assert_eq!(copied_into(&plan).into_iter().cloned().collect::<Vec<_>>(), into);
        // The program read keeps the file's name for the next load.
        assert_eq!(files.0[0].targets[0].name.as_ref(), "T");
    }

    /// Create 0x00461C00: a shared target is the one registered under its name (adopted at 0x00461C54) at every load, so
    /// two loads of an effect and another effect naming it draw into the one target of that name.
    #[test]
    fn create_0x00461c00_keeps_one_shared_target_across_loads() {
        let mut effects = FrameEffects::default();
        let mut files = Compiled(vec![target_effect("a", SHARED_MADE), target_effect("b", SHARED_MADE)]);
        three_loads(&mut effects, &mut files);
        let plan = effects.plan();
        let names: Vec<&str> = plan.targets.iter().map(|t| t.name.as_ref()).collect();
        assert_eq!(names, ["T"]);
        assert_eq!(copied_into(&plan), [&Surface::Target("T".into()); 3]);
    }

    /// An effect "e" whose resources are `lines`.
    fn resource_file(lines: &str) -> String {
        format!(
            r#"<Effect id="e" layer="0" minlod="0">
                <resources>
                    {lines}
                </resources>
                <implementation>
                    <stage id="s" event="EndFrame">
                        <filter id="f">
                        </filter>
                    </stage>
                </implementation>
            </Effect>"#
        )
    }

    /// The effect `lines` make, or None where it does not load.
    fn read_resources(lines: &str) -> Option<FrameEffectFile> {
        read_frame_effects(resource_file(lines).as_bytes())
            .ok()
            .and_then(|effects| effects.into_iter().next())
    }

    /// StartResourceElement 0x00469980: a resource whose first attribute is not `id` (0x004699D8) pushes the error state
    /// (0x004699E4-0x00469A01), and the effect does not load; `id` matches in any case.
    #[test]
    fn start_resource_element_0x00469980_needs_id_first() {
        assert!(read_resources(r#"<float id="F" value="1"/>"#).is_some());
        assert!(read_resources(r#"<float ID="F" value="1"/>"#).is_some());
        for line in [
            r#"<float value="1" id="F"/>"#,
            r#"<target width="4" id="T" format="A8R8G8B8"/>"#,
            r#"<float name="F"/>"#,
            "<float/>",
        ] {
            assert!(read_resources(line).is_none(), "{line}");
        }
    }

    /// StartResourceElement 0x00469980: the element's name, in any case, picks the kind CreateFrameBufferResource
    /// 0x00461990 makes under the id (target 0, float 3, vector4f 4, runtime 5, backbuffer 1).
    #[test]
    fn start_resource_element_0x00469980_makes_the_kind_its_element_names() {
        let file = read_resources(
            r#"<TARGET id="T" format="A8R8G8B8"/>
            <Float id="F" value="1"/>
            <vector4F id="V" value="1 2 3 4"/>
            <Runtime id="R" value="backbuffer_width"/>
            <BackBuffer id="B" index="1"/>"#,
        )
        .expect("loads");
        let kinds: Vec<(&str, FrameEffectResourceKind)> =
            file.resources.iter().map(|r| (r.id.as_str(), r.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("T", FrameEffectResourceKind::RenderTarget),
                ("F", FrameEffectResourceKind::Float),
                ("V", FrameEffectResourceKind::Vector4f),
                ("R", FrameEffectResourceKind::Runtime),
                ("B", FrameEffectResourceKind::BackBuffer),
            ]
        );
    }

    /// StartResourceElement 0x00469980: any other element in the resources pushes the error state (0x00469B87), and the
    /// effect does not load.
    #[test]
    fn start_resource_element_0x00469980_refuses_an_unknown_element() {
        for line in [
            r#"<texture id="X"/>"#,
            r#"<integer id="X" value="1"/>"#,
            r#"<targets id="X"/>"#,
        ] {
            assert!(read_resources(line).is_none(), "{line}");
        }
    }

    /// StartResourceElement 0x00469980: every attribute after the id goes to the resource, in order (vtable slot 0 at
    /// 0x00469A43-0x00469A5E), and the id is none of them: a float's value and a target's size and sharing come from
    /// them.
    #[test]
    fn start_resource_element_0x00469980_gives_the_resource_the_attributes_after_its_id() {
        let file = read_resources(
            r#"<target id="T" width="8" height="2" format="A8R8G8B8" shared="true"/>
            <float id="F" value="0.25" range="0 1"/>"#,
        )
        .expect("loads");
        let names: Vec<Vec<&str>> = file
            .resources
            .iter()
            .map(|r| r.attributes.iter().map(|(n, _)| n.as_str()).collect())
            .collect();
        assert_eq!(
            names,
            [vec!["width", "height", "format", "shared"], vec!["value", "range"]]
        );
        let program = compile(&file);
        assert_eq!(
            program.targets,
            [TargetSize {
                name: "T".into(),
                width: "8".to_owned(),
                height: "2".to_owned(),
                shared: true,
                own_texture: true,
            }]
        );
        assert_eq!(program.floats[0].value, 0.25);
    }

    /// StartResourceElement 0x00469980: `requires` in any case with `effectid` second (0x00469AE6) and a value queues
    /// the effect it names (QueueFBEffectRequest 0x00457AA0), and makes no resource.
    #[test]
    fn start_resource_element_0x00469980_queues_a_required_effect() {
        let file = read_resources(
            r#"<requires id="r" effectid="da_copybackbuffer"/>
            <REQUIRES id="s" EffectId="da_other"/>"#,
        )
        .expect("loads");
        assert_eq!(file.requires, ["da_copybackbuffer", "da_other"]);
        assert!(file.resources.is_empty());
        assert_eq!(compile(&file).requires, ["da_copybackbuffer", "da_other"]);
    }

    /// StartResourceElement 0x00469980: a `requires` whose second attribute is not `effectid` pushes the error state
    /// (0x00469B52), and the effect does not load.
    #[test]
    fn start_resource_element_0x00469980_refuses_a_requires_without_effectid_second() {
        for line in [
            r#"<requires id="r" effect="da_copybackbuffer"/>"#,
            r#"<requires id="r" layer="1" effectid="da_copybackbuffer"/>"#,
            r#"<requires effectid="da_copybackbuffer" id="r"/>"#,
        ] {
            assert!(read_resources(line).is_none(), "{line}");
        }
    }

    /// StartResourceElement 0x00469980: CreateFrameBufferResource 0x00461990 makes a back buffer resource at index 1,
    /// so one with no `index` is at 1; one given keeps its own.
    #[test]
    fn start_resource_element_0x00469980_makes_a_back_buffer_at_index_1() {
        let file = read_resources(r#"<backbuffer id="B"/><backbuffer id="C" index="2"/>"#).expect("loads");
        let indices: Vec<i32> = file.resources.iter().map(|r| r.index).collect();
        assert_eq!(indices, [1, 2]);
    }

    /// The copies a plan makes, as their destinations.
    fn copied_into(plan: &paragon_core::rendering::frame_effects::FramePlan) -> Vec<&Surface> {
        plan.steps
            .iter()
            .map(|s| match s {
                PlannedStep::Copy { destination, .. } => destination,
                PlannedStep::Draw(_) => panic!("a copy was planned"),
            })
            .collect()
    }

    /// An effect of two targets and a float whose filters, one a list of `lines`, each draw GenerateAppliedLightMask
    /// (its first input is the texture parameter Decal0).
    fn binding(filters: &[&str]) -> Arc<Program> {
        program(&binding_text(filters))
    }

    /// The text of [`binding`]'s effect.
    fn binding_text(filters: &[&str]) -> String {
        let filters: String = filters
            .iter()
            .map(|lines| {
                format!(
                    r#"<filter id="f" material="DABloom">
                    {lines}
                    run semantic GenerateAppliedLightMask
                </filter>"#
                )
            })
            .collect();
        format!(
            r#"<Effect id="da_binding" layer="1" minlod="0">
        <resources>
            <target id="One" width="4" height="4" format="A8R8G8B8" shared="true"/>
            <target id="Two" width="4" height="4" format="A8R8G8B8" shared="true"/>
            <float id="Weight" value="0.5" range="0 1"/>
        </resources>
        <implementation>
            <stage id="default" event="EndFrame">
                {filters}
            </stage>
        </implementation>
    </Effect>"#
        )
    }

    /// Each draw's first input, in order.
    fn decals(program: &Program) -> Vec<Texture> {
        program
            .steps
            .iter()
            .map(|s| match s {
                Step::Draw(d) => d.inputs[0].clone(),
                Step::Copy { .. } => panic!("a draw was planned"),
            })
            .collect()
    }

    /// An effect of two render targets (kind 0), A and B, a back buffer resource (kind 1), Depth, and a float, F, whose
    /// one EndFrame filter holds `line`.
    fn copy_file(line: &str) -> String {
        format!(
            r#"<Effect id="c" layer="0" minlod="0">
                <resources>
                    <target id="A" width="64" height="64" format="A8R8G8B8" shared="true"/>
                    <target id="B" width="64" height="64" format="A8R8G8B8" shared="true"/>
                    <backbuffer id="Depth" index="1"/>
                    <float id="F" value="0.5" range="0 1"/>
                </resources>
                <implementation>
                    <stage id="s" event="EndFrame">
                        <filter id="f">
                            {line}
                        </filter>
                    </stage>
                </implementation>
            </Effect>"#
        )
    }

    /// The copies `line` adds to its filter: FBParseCopy 0x00460A40 adds one, or nothing on a line it refuses.
    fn copies(line: &str) -> Vec<FrameEffectInstruction> {
        read_frame_effects(copy_file(line).as_bytes())
            .expect("read")
            .iter()
            .flat_map(|e| &e.stages)
            .flat_map(|s| &s.filters)
            .flat_map(|f| &f.instructions)
            .filter(|i| matches!(i, FrameEffectInstruction::Copy { .. }))
            .cloned()
            .collect()
    }

    /// The one copy `line` adds: its source, destination, filter and whether it reads the back buffer.
    fn the_copy(line: &str) -> (String, String, i32, bool) {
        match copies(line).as_slice() {
            [
                FrameEffectInstruction::Copy {
                    source,
                    destination,
                    filter,
                    from_back_buffer,
                },
            ] => (source.clone(), destination.clone(), *filter, *from_back_buffer),
            other => panic!("{line}: one copy, not {other:?}"),
        }
    }

    /// FBParseCopy 0x00460A40: `copy A to B` between two render targets (kind 0, 0x00460C2E, 0x00460C32) adds a copy of
    /// target A into target B (FBICopyTargetToTarget 0x0045D6F0), and the program copies A into B.
    #[test]
    fn fb_parse_copy_0x00460a40_copies_a_target_into_a_target() {
        let (source, destination, _, from_back_buffer) = the_copy("copy A to B");
        assert_eq!(
            (source.as_str(), destination.as_str(), from_back_buffer),
            ("A", "B", false)
        );
        assert_eq!(
            program(&copy_file("copy A to B")).steps,
            vec![Step::Copy {
                source: Surface::Target("A".into()),
                destination: Surface::Target("B".into()),
            }]
        );
    }

    /// FBParseCopy 0x00460A40: a "to" after the source is skipped, in any case (_wcsicmp 0x00460AB8), so the destination
    /// is the first other word and `to` may be left out. A line that ends at the "to" adds nothing (0x00460AD7).
    #[test]
    fn fb_parse_copy_0x00460a40_skips_the_to_before_the_destination() {
        for line in ["copy A to B", "copy A TO B", "copy A To B", "copy A B"] {
            let (source, destination, ..) = the_copy(line);
            assert_eq!((source.as_str(), destination.as_str()), ("A", "B"), "{line}");
        }
        assert!(copies("copy A to").is_empty());
    }

    /// FBParseCopy 0x00460A40: the filter is 5 (0x00460AA6) unless `filter point` (6, 0x00460B37) or `filter linear`
    /// (7, 0x00460B51) follows the destination, in any case. Any other word after `filter` leaves 5, and a first word
    /// that is not `filter` leaves 5 whatever follows (0x00460B69-0x00460B71).
    #[test]
    fn fb_parse_copy_0x00460a40_reads_the_filter_word_after_filter() {
        for (line, filter) in [
            ("copy A to B", 5),
            ("copy A to B filter point", 6),
            ("copy A to B FILTER Point", 6),
            ("copy A to B filter linear", 7),
            ("copy A to B Filter LINEAR", 7),
            ("copy A to B filter none", 5),
            ("copy A to B filter", 5),
            ("copy A to B nearest filter point", 5),
            ("copy A to B point", 5),
        ] {
            assert_eq!(the_copy(line).2, filter, "{line}");
        }
    }

    /// FBParseCopy 0x00460A40: a source of "backbuffer" in any case (EqualsNoCase 0x00460B92) copies the back buffer
    /// into a render target or a back buffer resource (kind 0 or 1, 0x00460BB4-0x00460BBB; FBICopyBackbufferToTarget
    /// 0x0045D780), whatever the filter word; into a target, the program copies the back buffer into it.
    #[test]
    fn fb_parse_copy_0x00460a40_copies_the_back_buffer_into_a_target_or_a_back_buffer_resource() {
        for (line, into) in [
            ("copy BACKBUFFER to A", "A"),
            ("copy backbuffer to A filter linear", "A"),
            ("copy BackBuffer to Depth", "Depth"),
        ] {
            let (_, destination, _, from_back_buffer) = the_copy(line);
            assert!(from_back_buffer, "{line}");
            assert_eq!(destination, into, "{line}");
        }
        assert_eq!(
            program(&copy_file("copy BACKBUFFER to A filter point")).steps,
            vec![Step::Copy {
                source: Surface::BackBuffer,
                destination: Surface::Target("A".into()),
            }]
        );
    }

    /// FBParseCopy 0x00460A40: the back buffer copied into no resource of the effect (0x00460BAB), or into one that is
    /// neither a target nor a back buffer resource (0x00460BBB), adds nothing.
    #[test]
    fn fb_parse_copy_0x00460a40_copies_the_back_buffer_into_nothing_else() {
        for line in ["copy BACKBUFFER to Missing", "copy BACKBUFFER to F"] {
            assert!(copies(line).is_empty(), "{line}");
        }
    }

    /// FBParseCopy 0x00460A40: between named resources both must be there (0x00460C16, 0x00460C24) and both must be
    /// render targets (kind 0, 0x00460C2E, 0x00460C32): a missing name, or a back buffer resource or a float on either
    /// side, adds nothing.
    #[test]
    fn fb_parse_copy_0x00460a40_copies_only_between_two_targets() {
        for line in [
            "copy A to Missing",
            "copy Missing to B",
            "copy Depth to B",
            "copy A to Depth",
            "copy F to B",
            "copy A to F",
        ] {
            assert!(copies(line).is_empty(), "{line}");
        }
    }

    /// FBParseCopy 0x00460A40: the names are looked up exactly (FindResource 0x004602D0, a std::map<wstring> find at
    /// 0x004602E9), so a target named in another case is no resource, though "backbuffer" matches in any case.
    #[test]
    fn fb_parse_copy_0x00460a40_names_resources_exactly() {
        for line in ["copy a to B", "copy A to b", "copy BACKBUFFER to a"] {
            assert!(copies(line).is_empty(), "{line}");
        }
        assert!(the_copy("copy bAcKbUfFeR to B").3);
    }

    /// The binds `line` adds to its filter, as (subject, slot, viewport mode): FBParseBind 0x00460CE0 adds one, or
    /// nothing on a line it refuses.
    fn binds(line: &str) -> Vec<(BindSubject, i32, i32)> {
        read_frame_effects(copy_file(line).as_bytes())
            .expect("read")
            .iter()
            .flat_map(|e| &e.stages)
            .flat_map(|s| &s.filters)
            .flat_map(|f| &f.instructions)
            .filter_map(|i| match i {
                FrameEffectInstruction::Bind {
                    subject,
                    slot,
                    viewport,
                } => Some((subject.clone(), *slot, *viewport)),
                _ => None,
            })
            .collect()
    }

    /// The one bind `line` adds.
    fn the_bind(line: &str) -> (BindSubject, i32, i32) {
        match binds(line).as_slice() {
            [one] => one.clone(),
            other => panic!("{line}: one bind, not {other:?}"),
        }
    }

    fn resource(name: &str) -> BindSubject {
        BindSubject::Resource(name.to_owned())
    }

    /// The surfaces the draws of a DABloom filter of `copy_file`'s effect holding `lines` go into.
    fn drawn_into(lines: &str) -> Vec<Surface> {
        let text = copy_file(lines).replace(r#"<filter id="f">"#, r#"<filter id="f" material="DABloom">"#);
        program(&text)
            .steps
            .iter()
            .filter_map(|s| match s {
                Step::Draw(d) => Some(d.into.clone()),
                Step::Copy { .. } => None,
            })
            .collect()
    }

    /// FBParseBind 0x00460CE0: `bind A` of a render target (kind 0, 0x00460D8C) adds a bind of A at slot 0 with viewport
    /// mode 0 (FBIBindTarget 0x0045E190 at 0x00460FAA), and the filter's draws after it go into A.
    #[test]
    fn fb_parse_bind_0x00460ce0_binds_a_target_at_slot_0() {
        assert_eq!(the_bind("bind A"), (resource("A"), 0, 0));
        assert_eq!(
            drawn_into("run semantic GenerateAppliedLightMask\nbind A\nrun semantic GenerateAppliedLightMask"),
            vec![Surface::BackBuffer, Surface::Target("A".into())]
        );
    }

    /// FBParseBind 0x00460CE0: `at N` after a target sets the slot to _wtoi(N) (0x00460E6D), so a word that is no number
    /// is slot 0; "at" matches in any case (0x00460E31). After the slot the state is 3 (0x00460E77), which compares each
    /// word to "viewport" alone (0x00460E81), so a second `at N` leaves the slot as it is.
    #[test]
    fn fb_parse_bind_0x00460ce0_reads_the_slot_after_at() {
        for (line, slot) in [
            ("bind A at 3", 3),
            ("bind A AT 2", 2),
            ("bind A at x", 0),
            ("bind A at 2 at 4", 2),
        ] {
            assert_eq!(the_bind(line), (resource("A"), slot, 0), "{line}");
        }
    }

    /// FBParseBind 0x00460CE0: a back buffer resource (kind 1) binds at its own index (+0x2C, 0x00460DA2), here 1, and
    /// goes to state 3 (0x00460DA5), which compares each word to "viewport" alone (0x00460E81): an `at N` after it
    /// leaves the slot as it is, and `viewport stored` sets mode 2.
    #[test]
    fn fb_parse_bind_0x00460ce0_binds_a_back_buffer_resource_at_its_own_index() {
        assert_eq!(the_bind("bind Depth"), (resource("Depth"), 1, 0));
        assert_eq!(the_bind("bind Depth at 0"), (resource("Depth"), 1, 0));
        assert_eq!(the_bind("bind Depth viewport stored"), (resource("Depth"), 1, 2));
    }

    /// FBParseBind 0x00460CE0: a first resource of another kind (a float here) ends the line with nothing added
    /// (0x00460D93 to 0x00460F64), whatever follows.
    #[test]
    fn fb_parse_bind_0x00460ce0_binds_no_other_kind_of_resource() {
        for line in ["bind F", "bind F at 0", "bind F A"] {
            assert!(binds(line).is_empty(), "{line}");
        }
    }

    /// FBParseBind 0x00460CE0: `bind backbuffer` adds a back buffer bind with the line's viewport mode and no slot
    /// (FBIBindBackBuffer 0x0045E820 at 0x0046101C): whatever `at N` says, the draws after it go into the back buffer.
    #[test]
    fn fb_parse_bind_0x00460ce0_binds_the_back_buffer_whatever_the_slot() {
        assert_eq!(the_bind("bind BACKBUFFER").0, BindSubject::BackBuffer);
        let (subject, _, viewport) = the_bind("bind backbuffer at 0 viewport recalculate");
        assert_eq!((subject, viewport), (BindSubject::BackBuffer, 1));
        for rebind in ["bind BACKBUFFER", "bind BACKBUFFER at 0", "bind BACKBUFFER at 1"] {
            assert_eq!(
                drawn_into(&format!(
                    "bind A\nrun semantic GenerateAppliedLightMask\n{rebind}\nrun semantic GenerateAppliedLightMask"
                )),
                vec![Surface::Target("A".into()), Surface::BackBuffer],
                "{rebind}"
            );
        }
    }

    /// FBParseBind 0x00460CE0: `bind null [at N]` adds an unbind of slot N, or 0 (FBIBindTarget with no target,
    /// 0x00460FED-0x00460FF4), with viewport mode 0 whatever the line says (PUSH 0x0 at 0x00460FED).
    #[test]
    fn fb_parse_bind_0x00460ce0_unbinds_a_slot_for_null() {
        assert_eq!(the_bind("bind null"), (BindSubject::Unbind, 0, 0));
        assert_eq!(the_bind("bind NULL at 1"), (BindSubject::Unbind, 1, 0));
        assert_eq!(the_bind("bind null at 1 viewport stored"), (BindSubject::Unbind, 1, 0));
    }

    /// FBParseBind 0x00460CE0: a line naming no resource, and neither backbuffer nor null, adds nothing (0x00460FCD).
    #[test]
    fn fb_parse_bind_0x00460ce0_binds_nothing_without_a_subject() {
        for line in [
            "bind",
            "bind Missing",
            "bind Missing at 0",
            "bind at 1",
            "bind viewport viewport stored",
        ] {
            assert!(binds(line).is_empty(), "{line}");
        }
    }

    /// FBParseBind 0x00460CE0: before the subject, a word that is neither a resource nor a keyword is passed over (state
    /// 0 stays 0, 0x00460E04).
    #[test]
    fn fb_parse_bind_0x00460ce0_passes_over_unknown_words_before_the_subject() {
        assert_eq!(the_bind("bind Missing A at 1"), (resource("A"), 1, 0));
        assert_eq!(the_bind("bind to the backbuffer").0, BindSubject::BackBuffer);
    }

    /// FBParseBind 0x00460CE0: `viewport original|recalculate|stored` give modes 0, 1 and 2 (0x00460EAF-0x00460EF5), any
    /// other word 0, and the reading stops after the mode's word (state 8, 0x00460EFD). After `at N` one "viewport"
    /// leads to the mode (0x00460E93); after a target's name, or before any resource, a first "viewport" leads only to
    /// state 6 (0x00460E5B, 0x00460DD3), which needs another before the mode is read (0x00460EAA).
    #[test]
    fn fb_parse_bind_0x00460ce0_reads_the_viewport_mode() {
        for (line, mode) in [
            ("bind A at 0 viewport original", 0),
            ("bind A at 0 viewport recalculate", 1),
            ("bind A at 0 viewport stored", 2),
            ("bind A at 0 VIEWPORT Stored", 2),
            ("bind A at 0 viewport bogus", 0),
            ("bind A at 0 viewport recalculate viewport stored", 1),
            ("bind A viewport stored", 0),
            ("bind A viewport viewport stored", 2),
        ] {
            assert_eq!(the_bind(line), (resource("A"), 0, mode), "{line}");
        }
        assert_eq!(
            the_bind("bind backbuffer viewport viewport stored"),
            (BindSubject::BackBuffer, 0, 2)
        );
    }

    /// FBParseBind 0x00460CE0: resource names are matched exactly (FindResource 0x004602D0 at 0x00460D7E), the keywords
    /// in any case (_wcsicmp 0x008E687B).
    #[test]
    fn fb_parse_bind_0x00460ce0_names_resources_exactly() {
        assert!(binds("bind a").is_empty());
        assert_eq!(the_bind("bind BackBuffer").0, BindSubject::BackBuffer);
        assert_eq!(the_bind("bind Null").0, BindSubject::Unbind);
        assert_eq!(the_bind("bind A At 1").1, 1);
    }

    /// What FBParseDump 0x00461190 appends to a target's name for the default path (the string at 0xAE7B18).
    const DUMP_EXTENSION: &str = ".dds";

    /// The dumps `line` adds to its filter, as (target, path): FBParseDump 0x00461190 adds one, or nothing on a line it
    /// refuses.
    fn dumps(line: &str) -> Vec<(String, String)> {
        read_frame_effects(copy_file(line).as_bytes())
            .expect("read")
            .iter()
            .flat_map(|e| &e.stages)
            .flat_map(|s| &s.filters)
            .flat_map(|f| &f.instructions)
            .filter_map(|i| match i {
                FrameEffectInstruction::Dump { target, path } => Some((target.clone(), path.clone())),
                _ => None,
            })
            .collect()
    }

    fn dump_of(target: &str, path: &str) -> Vec<(String, String)> {
        vec![(target.to_owned(), path.to_owned())]
    }

    /// FBParseDump 0x00461190: `dump A path` of a render target (kind 0, 0x0046129A) adds one dump of A with the path as
    /// written (Assign at 0x00461295, FBIDumpRenderTarget 0x0045D8C0 at 0x004612C2); words split at spaces and tabs
    /// (wcstok's " \t", 0xADEE0C).
    #[test]
    fn fb_parse_dump_0x00461190_dumps_a_target_to_the_path_given() {
        assert_eq!(dumps("dump A Shots/One.DDS"), dump_of("A", "Shots/One.DDS"));
        assert_eq!(dumps("dump\tB\tb.tga"), dump_of("B", "b.tga"));
    }

    /// FBParseDump 0x00461190: with no path the target's own name and ".dds" make it (operator+ at 0x00461255 on the
    /// name at target+0xC).
    #[test]
    fn fb_parse_dump_0x00461190_names_the_default_path_for_the_target() {
        assert_eq!(dumps("dump A"), dump_of("A", &format!("A{DUMP_EXTENSION}")));
        assert_eq!(dumps("dump B"), dump_of("B", &format!("B{DUMP_EXTENSION}")));
    }

    /// FBParseDump 0x00461190: only two words after `dump` are read (wcstok at 0x004611D9 and 0x00461213).
    #[test]
    fn fb_parse_dump_0x00461190_reads_only_the_target_and_the_path() {
        assert_eq!(dumps("dump A a.dds B b.dds"), dump_of("A", "a.dds"));
        assert_eq!(dumps("dump A F"), dump_of("A", "F"));
    }

    /// FBParseDump 0x00461190: a resource that is no render target (a back buffer resource or a float here) adds nothing
    /// (0x0046129E to 0x0046133D), with or without a path.
    #[test]
    fn fb_parse_dump_0x00461190_dumps_no_other_kind_of_resource() {
        for line in ["dump Depth", "dump Depth d.dds", "dump F", "dump F f.dds"] {
            assert!(dumps(line).is_empty(), "{line}");
        }
    }

    /// FBParseDump 0x00461190: `dump` with no word after it adds nothing (0x004611E3).
    #[test]
    fn fb_parse_dump_0x00461190_dumps_nothing_without_a_target() {
        assert!(dumps("dump").is_empty());
    }

    /// BindTargetToFilter 0x0045D2F0: an unbound texture parameter is bound to the named target (0x0045D396-0x0045D39D),
    /// which the filter's pass reads.
    #[test]
    fn a_texture_parameter_reads_the_target_named() {
        let program = binding(&["Decal0 = One"]);
        assert_eq!(decals(&program), [Texture::Target("One".into())]);
    }

    /// 0x0045D362-0x0045D368: a parameter already bound keeps its first target; a later assignment is ignored.
    #[test]
    fn a_bound_texture_parameter_keeps_its_first_target() {
        let program = binding(&["Decal0 = One\n                    Decal0 = Two"]);
        assert_eq!(decals(&program), [Texture::Target("One".into())]);
    }

    /// The binding is made as the file is read (0x0045D39D sets it on the filter; the caller 0x00460590 queues no
    /// instruction for it), so a run written before the texture line reads the target too, and the first line wins.
    #[test]
    fn a_run_before_the_texture_line_reads_the_target_too() {
        let program = binding(&[
            "run semantic GenerateAppliedLightMask\n                    Decal0 = One\n                    run semantic GenerateAppliedLightMask\n                    Decal0 = Two",
        ]);
        assert_eq!(decals(&program), vec![Texture::Target("One".into()); 3]);
    }

    /// 0x0045D33E: only a render target (kind 0) is bound; a float leaves the parameter unbound. A name of no resource
    /// is no binding at all: FBParseAssignment refuses the line (its lookup fails, 0x0046085D), so the effect is not read.
    #[test]
    fn a_name_of_no_target_binds_nothing() {
        let program = binding(&["Decal0 = Weight"]);
        assert_eq!(decals(&program), [Texture::None]);
        assert!(
            read_frame_effects(binding_text(&["Decal0 = Nothing"]).as_bytes())
                .expect("read")
                .is_empty()
        );
    }

    /// GetTextureParameter 0x0045D150 reads the filter's own parameters: a parameter bound in one filter is unbound in
    /// the next, which binds its own.
    #[test]
    fn each_filter_binds_its_own_texture_parameters() {
        let program = binding(&["Decal0 = One", "Decal0 = Two", ""]);
        assert_eq!(
            decals(&program),
            [
                Texture::Target("One".into()),
                Texture::Target("Two".into()),
                Texture::None
            ]
        );
    }

    /// Each step's draw: its semantic's name and the surface it is drawn into.
    fn draws(program: &Program) -> Vec<(&'static str, Surface)> {
        program
            .steps
            .iter()
            .map(|s| match s {
                Step::Draw(d) => (SEMANTICS[d.semantic].name, d.into.clone()),
                Step::Copy { .. } => panic!("a draw was planned"),
            })
            .collect()
    }

    /// FBIRunSemantic::Execute 0x0045D890: a valid run draws its semantic once over the quad (0x0045D8A1) into the
    /// target bound before it. The call that follows on a newly bound target (0x0045D8B9) lands on 0x004137C0, which
    /// only returns true: the draw is the run's whole step.
    #[test]
    fn fbi_run_semantic_execute_0x0045d890_draws_the_semantic_once_into_the_bound_target() {
        let program = binding(&["bind One at 0"]);
        assert_eq!(
            draws(&program),
            [("GenerateAppliedLightMask", Surface::Target("One".into()))]
        );
    }

    /// 0x0045D897: a run that is not valid (its semantic missing, 0x0045D850) draws nothing, and the runs round it
    /// draw as they would without it.
    #[test]
    fn fbi_run_semantic_execute_0x0045d890_draws_nothing_for_a_run_of_no_semantic() {
        let program = binding(&[
            "bind One at 0\n                    run semantic NoSuchSemantic\n                    bind Two at 0\n                    run semantic NoSuchSemantic",
        ]);
        assert_eq!(
            draws(&program),
            [("GenerateAppliedLightMask", Surface::Target("Two".into()))]
        );
    }

    /// Only the first run after a bind holds the pending target (ParseRunInstruction 0x004610A0 clears it), and it
    /// changes nothing: a second run draws into the same target, and a run after another bind into that one.
    #[test]
    fn fbi_run_semantic_execute_0x0045d890_each_run_draws_into_the_target_bound_last() {
        let program = binding(&[
            "bind One at 0\n                    run semantic GenerateAppliedLightMask\n                    run semantic GenerateAppliedLightMask\n                    bind Two at 0",
        ]);
        let one = ("GenerateAppliedLightMask", Surface::Target("One".into()));
        let two = ("GenerateAppliedLightMask", Surface::Target("Two".into()));
        assert_eq!(draws(&program), [one.clone(), one, two]);
    }

    /// An effect whose targets are given by `targets`, the lines of its resources, and one filter (a stage with none is
    /// refused, 0x00469D88).
    fn sized(targets: &str) -> Arc<Program> {
        program(&format!(
            r#"<Effect id="da_sized" layer="1" minlod="0">
        <resources>
            {targets}
        </resources>
        <implementation>
            <stage id="default" event="EndFrame">
                <filter id="f" material="DABloom">
                    run semantic GenerateAppliedLightMask
                </filter>
            </stage>
        </implementation>
    </Effect>"#
        ))
    }

    /// ReadBackBufferSize 0x0045D9D0: a target with no width or height is the back buffer's size in that dimension
    /// (0x0045DA03-0x0045DA0C); a size given is its own.
    #[test]
    fn a_target_with_no_size_is_the_back_buffers() {
        let program = sized(
            r#"<target id="Bare" format="A8R8G8B8"/>
            <target id="Wide" width="64" format="A8R8G8B8"/>
            <target id="Tall" height="32" format="A8R8G8B8"/>"#,
        );
        let sizes: Vec<(u32, u32)> = program
            .targets
            .iter()
            .map(|t| (parse_size(&t.width, 800, 600), parse_size(&t.height, 800, 600)))
            .collect();
        assert_eq!(sizes, [(800, 600), (64, 600), (800, 32)]);
    }

    /// An app with the frame effects, one effect in the first list, both frame systems and a real clock stepping `step`
    /// seconds a frame.
    fn frame_app(step: f32) -> App {
        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        world
            .frame_effects
            .load_named_by_material("x", &mut Compiled(vec![named("x", 0, 0, false)]));
        let mut real = Time::<Real>::default();
        real.update_with_duration(std::time::Duration::ZERO);
        real.update_with_duration(std::time::Duration::from_secs_f32(step));
        app.insert_resource(ScriptWorld(world))
            .insert_resource(real)
            .init_resource::<Time<Virtual>>()
            .add_systems(Update, (cache_frame_parameters, tick));
        app
    }

    fn scene_camera(app: &mut App, far: f32) -> Entity {
        app.world_mut()
            .spawn((
                Projection::Perspective(PerspectiveProjection {
                    near: 0.5,
                    far,
                    ..default()
                }),
                GameFrameEffects,
            ))
            .id()
    }

    fn effects(app: &App) -> &FrameEffects {
        &app.world().resource::<ScriptWorld>().0.frame_effects
    }

    /// The `scene_focalplane` an effect is given now.
    fn focal_plane(app: &App) -> f32 {
        effects(app).focal_plane()
    }

    /// x's effect time now.
    fn time(app: &App) -> f32 {
        effects(app).loaded_effect("x").expect("x").time()
    }

    /// 0x00455D6F-0x00455D71: each frame, `scene_focalplane` is the scene camera's far plane as it is that frame.
    #[test]
    fn renderer_cache_frame_parameters_0x00455d50_gives_the_effects_the_scene_cameras_far_plane() {
        let mut app = frame_app(0.25);
        let camera = scene_camera(&mut app, 300.0);
        app.update();
        assert_eq!(focal_plane(&app), 300.0);
        let mut projection = app.world_mut().get_mut::<Projection>(camera).expect("camera");
        if let Projection::Perspective(p) = projection.as_mut() {
            p.far = 500.0;
        }
        app.update();
        assert_eq!(focal_plane(&app), 500.0);
    }

    /// 0x00455D66: with no scene camera, `scene_focalplane` is not written: the last camera's far plane stands.
    #[test]
    fn renderer_cache_frame_parameters_0x00455d50_keeps_the_focal_plane_with_no_camera() {
        let mut app = frame_app(0.25);
        let camera = scene_camera(&mut app, 300.0);
        app.update();
        app.world_mut().despawn(camera);
        app.update();
        app.update();
        assert_eq!(focal_plane(&app), 300.0);
    }

    /// 0x00455D7D-0x00455D80 and 0x00455D8D-0x00455D90: the effect delta time is the frame's real time with a camera and
    /// without, and an effect's own time advances by it (0x0045EEE0).
    #[test]
    fn renderer_cache_frame_parameters_0x00455d50_steps_the_effects_by_the_frame_time_with_and_without_a_camera() {
        let mut app = frame_app(0.25);
        app.update();
        assert_eq!(time(&app), 0.25);
        let camera = scene_camera(&mut app, 300.0);
        app.update();
        assert_eq!(time(&app), 0.5);
        app.world_mut().despawn(camera);
        app.update();
        assert_eq!(time(&app), 0.75);
    }
}
