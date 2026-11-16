//! The game's frame effects for the vanilla path (#358, #32), from its own `.ffx.xml` files (DAOLib #292, core's
//! `ffx::Read`; dev/FRAME_EFFECTS.md): which effects run, in what order, with what resources and parameters. frame_draw.rs
//! draws what this plans each frame, its shaders the ported semantics.
//!
//! - **A program** (`Program`) is an effect's file made ready: its float and vector resources, its targets, and its
//!   `EndFrame` stage as steps: a copy, or a draw of a material's semantic into a surface.
//! - **The three lists**, what runs of them and their values are core's (`paragon_core::frame_effects::lists`).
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
//! load's own texture (`paragon_core::frame_target`, through `file_read` and `loaded`). Every shipped target is shared and A8R8G8B8 (the depth
//! one, R32F, is not driven), so a target's format is the frame's.
//!
//! INFERRED (#169): a target's size follows the window where the game bakes `.width` at parse (whether a resize parses
//! again is unread; frame_draw.rs).

use crate::render::frame_draw::{Input, SEMANTICS};
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use daolib_sys::{
    AreaGrade, BindSubject, FrameEffect, FrameEffectEvent, FrameEffectFile, FrameEffectInstruction,
    FrameEffectResourceKind, Index,
};
use paragon_core::frame_effects::RenderTarget;
#[cfg(test)]
use paragon_core::frame_effects::Runtime;
use paragon_core::frame_effects::lists::{Draw, PlannedStep, Program, Source, Step, Surface, TargetSize, Texture};
use paragon_core::frame_effects::lists::{EffectFiles, FloatResource, Grade, Instance, Owner};
use paragon_core::frame_effects::{engine_value, fb_eclipse_resource_set_attribute, float_default};
use paragon_core::frame_target::{self, SharedTargets};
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
        .add_systems(Startup, frame_buffer_effects_startup)
        .add_systems(Update, sync_area)
        .add_systems(
            Update,
            script_effects.after(sync_area).after(crate::frame::WorldPassSet),
        )
        .add_systems(PostUpdate, (cache_frame_parameters, tick));
    }
}

/// A target resource as FBRenderTargetResource::Create 0x00461C00 reads it: its name and the flags its attributes set
/// (ParseAttribute 0x00461640).
fn render_target<'a>(name: &'a str, target: &RenderTarget) -> frame_target::RenderTarget<'a> {
    frame_target::RenderTarget {
        name,
        shared: target.flags & paragon_core::frame_effects::TARGET_SHARED != 0,
        own_texture: target.flags
            & (paragon_core::frame_effects::TARGET_FORMAT | paragon_core::frame_effects::TARGET_DEPTH)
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
#[derive(Default)]
pub struct InstallFiles(pub Option<Arc<Index>>);

impl EffectFiles for InstallFiles {
    fn load_effect_file(&mut self, name: &str, shared_targets: &mut SharedTargets) -> Option<Arc<Program>> {
        let install = self.0.as_ref()?;
        let read = install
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

/// The game's frame effects: core's three lists over the install's files, and the area's curve.
#[derive(Resource)]
pub struct FrameEffects {
    lists: paragon_core::frame_effects::lists::FrameEffects<InstallFiles>,
    pub(crate) curve: Handle<Image>,
    default_curve: Handle<Image>,
}

impl FrameEffects {
    /// The lists over `files`, with the frame effects' switch and the detail level the options give at the start, and no
    /// curve yet; the focal plane is the exe's data's (0x00BF2200) until a camera gives its own.
    fn over(files: InstallFiles, on: bool, detail: i32) -> Self {
        Self {
            lists: paragon_core::frame_effects::lists::FrameEffects {
                files,
                on,
                detail,
                ..Default::default()
            },
            curve: Handle::default(),
            default_curve: Handle::default(),
        }
    }
}

impl Default for FrameEffects {
    fn default() -> Self {
        let start = paragon_core::frame_effects::lists::FrameEffects::<InstallFiles>::default();
        Self::over(InstallFiles::default(), start.on, start.detail)
    }
}

impl std::ops::Deref for FrameEffects {
    type Target = paragon_core::frame_effects::lists::FrameEffects<InstallFiles>;
    fn deref(&self) -> &Self::Target {
        &self.lists
    }
}

impl std::ops::DerefMut for FrameEffects {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.lists
    }
}

/// An area's row as core's lists take it.
fn grade_of(grade: &AreaGrade) -> Grade {
    Grade {
        brightness: grade.brightness,
        contrast: grade.contrast,
        hue: grade.hue,
        saturation: grade.saturation,
    }
}

/// An effect's file as a program: its resources, and its `EndFrame` stages' filters in order. A semantic with no ported
/// shader draws nothing, and is said once here.
pub(crate) fn compile(file: &FrameEffectFile) -> Program {
    let mut floats = Vec::new();
    let mut vectors = Vec::new();
    let mut targets = Vec::new();
    for resource in &file.resources {
        match resource.kind {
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
        layer: file.layer,
        min_lod: file.min_lod,
        available: file.available,
        floats,
        vectors,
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

impl FrameEffects {
    /// The area's list made anew from the level's `.arl` effects and the area's row (core's `set_area`).
    fn set_area(&mut self, effects: &[FrameEffect], grade: Option<&AreaGrade>) {
        let grade = grade.map(grade_of);
        self.lists.set_area(
            effects.iter().map(|e| (e.name.as_str(), e.parameters.as_slice())),
            grade.as_ref(),
        );
    }

    /// The area's row over its list's da_hsvmatrix (core's `apply_grade`).
    fn apply_grade(&mut self, grade: Option<&AreaGrade>) {
        self.lists.apply_grade(grade.map(grade_of).as_ref());
    }

    /// The frame effects' part of `CClientOptions::ApplyChangedOptions` (0x005E1370; core's rule), from the options as
    /// they now stand. The options are applied by the interface's options (ui/options_menu.rs), so a build without it
    /// keeps the start values.
    #[cfg(any(feature = "gui", test))]
    pub fn apply_changed_options(&mut self, options: &paragon_core::panels::options::Options) -> bool {
        let on = options.number("VideoOptions.EnableFrameBufferEffects") != 0.0;
        let detail = crate::render::shadow::detail_of(options);
        self.lists.apply_changed_options(on, detail)
    }

    /// The frame's steps (core's plan) and the curve they are drawn through.
    pub(crate) fn plan(&self) -> FramePlan {
        let plan = self.lists.plan();
        FramePlan {
            targets: plan.targets,
            steps: plan.steps,
            curve: self.curve.clone(),
        }
    }
}

/// A colour curve out of the install (`cc_<area>.dds`, `da_defaultcc.dds`; 256 by 1 in the game's files), as stored and
/// whatever its size, from the file `texture_load_file` gives: TextureManager::Load 0x00845D80 takes the texture as it is.
fn load_curve(install: &Index, images: &mut Assets<Image>, name: &str) -> Option<Handle<Image>> {
    let file = texture_load_file(|f| install.has(f), name)?;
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

/// The file TextureManager::Load 0x00845D80 loads for a name (core's `texture_manager_load`): its own, or, where the
/// install has no such texture, `default_missing`'s (Load loads again under the global 0x00C39DA0 at 0x008461CA). So an
/// area naming a curve the game lacks draws through default_missing, not the default curve (GetColorCurveTextureRef
/// 0x004560D0 takes the default only for no area curve), and so does the start-up's default curve where da_defaultcc is
/// missing. None for a blank texture or where default_missing is missing too.
fn texture_load_file(has: impl Fn(&str) -> bool + Copy, name: &str) -> Option<String> {
    use paragon_core::texture_manager::{MISSING_TEXTURE, TextureLoad, texture_manager_load};
    match texture_manager_load(name, has) {
        TextureLoad::File(file) => Some(file),
        TextureLoad::Missing => texture_load_file(has, MISSING_TEXTURE),
        TextureLoad::None | TextureLoad::Blank => None,
    }
}

/// `FrameBufferEffects::SetAreaColorCurve` 0x00458990: the area's curve loaded at once (Load's flags 1, no async,
/// 0x004589B7) into the area's slot 0x00C1EB18, as `texture_load_name` names it.
fn set_area_color_curve(install: &Index, images: &mut Assets<Image>, name: &str) -> Option<Handle<Image>> {
    load_curve(install, images, name)
}

/// The default colour curve's texture, the string 0x00AE74EC Startup 0x00458B10 loads at 0x00458CDA.
const DEFAULT_COLOR_CURVE: &str = "da_defaultcc";

/// Part of `Renderer::FrameBufferEffects::Startup`: FrameBufferEffects::Startup 0x00458B10 (the default curve da_defaultcc, 0x00458CDA, by Load 0x00458D04 into the default slot 0x00C1EB20, so default_missing where the install lacks it) and ScreenFade::CreateEffects 0x0064C630 (the blur
/// off in the last list, 0x0064C9FE), with the options: detail (0x00458EB0) and EnableFrameBufferEffects (0x00459128). da_init,
/// the initial effects the start-up would load, is no resource of the game.
fn frame_buffer_effects_startup(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut images: ResMut<Assets<Image>>,
) {
    let options = crate::ui::options::load();
    let mut effects = FrameEffects::over(
        InstallFiles(Some(install.0.clone())),
        options.number("VideoOptions.EnableFrameBufferEffects") != 0.0,
        (options.number("VideoOptions.GraphicsDetailLevel") as i32).clamp(0, 3),
    );
    if let Some(curve) = load_curve(&install.0, &mut images, DEFAULT_COLOR_CURVE) {
        effects.default_curve = curve.clone();
        effects.curve = curve;
    }
    // LoadStandardMaterials 0x004F8500, from StartRenderer at 0x00529DDD: DistortionMaskDiffuse.mat's EffectParameter.
    effects.load_named_by_material("da_distortion");
    if let Some(program) = effects.program("da_blurdesaturate") {
        let mut blur = Instance::new(program, Owner::Book);
        blur.enabled = false;
        effects.add_last(blur);
    }
    commands.insert_resource(effects);
}

/// The level's list and the area's row as they change (0x0067B1B0 making an area current): the curve core's
/// `set_current_frame_effects_curve` names, else the default (0x004560D0); the row's values on what it holds.
fn sync_area(
    area: Res<AreaFrameEffects>,
    grade: Res<crate::render::grade::AreaGradeSetting>,
    install: Res<crate::world::level::Install>,
    effects: Option<ResMut<FrameEffects>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(mut effects) = effects else { return };
    if area.is_changed() {
        effects.set_area(&area.0, grade.0.as_ref());
    } else if grade.is_changed() {
        effects.apply_grade(grade.0.as_ref());
    }
    if grade.is_changed() {
        let named = grade.0.as_ref().map(|g| g.curve.as_str());
        effects.curve = paragon_core::frame_effects::set_current_frame_effects_curve(named)
            .and_then(|curve| set_area_color_curve(&install.0, &mut images, curve))
            .unwrap_or_else(|| effects.default_curve.clone());
    }
}

/// What the scripts asked of the area's effects (`FB_SetEffectResource` 0x00651880, `FB_SetEffectEnabled` 0x006519B0), in the order asked: the script
/// world queues them and this frame's pass takes them, as the commands act at once in the exe. With no frame effects
/// (g_frameBufferEffects null) they come to nothing.
fn script_effects(mut script: ResMut<crate::scripting::ScriptWorld>, effects: Option<ResMut<FrameEffects>>) {
    let interface = &mut script.0.interface;
    if interface.fb_effect_resources.is_empty() && interface.fb_effect_enabled.is_empty() {
        return;
    }
    let resources = std::mem::take(&mut interface.fb_effect_resources);
    let enabled = std::mem::take(&mut interface.fb_effect_enabled);
    if let Some(mut effects) = effects {
        for (effect, resource, value) in resources {
            effects.script_set_resource(&effect, &resource, value); // 0x0065196A
        }
        for (effect, on) in enabled {
            effects.script_set_enabled(&effect, on); // 0x00651A52
        }
    }
}

/// `Renderer::CacheFrameParameters` (0x00455D50), each frame: the scene camera's far plane (its slot +0x40, 0x00455D6F)
/// to `scene_focalplane` (0x00BF2200), left as it was with no camera (0x00455D66). Its effect delta time
/// (`g_graphics+0x3C` to 0x00C1E8B8) is the real frame time [`tick`] passes. Paragon also keeps the camera's near
/// plane, which turns the depth buffer's depth into a distance (dof.rs).
fn cache_frame_parameters(cameras: Query<&Projection, With<GameFrameEffects>>, effects: Option<ResMut<FrameEffects>>) {
    let Some(mut effects) = effects else { return };
    for projection in &cameras {
        if let Projection::Perspective(p) = projection {
            if effects.near != p.near {
                effects.near = p.near;
            }
            if effects.focal_plane != p.far {
                effects.focal_plane = p.far;
            }
        }
    }
}

fn tick(real: Res<Time<Real>>, game: Res<Time<Virtual>>, effects: Option<ResMut<FrameEffects>>) {
    if let Some(mut effects) = effects {
        effects.begin_frame(real.delta_secs(), game.is_paused());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use daolib_sys::read_frame_effects;
    use paragon_core::frame_effects::lists::PlannedValue;
    use paragon_core::frame_effects::lists::{List, Slot, blend_values_from};
    use paragon_core::frame_effects::parse_size;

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

    fn named(id: &str, layer: i32, min_lod: i32, available: bool) -> Arc<Program> {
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
        effects.last.push(Instance::new(copying_to("Copied"), Owner::Game));
        let plan = effects.plan();
        assert_eq!(plan.steps.len(), 1);
        let PlannedStep::Copy { source, destination } = &plan.steps[0] else {
            panic!("a copy")
        };
        assert_eq!(*source, Surface::BackBuffer);
        assert_eq!(*destination, Surface::Target("Copied".into()));
        assert!(plan.targets.iter().any(|t| t.name.as_ref() == "Copied"));
    }

    /// Fixture: a layer for the graph's effects.
    const FIXTURE_LAYER: i32 = 5;

    /// An instance named `id` that requires `requires`.
    fn needing(id: &str, requires: &[&str]) -> Instance {
        let mut program = Program::clone(&named(id, FIXTURE_LAYER, 0, false));
        program.requires = requires.iter().map(|r| (*r).to_owned()).collect();
        Instance::new(Arc::new(program), Owner::Game)
    }

    /// The first list holds `base` and `mid` (which requires `base`); `a` in the area list and `b` in the last require `mid`.
    fn graph() -> FrameEffects {
        let mut effects = FrameEffects::default();
        effects.first.push(needing("base", &[]));
        effects.first.push(needing("mid", &["base"]));
        effects.area.push(needing("a", &["mid"]));
        effects.last.push(needing("b", &["mid"]));
        effects
    }

    const BASE: Slot = (List::First, 0);
    const MID: Slot = (List::First, 1);
    const A: Slot = (List::Area, 0);
    const B: Slot = (List::Last, 0);

    /// EnableDependencies 0x0045F310: enabling an effect enables its requirements, recursively, in any list.
    #[test]
    fn a_requirement_is_enabled_with_its_dependent() {
        let mut effects = graph();
        for slot in [BASE, MID, A] {
            effects.instance_mut(slot).enabled = false;
        }
        effects.set_enabled(A, true);
        assert!(effects.instance(MID).enabled && effects.instance(BASE).enabled);
    }

    /// ReleaseRequirements 0x0045FAE0: a requirement stays on while another dependent is enabled.
    #[test]
    fn a_requirement_is_kept_while_another_dependent_is_enabled() {
        let mut effects = graph();
        effects.set_enabled(A, false);
        assert!(
            effects.instance(MID).enabled && effects.instance(BASE).enabled,
            "b still uses mid"
        );
        effects.set_enabled(A, true);
        effects.set_enabled(B, false);
        assert!(
            effects.instance(MID).enabled && effects.instance(BASE).enabled,
            "a still uses mid"
        );
    }

    /// ReleaseRequirements 0x0045FAE0: the last dependent to go releases the requirement and, in turn, its own.
    #[test]
    fn a_requirement_is_released_with_the_last_dependent() {
        let mut effects = graph();
        effects.set_enabled(A, false);
        effects.set_enabled(B, false);
        assert!(!effects.instance(MID).enabled && !effects.instance(BASE).enabled);
        effects.set_enabled(B, true);
        assert!(effects.instance(MID).enabled && effects.instance(BASE).enabled);
    }

    fn frame_buffer_effects_option(value: &str) -> paragon_core::panels::options::Options {
        paragon_core::panels::options::Options::from_texts(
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
        assert!(effects.apply_changed_options(&frame_buffer_effects_option("0")));
        assert!(!effects.frame_effects_enabled(), "turned off: the switch cleared");
        assert!(effects.apply_changed_options(&frame_buffer_effects_option("1")));
        assert!(effects.frame_effects_enabled(), "turned on: the switch set");
    }

    /// ApplyChangedOptions 0x005E1A12: an unchanged EnableFrameBufferEffects jumps over the store, so the switch stays.
    #[test]
    fn client_options_apply_changed_options_0x005e1370_leaves_the_switch_for_an_unchanged_frame_effects_option() {
        let mut effects = FrameEffects::default();
        assert!(effects.apply_changed_options(&frame_buffer_effects_option("0")));
        assert!(
            !effects.apply_changed_options(&frame_buffer_effects_option("0")),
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
            paragon_core::panels::options::Options::from_texts(
                Some(&format!(
                    "[VideoOptions]\nEnableFrameBufferEffects={effects}\nGraphicsDetailLevel={level}\n"
                )),
                None,
            )
        };
        let mut effects = FrameEffects::default();
        effects.apply_changed_options(&options("1", "2"));
        assert_eq!(effects.detail(), 2);
        assert!(effects.apply_changed_options(&options("1", "3")));
        assert_eq!(effects.detail(), 3, "the level changed: stored");
        assert!(effects.frame_effects_enabled(), "the switch unchanged");
        assert!(
            !effects.apply_changed_options(&options("1", "3")),
            "unchanged: no store"
        );
        assert!(effects.apply_changed_options(&options("0", "3")));
        assert_eq!(effects.detail(), 3, "only the switch changed: the level stays");
        assert!(effects.apply_changed_options(&options("0", "0")));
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
    /// Instance::new).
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
        let i = Instance::new(p, Owner::Game);
        assert_eq!(i.get("Clamped"), 2.0);
        assert_eq!(i.get("Kept"), 9.0);
    }

    /// An instance of an effect named "x" with one float, `Value`, set to `value`.
    fn holding(value: f32) -> Instance {
        let mut i = Instance::new(named("x", 0, 0, false), Owner::Game);
        i.set_value("Value", value);
        i
    }

    /// An other with no float of this name blends nothing (0x0045EDC7, 0x0045EDCF: no resource, or not a float).
    #[test]
    fn a_blend_from_no_float_changes_nothing() {
        let other = Instance::new(
            Arc::new(Program {
                floats: vec![FloatResource {
                    name: "Other".to_owned(),
                    value: 9.0,
                }],
                vectors: vec![("Value".to_owned(), [9.0; 4])],
                ..(*named("x", 0, 0, false)).clone()
            }),
            Owner::Game,
        );
        let mut this = holding(3.0);
        this.blend_from(&other, 2.0);
        assert!(this.floats[0].ramp.is_none());
        assert_eq!(this.get("Value"), 3.0);
    }

    /// FrameBufferEffect::BlendFrom 0x0045F8A0 walks every resource (the loop back at 0x0045F9F9), pairing each with the
    /// other's of the same program: each float apart starts its own ramp, a float alike is left.
    #[test]
    fn a_blend_walks_every_float_of_the_effect() {
        let program = Arc::new(Program {
            floats: ["A", "B", "C"]
                .into_iter()
                .map(|name| FloatResource {
                    name: name.to_owned(),
                    value: 0.0,
                })
                .collect(),
            ..(*named("x", 0, 0, false)).clone()
        });
        let mut this = Instance::new(program.clone(), Owner::Game);
        let mut other = Instance::new(program, Owner::Game);
        for (name, mine, theirs) in [("A", 1.0, 5.0), ("B", 2.0, 2.0), ("C", 3.0, 7.0)] {
            this.set_value(name, mine);
            other.set_value(name, theirs);
        }
        let mut list = vec![this];
        blend_values_from(&mut list, &[other], 2.0);
        let floats = &list[0].floats;
        assert_eq!(floats[0].ramp.map(|r| (r.from, r.duration)), Some((5.0, 2.0)));
        assert!(floats[1].ramp.is_none());
        assert_eq!(floats[2].ramp.map(|r| (r.from, r.duration)), Some((7.0, 2.0)));
        assert_eq!((list[0].get("A"), list[0].get("B"), list[0].get("C")), (5.0, 2.0, 7.0));
    }

    /// Only a float blends (slot +0x10 at 0x0045F993 starts a ramp only in FBFloat32Resource::BlendFrom 0x0045EDC0; a
    /// vector, 0x3C bytes at 0x00461A6C, holds no ramp): a vector apart from the other's stays this effect's own, while
    /// the float beside it ramps.
    #[test]
    fn a_blend_leaves_a_vector_as_it_is() {
        let program = Arc::new(Program {
            vectors: vec![("Tint".to_owned(), [1.0; 4])],
            ..(*named("x", 0, 0, false)).clone()
        });
        let mut this = Instance::new(program.clone(), Owner::Game);
        let mut other = Instance::new(program, Owner::Game);
        this.vectors[0] = [1.0, 2.0, 3.0, 4.0];
        other.vectors[0] = [5.0, 6.0, 7.0, 8.0];
        this.set_value("Value", 3.0);
        other.set_value("Value", 1.0);
        let mut list = vec![this];
        let other = [other];
        blend_values_from(&mut list, &other, 2.0);
        assert_eq!(list[0].vectors[0], [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(other[0].vectors[0], [5.0, 6.0, 7.0, 8.0]);
        assert_eq!(list[0].floats[0].ramp.map(|r| (r.from, r.duration)), Some((1.0, 2.0)));
    }

    /// SetAreaColorCurve 0x00458990: a curve the install has is loaded under the area's own name (0x004589BB).
    #[test]
    fn set_area_color_curve_0x00458990_loads_the_areas_own_curve_where_the_install_has_it() {
        let has = |f: &str| f == "cc_lothering.dds";
        assert_eq!(
            texture_load_file(has, "cc_lothering").as_deref(),
            Some("cc_lothering.dds")
        );
    }

    /// TextureManager::Load 0x00845D80 loads `default_missing` (0x00C39DA0, at 0x008461CA) for a name it does not find, and
    /// that, not the default curve, fills the area's slot (GetColorCurveTextureRef 0x004560D0 takes the default only empty).
    #[test]
    fn set_area_color_curve_0x00458990_takes_default_missing_for_a_curve_the_install_lacks() {
        let has = |f: &str| f == crate::world::level::MISSING_TEXTURE || f == "da_defaultcc.dds";
        let file = texture_load_file(has, "cc_lothering");
        assert_eq!(file.as_deref(), Some(crate::world::level::MISSING_TEXTURE));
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
            texture_load_file(has, DEFAULT_COLOR_CURVE).as_deref(),
            Some("da_defaultcc.dds")
        );
    }

    /// Load 0x00845D80 answers a missing da_defaultcc with default_missing (0x00C39DA0, at 0x008461CA): the default slot
    /// 0x00C1EB20 is never left empty.
    #[test]
    fn startup_0x00458b10_takes_default_missing_for_a_missing_default_curve() {
        let has = |f: &str| f == crate::world::level::MISSING_TEXTURE;
        let file = texture_load_file(has, DEFAULT_COLOR_CURVE);
        assert_eq!(file.as_deref(), Some(crate::world::level::MISSING_TEXTURE));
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

    /// Frame effects whose library holds programs of these names, layers and requirements, as loaded files.
    fn loadable(programs: &[(&str, i32, &[&str])]) -> FrameEffects {
        let mut effects = FrameEffects::default();
        for (id, layer, requires) in programs {
            let mut program = Program::clone(&named(id, *layer, 0, false));
            program.requires = requires.iter().map(|r| (*r).to_owned()).collect();
            effects.library.insert(id.to_string(), Some(Arc::new(program)));
        }
        effects
    }

    /// A layout's effects of these names, with no values.
    fn layout(names: &[&str]) -> Vec<FrameEffect> {
        names
            .iter()
            .map(|n| FrameEffect {
                name: (*n).to_owned(),
                parameters: Vec::new(),
            })
            .collect()
    }

    fn area_ids(effects: &FrameEffects) -> Vec<&str> {
        effects.area.iter().map(|i| i.program.id.as_str()).collect()
    }

    /// LoadFile 0x004582B0: each effect is added in the file's order (Add 0x00458400 with flag 0), then the list is sorted
    /// once (Sort 0x0045840E), by layer with ties reversed.
    #[test]
    fn load_file_0x004582b0_adds_in_the_files_order_then_sorts_once() {
        let mut effects = loadable(&[("a", 5, &[]), ("b", 1, &[]), ("c", 5, &[])]);
        effects.set_area(&layout(&["a", "b", "c"]), None);
        assert_eq!(area_ids(&effects), ["b", "c", "a"]);
    }

    /// An effect that does not load adds nothing (JZ 0x004583F0), and the effects after it still load.
    #[test]
    fn load_file_0x004582b0_skips_an_effect_that_does_not_load() {
        let mut effects = loadable(&[("a", 1, &[]), ("c", 2, &[])]);
        effects.set_area(&layout(&["a", "missing", "c"]), None);
        assert_eq!(area_ids(&effects), ["a", "c"]);
    }

    /// Each loaded effect is switched on (SetEnabled(true) 0x004583F6), its `effect_time` from 0.
    #[test]
    fn load_file_0x004582b0_switches_each_loaded_effect_on() {
        let mut effects = loadable(&[("a", 1, &[]), ("b", 2, &[])]);
        effects.set_area(&layout(&["a", "b"]), None);
        assert!(effects.area.iter().all(|i| i.enabled && i.time == 0.0));
    }

    /// A new effect starts off (0x00461400), so switching it on is a rising edge: UpdateDependencies(1) (0x0045FA50)
    /// switches back on a requirement already in the first list but off, which adding it again does not.
    #[test]
    fn load_file_0x004582b0_switches_an_off_requirement_back_on() {
        let mut effects = loadable(&[("a", 1, &["mid"])]);
        effects.first.push(needing("mid", &[]));
        effects.first[0].enabled = false;
        effects.set_area(&layout(&["a"]), None);
        assert_eq!(effects.first.len(), 1, "the requirement is not added twice");
        assert!(effects.first[0].enabled);
    }

    /// EnableDependencies 0x0045F310 recurses: the requirement switched back on switches its own back on.
    #[test]
    fn load_file_0x004582b0_switches_requirements_back_on_recursively() {
        let mut effects = loadable(&[("a", 1, &["mid"])]);
        effects.first.push(needing("base", &[]));
        effects.first.push(needing("mid", &["base"]));
        effects.first[0].enabled = false;
        effects.first[1].enabled = false;
        effects.set_area(&layout(&["a"]), None);
        assert!(effects.instance(MID).enabled && effects.instance(BASE).enabled);
    }

    /// An empty list adds nothing (EBX=0 at 0x004583C3): the area's list is left empty.
    #[test]
    fn load_file_0x004582b0_an_empty_list_leaves_the_area_empty() {
        let mut effects = loadable(&[("a", 1, &[])]);
        effects.set_area(&layout(&["a"]), None);
        effects.set_area(&[], None);
        assert!(effects.area.is_empty());
    }

    /// An instance of an effect named `id` whose float `Value` is `value`.
    fn valued(id: &str, value: f32) -> Instance {
        let mut i = Instance::new(named(id, 0, 0, false), Owner::Game);
        i.set_value("Value", value);
        i
    }

    /// The ramp an instance's `Value` runs, as (from, duration), if any.
    fn ramp_of(i: &Instance) -> Option<(f32, f32)> {
        i.floats[0].ramp.as_ref().map(|r| (r.from, r.duration))
    }

    /// Find 0x00456CA0 compares the names by EqualsNoCase 0x004C0A50 and gives its first match, but BlendFrom 0x0045F8A0
    /// wants the names exactly equal (std::operator== at 0x0045F8C1, out at 0x0045F8C8): a first match differing in case
    /// blends nothing, though an exact one follows it.
    #[test]
    fn blend_values_from_0x00456ee0_a_first_match_differing_in_case_blends_nothing() {
        let mut list = vec![valued("da_bloom", 2.0)];
        let other = vec![valued("DA_BLOOM", 3.0), valued("da_bloom", 5.0)];
        blend_values_from(&mut list, &other, 2.0);
        assert_eq!(ramp_of(&list[0]), None);
        assert_eq!(list[0].get("Value"), 2.0);
        let mut lone = vec![valued("DA_Bloom", 2.0)];
        blend_values_from(&mut lone, &[valued("da_bloom", 1.0)], 2.0);
        assert_eq!(ramp_of(&lone[0]), None, "the only match, in another case");
        assert_eq!(lone[0].get("Value"), 2.0);
    }

    /// Find 0x00456CA0 returns at its first match (0x00456D11): of two of the name, and of an exact one before one in
    /// another case.
    #[test]
    fn blend_values_from_0x00456ee0_takes_the_first_same_named_effect_of_the_other_list() {
        let mut list = vec![valued("da_bloom", 2.0)];
        let other = vec![valued("da_bloom", 1.0), valued("da_bloom", 5.0)];
        blend_values_from(&mut list, &other, 2.0);
        assert_eq!(ramp_of(&list[0]), Some((1.0, 2.0)));
        let mut list = vec![valued("da_bloom", 2.0)];
        let other = vec![valued("da_bloom", 1.0), valued("DA_BLOOM", 4.0)];
        blend_values_from(&mut list, &other, 2.0);
        assert_eq!(ramp_of(&list[0]), Some((1.0, 2.0)));
    }

    /// `effect_time` while on; ScreenFade's three states (0x0064C420), a second open starting its time over only through the off state.
    #[test]
    fn the_blurs_states() {
        let mut p = compile(&read_frame_effects(BLOOM.as_bytes()).expect("read")[0]);
        p.floats = ["FadeDirection", "FadeOutStart"]
            .map(|name| FloatResource {
                name: name.to_owned(),
                value: 0.0,
            })
            .to_vec();
        p.steps.clear();
        let mut effects = FrameEffects::default();
        let mut blur = Instance::new(Arc::new(p), Owner::Book);
        blur.enabled = false;
        effects.last.push(blur);
        effects.begin_frame(1.0, false);
        assert_eq!(effects.last[0].time, 0.0);
        effects.set_blur_state(0);
        assert!(effects.last[0].enabled);
        effects.begin_frame(0.25, false);
        assert_eq!(effects.last[0].time, 0.25);
        effects.set_blur_state(1);
        assert_eq!(effects.last[0].get("FadeOutStart"), 0.25);
        assert_eq!(effects.last[0].get("FadeDirection"), 1.0);
        // Faded back in while still fading out: SetEnabled(true) on an enabled effect does nothing (0x0045FA3F), so the time
        // goes on (0x0064C434-0x0064C44B: only the direction is put to 0).
        effects.set_blur_state(0);
        assert_eq!(effects.last[0].time, 0.25);
        assert_eq!(effects.last[0].get("FadeDirection"), 0.0);
        // Off (SetEnabled(false), 0x0064C522) and open again: the rising edge's Start event puts the time to 0.
        effects.set_blur_state(2);
        assert!(!effects.last[0].enabled);
        effects.set_blur_state(0);
        assert_eq!(effects.last[0].time, 0.0);
        effects.begin_frame(0.5, false);
        effects.set_blur_state(1);
        // Faded out it stays on, past its 1 s, until the book back's close turns it off (`GUIBookback::Close` 0x00717090).
        effects.begin_frame(0.5, false);
        effects.begin_frame(1.5, false);
        assert!(effects.last[0].enabled);
        effects.set_blur_state(2);
        assert!(!effects.last[0].enabled);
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
        effects
            .library
            .insert("da_copybackbuffer".to_owned(), Some(Arc::new(copy)));
        effects
            .library
            .insert("da_distortion".to_owned(), Some(Arc::new(distortion)));
        effects.load_named_by_material("da_distortion");
        effects.load_named_by_material("da_distortion");
        let ids: Vec<&str> = effects.first.iter().map(|i| i.program.id.as_str()).collect();
        assert_eq!(ids, ["da_copybackbuffer", "da_distortion"]);
        let plan = effects.plan();
        assert_eq!(plan.steps.len(), 1);
        assert_eq!(plan.targets.len(), 1);
        assert_eq!(plan.targets[0].name.as_ref(), "BackBufferCopy");
    }

    /// Effects whose library holds `required` and `named_one`, which requires it, both available.
    fn library_with_requirement() -> FrameEffects {
        let mut effects = FrameEffects::default();
        let required = named("required", 1, 0, true);
        let named_one = Program {
            requires: vec!["required".to_owned()],
            ..Arc::into_inner(named("named", 2, 0, true)).expect("one holder")
        };
        effects.library.insert("required".to_owned(), Some(required));
        effects.library.insert("named".to_owned(), Some(Arc::new(named_one)));
        effects
    }

    /// MaterialEffectParamTemp::Build 0x00509FB0: an effect not in the first list (FindFrameBufferEffect 0x00456E60
    /// returns 0) is loaded there by the request (0x00457AA0, 0x004578D0) with what it requires, and is on.
    #[test]
    fn build_0x00509fb0_loads_a_missing_effect_with_its_requirements_on() {
        let mut effects = library_with_requirement();
        effects.load_named_by_material("named");
        let ids: Vec<&str> = effects.first.iter().map(|i| i.program.id.as_str()).collect();
        assert_eq!(ids, ["required", "named"]);
        assert!(effects.first.iter().all(|i| i.enabled));
        assert!(effects.area.is_empty() && effects.last.is_empty());
    }

    /// The first list is searched without regard to case (Find 0x00456CA0): the name in another case adds no copy.
    #[test]
    fn build_0x00509fb0_finds_the_effect_in_any_case() {
        let mut effects = library_with_requirement();
        effects.load_named_by_material("named");
        effects.load_named_by_material("NAMED");
        effects.load_named_by_material("Named");
        let ids: Vec<&str> = effects.first.iter().map(|i| i.program.id.as_str()).collect();
        assert_eq!(ids, ["required", "named"]);
    }

    /// SetEnabled(true) at 0x0050A015 follows a found effect too: one switched off rises again, its time restarted
    /// (0x0045FA10's Start) and its requirement switched back on (UpdateDependencies(1)).
    #[test]
    fn build_0x00509fb0_switches_a_found_effect_back_on() {
        let mut effects = library_with_requirement();
        effects.load_named_by_material("named");
        for instance in &mut effects.first {
            instance.enabled = false;
            instance.time = 5.0;
        }
        effects.load_named_by_material("named");
        assert_eq!(effects.first.len(), 2);
        let named = effects.first.iter().find(|i| i.program.id == "named").expect("named");
        assert!(named.enabled);
        assert_eq!(named.time, 0.0);
        let required = effects
            .first
            .iter()
            .find(|i| i.program.id == "required")
            .expect("required");
        assert!(required.enabled);
    }

    /// SetEnabled(true) on an effect already on changes nothing (0x0045FA10 returns on an unchanged byte): its time runs on.
    #[test]
    fn build_0x00509fb0_leaves_a_found_effect_already_on() {
        let mut effects = library_with_requirement();
        effects.load_named_by_material("named");
        for instance in &mut effects.first {
            instance.time = 5.0;
        }
        effects.load_named_by_material("named");
        assert!(effects.first.iter().all(|i| i.enabled && i.time == 5.0));
        // No rising edge, so no UpdateDependencies(1): a requirement that is off stays off.
        let required = effects
            .first
            .iter()
            .position(|i| i.program.id == "required")
            .expect("required");
        effects.first[required].enabled = false;
        effects.load_named_by_material("named");
        assert!(!effects.first[required].enabled);
        assert_eq!(effects.first.len(), 2);
    }

    /// A new effect starts off (the constructor 0x00461400 clears +4), so SetEnabled(true) at 0x0050A015 is a rising
    /// edge on the one just loaded: UpdateDependencies(1) (0x0045FA50) switches back on a requirement already in the
    /// first list but off, which the load does not add again.
    #[test]
    fn build_0x00509fb0_a_loaded_effects_rising_edge_switches_an_off_requirement_on() {
        let mut effects = library_with_requirement();
        let required = effects.library["required"].clone().expect("required");
        let mut instance = Instance::new(required, Owner::Game);
        instance.enabled = false;
        effects.first.push(instance);
        effects.load_named_by_material("named");
        let ids: Vec<&str> = effects.first.iter().map(|i| i.program.id.as_str()).collect();
        assert_eq!(ids, ["required", "named"]);
        assert!(effects.first.iter().all(|i| i.enabled));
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

    /// Create 0x00461C00: an unshared target makes a new texture at each load (CreateRenderTarget at 0x00461D03, named
    /// with "_FBE" 0x00AE7BC4 and the count 0x00C1EDAC) and is never registered (0x00461DC6), so two loads of one effect
    /// and a load of another effect naming the same target draw into three textures, each load's own steps naming its
    /// own. `shared` other than "true" leaves a target unshared.
    #[test]
    fn create_0x00461c00_gives_each_load_its_own_unshared_target() {
        let mut effects = FrameEffects::default();
        effects
            .library
            .insert("a".to_owned(), Some(target_effect("a", r#"format="A8R8G8B8""#)));
        effects.library.insert(
            "b".to_owned(),
            Some(target_effect("b", r#"format="A8R8G8B8" shared="yes""#)),
        );
        for name in ["a", "a", "b"] {
            let program = effects.program(name).expect("in the library");
            effects.first.push(Instance::new(program, Owner::Game));
        }
        let plan = effects.plan();
        let names: Vec<Arc<str>> = plan.targets.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names.len(), 3);
        for name in &names {
            assert!(
                name.starts_with(&format!("T{}", paragon_core::frame_target::ANONYMOUS_SUFFIX)),
                "{name}"
            );
        }
        assert!(names[0] != names[1] && names[1] != names[2] && names[0] != names[2]);
        let into: Vec<Surface> = names.iter().map(|n| Surface::Target(n.clone())).collect();
        assert_eq!(copied_into(&plan).into_iter().cloned().collect::<Vec<_>>(), into);
        // The program read keeps the file's name for the next load.
        assert_eq!(
            effects.library["a"].as_ref().expect("kept").targets[0].name.as_ref(),
            "T"
        );
    }

    /// Create 0x00461C00: a shared target is the one registered under its name (adopted at 0x00461C54) at every load, so
    /// two loads of an effect and another effect naming it draw into the one target of that name.
    #[test]
    fn create_0x00461c00_keeps_one_shared_target_across_loads() {
        let mut effects = FrameEffects::default();
        effects
            .library
            .insert("a".to_owned(), Some(target_effect("a", SHARED_MADE)));
        effects
            .library
            .insert("b".to_owned(), Some(target_effect("b", SHARED_MADE)));
        for name in ["a", "a", "b"] {
            let program = effects.program(name).expect("in the library");
            effects.first.push(Instance::new(program, Owner::Game));
        }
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
    fn copied_into(plan: &FramePlan) -> Vec<&Surface> {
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
        let mut effects = FrameEffects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        let mut real = Time::<Real>::default();
        real.update_with_duration(std::time::Duration::ZERO);
        real.update_with_duration(std::time::Duration::from_secs_f32(step));
        app.insert_resource(effects)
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

    /// The `scene_focalplane` an effect is given now.
    fn focal_plane(app: &App) -> f32 {
        let effects = app.world().resource::<FrameEffects>();
        let mut out = Vec::new();
        effects.value_of(&effects.first[0], &Source::Runtime(Runtime::FocalPlane), &mut out);
        let [PlannedValue::Literal(value)] = out[..] else {
            panic!("{out:?}")
        };
        value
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
        assert_eq!(app.world().resource::<FrameEffects>().first[0].time, 0.25);
        let camera = scene_camera(&mut app, 300.0);
        app.update();
        assert_eq!(app.world().resource::<FrameEffects>().first[0].time, 0.5);
        app.world_mut().despawn(camera);
        app.update();
        assert_eq!(app.world().resource::<FrameEffects>().first[0].time, 0.75);
    }

    /// BeginFrame adds onto the current value (0x0045EF9C): a time written directly (ScreenFade 0x0064C420) counts on
    /// from it.
    #[test]
    fn a_written_effect_time_counts_on() {
        let mut effects = FrameEffects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        effects.begin_frame(5.0, false);
        effects.first[0].set_value("Time", 1.0);
        effects.begin_frame(0.25, false);
        assert_eq!(effects.first[0].time, 1.25);
    }

    /// scene_focalplane is the scene's focal plane (0x00BF2200, 0x0045EFB2).
    #[test]
    fn scene_focalplane_is_the_scenes() {
        let effects = FrameEffects::default();
        let i = Instance::new(named("x", 0, 0, false), Owner::Game);
        let mut out = Vec::new();
        effects.value_of(&i, &Source::Runtime(Runtime::FocalPlane), &mut out);
        assert_eq!(
            out,
            vec![PlannedValue::Literal(
                paragon_core::frame_effects::lists::FOCAL_PLANE_AT_START
            )]
        );
    }

    /// Start resets only `effect_time` (0x0045EFCD tests kind 2): the size and focal plane stay what they are.
    #[test]
    fn start_resets_only_effect_time() {
        let mut effects = FrameEffects::default();
        effects.first.push(Instance::new(named("x", 0, 0, false), Owner::Game));
        effects.begin_frame(2.0, false);
        effects.set_enabled((List::First, 0), false);
        effects.set_enabled((List::First, 0), true);
        let i = &effects.first[0];
        let mut out = Vec::new();
        for runtime in [
            Runtime::BackBufferWidth,
            Runtime::BackBufferHeight,
            Runtime::FocalPlane,
            Runtime::EffectTime,
        ] {
            effects.value_of(i, &Source::Runtime(runtime), &mut out);
        }
        assert_eq!(
            out,
            vec![
                PlannedValue::Width,
                PlannedValue::Height,
                PlannedValue::Literal(paragon_core::frame_effects::lists::FOCAL_PLANE_AT_START),
                PlannedValue::Literal(0.0),
            ]
        );
    }

    /// The three lists run in the exe's order whatever the layers (0x00456E70).
    #[test]
    fn the_lists_order() {
        let mut effects = FrameEffects::default();
        let draws = |id: &str, layer: i32| {
            let mut p = Program {
                steps: vec![Step::Copy {
                    source: Surface::BackBuffer,
                    destination: Surface::Target(id.into()),
                }],
                ..Arc::into_inner(named(id, layer, 0, false)).expect("one holder")
            };
            p.targets.clear();
            Arc::new(p)
        };
        effects.last.push(Instance::new(draws("da_dof", 5), Owner::Game));
        effects.area.push(Instance::new(draws("da_hsvmatrix", 20), Owner::Game));
        effects
            .first
            .push(Instance::new(draws("da_copybackbuffer", 1), Owner::Game));
        let order: Vec<Surface> = effects
            .plan()
            .steps
            .iter()
            .map(|s| match s {
                PlannedStep::Copy { destination, .. } => destination.clone(),
                PlannedStep::Draw(_) => panic!("no draw"),
            })
            .collect();
        assert_eq!(
            order,
            ["da_copybackbuffer", "da_hsvmatrix", "da_dof"].map(|n| Surface::Target(n.into()))
        );
    }
}
